//! A small file system in memory, with the binder that reads it and the launcher that checks it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use super::locked;
use crate::model::{
    AbsolutePath, Argument, BoundFile, BoundUse, Digest, Ended, Found, Interpreter, Outcome,
    Permissions, ProgramOutput, RunValues, Script, Shape, ShownText, UseRequest,
};
use crate::ports::{
    BindProblem, Binder, FileProblem, InterpreterProblem, LaunchError, LaunchOrder, Launcher,
};

/// Where a program is looked for that is asked for by its name.
const SEARCH_PATH: [&str; 3] = ["/usr/bin", "/bin", "/usr/local/bin"];

/// How many links are followed before a path counts as leading nowhere.
const MOST_LINKS: usize = 16;

#[derive(Debug, Clone)]
enum Entry {
    File { content: Vec<u8>, executable: bool },
    Link(String),
}

/// Files and links by their absolute path. A folder is there while something is in it. Links to files
/// are followed, and those to folders are not supported.
#[derive(Debug, Default)]
pub struct MemoryFiles {
    entries: Mutex<BTreeMap<String, Entry>>,
}

/// A file as one read found it.
struct ReadFile {
    real_path: AbsolutePath,
    content: Vec<u8>,
    executable: bool,
}

impl ReadFile {
    fn bound(&self) -> BoundFile {
        BoundFile {
            real_path: self.real_path.clone(),
            digest: Digest::of(&self.content),
        }
    }

    /// The text for the window, as far as `budget` goes, which is less afterwards.
    fn shown(&self, budget: &mut usize) -> ShownText {
        let kept = self.content.len().min(*budget);
        *budget -= kept;
        ShownText::of(&self.content[..kept], self.content.len() as u64)
    }
}

impl MemoryFiles {
    /// Puts a file in place, or changes the one there.
    pub fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        self.put(path, content.as_ref(), false);
    }

    /// Puts an executable file in place, or changes the one there.
    pub fn write_program(&self, path: &str, content: impl AsRef<[u8]>) {
        self.put(path, content.as_ref(), true);
    }

    /// Puts a link in place that leads to `target`, an absolute path.
    pub fn link(&self, path: &str, target: &str) {
        locked(&self.entries).insert(path.to_owned(), Entry::Link(target.to_owned()));
    }

    /// Takes a file or a link away.
    pub fn remove(&self, path: &str) {
        locked(&self.entries).remove(path);
    }

    fn put(&self, path: &str, content: &[u8], executable: bool) {
        let entry = Entry::File {
            content: content.to_vec(),
            executable,
        };
        locked(&self.entries).insert(path.to_owned(), entry);
    }

    fn is_folder(&self, path: &str) -> bool {
        let inside = format!("{}/", path.trim_end_matches('/'));
        locked(&self.entries)
            .keys()
            .any(|entry| entry.starts_with(&inside))
    }

    /// Reads the file `path` leads to from `folder`.
    fn read(&self, folder: &str, path: &str) -> Result<ReadFile, FileProblem> {
        let mut path = resolve(folder, path);
        for _ in 0..MOST_LINKS {
            let entry = locked(&self.entries).get(&path).cloned();
            match entry {
                Some(Entry::File {
                    content,
                    executable,
                }) => {
                    let real_path = AbsolutePath::parse(&path).map_err(|_| FileProblem::Path)?;
                    return Ok(ReadFile {
                        real_path,
                        content,
                        executable,
                    });
                }
                Some(Entry::Link(target)) => path = resolve("/", &target),
                None if self.is_folder(&path) => return Err(FileProblem::WrongKind),
                None => return Err(FileProblem::Missing),
            }
        }
        Err(FileProblem::Missing)
    }

    /// Reads a file that is to be run: by path when `word` holds a `/`, else by name.
    fn read_program(&self, folder: &str, word: &str) -> Result<ReadFile, FileProblem> {
        let file = if word.contains('/') {
            self.read(folder, word)?
        } else {
            SEARCH_PATH
                .iter()
                .find_map(|searched| self.read(searched, word).ok())
                .ok_or(FileProblem::Missing)?
        };
        if file.executable {
            Ok(file)
        } else {
            Err(FileProblem::NotExecutable)
        }
    }
}

/// `path` from `folder`, its `.` and `..` followed.
fn resolve(folder: &str, path: &str) -> String {
    let from = if path.starts_with('/') { "" } else { folder };
    let mut parts = Vec::new();
    for part in from.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Binds requests to the files of a [`MemoryFiles`]. It takes any interpreter for one that can be
/// given a script.
#[derive(Debug)]
pub struct FakeBinder {
    files: Arc<MemoryFiles>,
}

impl FakeBinder {
    /// A binder that reads `files`.
    pub fn new(files: Arc<MemoryFiles>) -> Self {
        Self { files }
    }

    /// The interpreter of a file that is a script, or none for another program.
    fn interpreter(&self, program: &ReadFile) -> Result<Option<Interpreter>, InterpreterProblem> {
        let Some(script) = program.content.strip_prefix(b"#!") else {
            return Ok(None);
        };
        let line = script.split(|byte| *byte == b'\n').next().unwrap_or(script);
        let line = std::str::from_utf8(line).map_err(|_| InterpreterProblem::Line)?;
        let mut words = line.split_ascii_whitespace();
        let (word, argument) = match (words.next(), words.next(), words.next()) {
            (Some("/usr/bin/env"), Some(name), None)
                if !name.starts_with('-') && !name.contains(['/', '=']) =>
            {
                (name, None)
            }
            (Some(path), argument, None) if path.starts_with('/') && path != "/usr/bin/env" => {
                (path, argument)
            }
            _ => return Err(InterpreterProblem::Line),
        };
        let file = self
            .files
            .read_program("/", word)
            .map_err(|why| InterpreterProblem::File {
                interpreter: word.to_owned(),
                why,
            })?;
        if file.content.starts_with(b"#!") {
            return Err(InterpreterProblem::Script {
                interpreter: word.to_owned(),
            });
        }
        Ok(Some(Interpreter {
            file: file.bound(),
            argument: argument.map(str::to_owned),
        }))
    }
}

impl Binder for FakeBinder {
    fn bind(&self, request: &UseRequest, shape: &Shape) -> Result<BoundUse, BindProblem> {
        let folder = request.folder();
        if !self.files.is_folder(folder.as_str()) {
            return Err(BindProblem::Folder {
                folder: folder.clone(),
                why: FileProblem::Missing,
            });
        }
        let folder = folder.as_str();
        let mut budget = ShownText::MAX_BYTES;

        let program = self
            .files
            .read_program(folder, request.program())
            .map_err(|why| BindProblem::Program {
                program: request.program().to_owned(),
                why,
            })?;
        let interpreter = self
            .interpreter(&program)
            .map_err(|why| BindProblem::Interpreter {
                program: request.program().to_owned(),
                why,
            })?;
        let script = interpreter.map(|interpreter| Script {
            interpreter,
            text: program.shown(&mut budget),
        });

        let (fixed, _) = shape.fixed.divide(request.arguments())?;
        let arguments = fixed
            .iter()
            .map(|text| match self.files.read(folder, text) {
                Ok(file) => Argument::naming(text, file.bound(), file.shown(&mut budget)),
                Err(_) => Argument::plain(text),
            })
            .collect();
        let bound = shape
            .bound
            .iter()
            .map(|path| {
                self.files
                    .read("/", path.as_str())
                    .map(|file| file.bound())
                    .map_err(|why| BindProblem::File {
                        file: path.to_string(),
                        why,
                    })
            })
            .collect::<Result<_, _>>()?;

        let found = Found {
            program: program.bound(),
            script,
            arguments,
            folder: request.folder().clone(),
            bound,
        };
        Ok(BoundUse::new(request, shape.fixed, found)?)
    }
}

/// A program that was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedRun {
    /// The use.
    pub bound: BoundUse,
    /// What was permitted.
    pub permissions: Permissions,
    /// The values it was given.
    pub values: RunValues,
}

type Program = dyn Fn(&LaunchOrder<'_>) -> Outcome + Send + Sync;

/// Starts programs that do what the test says, after checking the files of a [`MemoryFiles`].
pub struct FakeLauncher {
    files: Arc<MemoryFiles>,
    program: Box<Program>,
    started: Mutex<Vec<StartedRun>>,
}

impl FakeLauncher {
    /// A launcher whose programs write nothing and end with status 0.
    pub fn new(files: Arc<MemoryFiles>) -> Self {
        Self::running(files, |_| Outcome {
            ended: Ended::Status(0),
            output: ProgramOutput::default(),
        })
    }

    /// A launcher whose programs do what `program` does. It is called after the start was noted, and
    /// may wait for the withdrawal or write the values it was given.
    pub fn running(
        files: Arc<MemoryFiles>,
        program: impl Fn(&LaunchOrder<'_>) -> Outcome + Send + Sync + 'static,
    ) -> Self {
        Self {
            files,
            program: Box::new(program),
            started: Mutex::default(),
        }
    }

    /// What was started so far, oldest first.
    pub fn started(&self) -> Vec<StartedRun> {
        locked(&self.started).clone()
    }
}

impl fmt::Debug for FakeLauncher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeLauncher")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl Launcher for FakeLauncher {
    fn launch(&self, order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError> {
        let changed = order.bound.files().find(|file| {
            !self
                .files
                .read("/", file.real_path.as_str())
                .is_ok_and(|now| now.bound() == **file)
        });
        if let Some(changed) = changed {
            return Err(LaunchError::Changed(changed.real_path.clone()));
        }
        locked(&self.started).push(StartedRun {
            bound: order.bound.clone(),
            permissions: order.permissions,
            values: order.values.clone(),
        });
        Ok((self.program)(order))
    }
}

#[cfg(test)]
mod tests;

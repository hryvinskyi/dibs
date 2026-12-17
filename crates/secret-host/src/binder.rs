//! Finding the files behind a request.

use std::path::Path;

use yw_secret::model::{
    AbsolutePath, Argument, BoundFile, BoundUse, Found, Interpreter, Script, Shape, ShownText,
    UseRequest,
};
use yw_secret::ports::{BindProblem, Binder, FileProblem, InterpreterProblem};

use crate::files;
use crate::interpreters;

/// The longest first line of a script that is looked at, in bytes. It holds the longest path.
const LONGEST_LINE: usize = 8 * 1024;

/// The program that finds another one by its name, in the first line of a script.
const ENV: &str = "/usr/bin/env";

/// What the programs start with that the system loads itself: ELF, and Mach-O for one processor of
/// 64 or 32 bits or for several.
const LOADED_BY_THE_SYSTEM: [[u8; 4]; 4] = [
    *b"\x7fELF",
    [0xcf, 0xfa, 0xed, 0xfe],
    [0xce, 0xfa, 0xed, 0xfe],
    [0xca, 0xfe, 0xba, 0xbe],
];

/// Binds requests to the files of this machine.
///
/// - A program asked for by its name is looked up in `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`,
///   `/usr/local/bin` and `/opt/homebrew/bin`, in this order, and nowhere else.
/// - A program is one the system loads itself, or a script whose interpreter is. Any other executable
///   file is refused: the system would hand it to a shell by its path.
/// - What is read for one request is at most 1 GiB. A file past that is too large.
/// - An argument such as `/dev/fd/3` names a descriptor of the program, and so no file.
///
/// Each file is read once. What it holds a moment later is for the launcher to look at.
#[derive(Debug, Default)]
pub struct FileBinder;

/// What is left to read and to show of the files of one request.
struct Reading {
    bytes: u64,
    text: usize,
}

/// A file as one read found it.
struct FileRead {
    file: BoundFile,
    /// How it starts, as much as may be needed of it.
    start: Vec<u8>,
    length: u64,
}

impl FileBinder {
    /// A binder that reads the files of this machine.
    pub fn new() -> Self {
        Self
    }
}

impl Binder for FileBinder {
    fn bind(&self, request: &UseRequest, shape: &Shape) -> Result<BoundUse, BindProblem> {
        let folder = folder(request.folder())?;
        let mut reading = Reading {
            bytes: files::MOST_BYTES,
            text: ShownText::MAX_BYTES,
        };

        let word = request.program();
        let program = if word.contains('/') {
            reading.program(&folder.as_path().join(word))
        } else {
            reading.program_named(word)
        }
        .map_err(|why| BindProblem::Program {
            program: word.to_owned(),
            why,
        })?;
        let interpreter =
            reading
                .interpreter(&program)
                .map_err(|why| BindProblem::Interpreter {
                    program: word.to_owned(),
                    why,
                })?;
        let script = interpreter.map(|interpreter| Script {
            interpreter,
            text: reading.show(&program),
        });

        let (fixed, _) = shape.fixed.divide(request.arguments())?;
        let arguments = fixed
            .iter()
            .map(|text| reading.argument(folder.as_path(), text))
            .collect::<Result<_, _>>()?;
        let bound = shape
            .bound
            .iter()
            .map(|path| {
                let read = reading.file(path.as_path());
                read.map(|read| read.file)
                    .map_err(|why| unusable(path.as_str(), why))
            })
            .collect::<Result<_, _>>()?;

        let found = Found {
            program: program.file,
            script,
            arguments,
            folder,
            bound,
        };
        Ok(BoundUse::new(request, shape.fixed, found)?)
    }
}

/// The real path of the folder at `path`.
fn folder(path: &AbsolutePath) -> Result<AbsolutePath, BindProblem> {
    files::real_path(path.as_path())
        .and_then(|real| match real.as_path().is_dir() {
            true => Ok(real),
            false => Err(FileProblem::WrongKind),
        })
        .map_err(|why| BindProblem::Folder {
            folder: path.clone(),
            why,
        })
}

fn unusable(file: &str, why: FileProblem) -> BindProblem {
    BindProblem::File {
        file: file.to_owned(),
        why,
    }
}

impl Reading {
    /// Reads the file `path` leads to.
    fn file(&mut self, path: &Path) -> Result<FileRead, FileProblem> {
        self.file_at(files::real_path(path)?)
    }

    /// Reads the file at the real path `path`, when it is one that can be run.
    fn program(&mut self, path: &Path) -> Result<FileRead, FileProblem> {
        let real = files::real_path(path)?;
        match files::real_path_of_file(real.as_path())? {
            None => Err(FileProblem::WrongKind),
            Some(_) if !files::may_run(real.as_path()) => Err(FileProblem::NotExecutable),
            Some(_) => self.file_at(real),
        }
    }

    /// Reads the program of this name.
    fn program_named(&mut self, name: &str) -> Result<FileRead, FileProblem> {
        self.program(&files::search(name).ok_or(FileProblem::Missing)?)
    }

    fn file_at(&mut self, real_path: AbsolutePath) -> Result<FileRead, FileProblem> {
        let file = files::open(real_path.as_path())?;
        let needed = self.text.max(LONGEST_LINE);
        let mut start = Vec::new();
        let read = files::digest(&file, self.bytes, |part| {
            let missing = needed - start.len();
            start.extend_from_slice(&part[..part.len().min(missing)]);
            Ok(())
        });
        let (digest, length) = read
            .map_err(|_| FileProblem::Unreadable)?
            .ok_or(FileProblem::TooLarge)?;
        self.bytes -= length;
        Ok(FileRead {
            file: BoundFile { real_path, digest },
            start,
            length,
        })
    }

    /// The text of `read` for the window, as far as there is room for it.
    fn show(&mut self, read: &FileRead) -> ShownText {
        let kept = &read.start[..read.start.len().min(self.text)];
        let shown = ShownText::of(kept, read.length);
        self.text -= shown.text().map_or(0, str::len);
        shown
    }

    /// What the fixed argument `text` is. One that leads to a regular file that cannot be read is
    /// refused rather than taken for mere text, since what the program finds there would be in no key.
    fn argument(&mut self, folder: &Path, text: &str) -> Result<Argument, BindProblem> {
        files::real_path_of_file(&folder.join(text))
            .and_then(|found| {
                let Some(real_path) = found else {
                    return Ok(Argument::plain(text));
                };
                let read = self.file_at(real_path)?;
                let shown = self.show(&read);
                Ok(Argument::naming(text, read.file, shown))
            })
            .map_err(|why| unusable(text, why))
    }

    /// The interpreter of `program`, or none when the system loads it itself.
    fn interpreter(
        &mut self,
        program: &FileRead,
    ) -> Result<Option<Interpreter>, InterpreterProblem> {
        if program.is_loaded_by_the_system() {
            return Ok(None);
        }
        let line = program.first_line().ok_or(InterpreterProblem::Line)?;
        let (word, argument) = interpreter_in(line).ok_or(InterpreterProblem::Line)?;
        let read = if word.starts_with('/') {
            self.program(Path::new(word))
        } else {
            self.program_named(word)
        }
        .map_err(|why| InterpreterProblem::File {
            interpreter: word.to_owned(),
            why,
        })?;
        if !read.is_loaded_by_the_system() {
            return Err(InterpreterProblem::Script {
                interpreter: word.to_owned(),
            });
        }
        if interpreters::way_of(read.file.real_path.as_path()).is_none() {
            return Err(InterpreterProblem::Unknown {
                interpreter: interpreters::name_of(read.file.real_path.as_path()),
            });
        }
        Ok(Some(Interpreter {
            file: read.file,
            argument: argument.map(str::to_owned),
        }))
    }
}

impl FileRead {
    fn is_loaded_by_the_system(&self) -> bool {
        LOADED_BY_THE_SYSTEM
            .iter()
            .any(|start| self.start.starts_with(start))
    }

    /// What follows `#!` in the first line.
    fn first_line(&self) -> Option<&str> {
        let script = self.start.strip_prefix(b"#!")?;
        let end = script
            .iter()
            .take(LONGEST_LINE)
            .position(|byte| *byte == b'\n');
        let line = match end {
            Some(end) => &script[..end],
            None if self.length <= LONGEST_LINE as u64 => script,
            None => return None,
        };
        std::str::from_utf8(line).ok()
    }
}

/// The interpreter's absolute path, or the name it is to be found by, and its argument.
fn interpreter_in(line: &str) -> Option<(&str, Option<&str>)> {
    // The system takes a carriage return for a part of the last word.
    if line.contains(|found: char| found.is_control() && found != '\t') {
        return None;
    }
    let mut words = line.split([' ', '\t']).filter(|word| !word.is_empty());
    match (words.next()?, words.next(), words.next()) {
        (ENV, Some(name), None) if !name.starts_with('-') && !name.contains(['/', '=']) => {
            Some((name, None))
        }
        (ENV, ..) => None,
        (path, argument, None) if path.starts_with('/') => Some((path, argument)),
        _ => None,
    }
}

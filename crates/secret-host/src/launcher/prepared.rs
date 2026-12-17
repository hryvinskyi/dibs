//! What is started for a use, and the last look at its files.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use yw_secret::model::{AbsolutePath, BoundFile, BoundUse, Digest, Script};
use yw_secret::ports::{InterpreterProblem, LaunchError};

use crate::descriptors;
use crate::files::{self, MOST_BYTES, Stamp};
use crate::handover::{Handover, do_not_wait};
use crate::interpreters::{self, ScriptWay};

use super::folder::RunFolder;
use super::not_started;
use super::running::{Output, Running, Script as ScriptToWrite};

/// A use whose copies are made.
pub(super) struct Prepared {
    /// What is started, the program or its interpreter.
    program: PathBuf,
    /// The name it is given, which is its real path whatever is started.
    name: PathBuf,
    /// What comes before the fixed arguments when the program is a script.
    script: Option<PreparedScript>,
    arguments: Vec<OsString>,
    files: Files,
}

struct PreparedScript {
    argument: Option<String>,
    text: ScriptText,
}

/// Where the interpreter gets the script from.
enum ScriptText {
    /// From where it stands, since nobody can change it.
    InPlace(PathBuf),
    /// From this process.
    Held(Vec<u8>, &'static dyn ScriptWay),
}

/// The files of a use, for the last look.
pub(super) struct Files {
    /// The ones that were bound, and after them the copies.
    read: Vec<ReadFile>,
    /// What the fixed arguments that name no file would lead to.
    absent: Vec<PathBuf>,
    folder: AbsolutePath,
}

/// A file that held what was approved when it was read.
struct ReadFile {
    path: PathBuf,
    digest: Digest,
    length: u64,
    /// The path to name when it changed: of a copy, that of the original.
    original: AbsolutePath,
}

/// A program with everything it is given.
pub(super) struct Start {
    command: Command,
    script: Option<ScriptToWrite>,
    output: [Output; 2],
}

impl Prepared {
    /// Reads every file of `bound` and puts copies of those that need one into `folder`.
    pub(super) fn copy(bound: &BoundUse, folder: &mut RunFolder) -> Result<Self, LaunchError> {
        let mut files = Files {
            read: Vec::new(),
            absent: Vec::new(),
            folder: bound.folder().clone(),
        };
        let mut copies = Vec::new();

        let (started, script) = match bound.script() {
            None => (bound.program(), None),
            Some(script) => (
                &script.interpreter.file,
                Some(files.script(bound.program(), script)?),
            ),
        };
        let program = files.private(started, folder, &mut copies)?;
        let mut arguments = Vec::new();
        for argument in bound.fixed_arguments() {
            let place = bound.folder().as_path().join(argument.text());
            arguments.push(match argument.file() {
                Some(file) => {
                    let private = files.private(file, folder, &mut copies)?;
                    // The text can lead through a link to another file by then. Where it cannot, it
                    // stays as it is: it may be meant for another machine.
                    if files::could_change(&place) {
                        private.into()
                    } else {
                        argument.text().into()
                    }
                }
                None => {
                    files.absent.push(place);
                    argument.text().into()
                }
            });
        }
        arguments.extend(bound.free_arguments().iter().map(OsString::from));
        for file in bound.bound() {
            files.unchanged(file)?;
        }
        // The program's copy is the last of all to be read again.
        files.read.extend(copies.into_iter().rev());
        Ok(Self {
            program,
            name: started.real_path.as_path().to_owned(),
            script,
            arguments,
            files,
        })
    }

    /// Puts the command together with what the program is `given`.
    pub(super) fn into_start(self, mut given: Handover) -> io::Result<(Start, Files)> {
        let mut command = Command::new(&self.program);
        command
            .arg0(&self.name)
            .current_dir(self.files.folder.as_path())
            .process_group(0);
        let mut to_write = None;
        if let Some(PreparedScript { argument, text }) = self.script {
            let (options, name) = match text {
                ScriptText::InPlace(path) => ([].as_slice(), path.into_os_string()),
                ScriptText::Held(text, way) => {
                    let (reader, writer) = descriptors::pipe()?;
                    do_not_wait(&writer)?;
                    to_write = Some(ScriptToWrite::new(text, writer));
                    let (options, name) = way.give(reader, &mut given);
                    (options, name.into())
                }
            };
            // The argument can be an option that takes the name after it.
            command.args(options).args(argument).arg(name);
        }
        command.args(self.arguments);
        let (stdout, to_stdout) = Output::pipe()?;
        let (stderr, to_stderr) = Output::pipe()?;
        command.stdout(to_stdout).stderr(to_stderr);
        given.into_command(&mut command)?;
        let start = Start {
            command,
            script: to_write,
            output: [stdout, stderr],
        };
        Ok((start, self.files))
    }
}

impl Start {
    /// Starts the program. This process keeps no end of a pipe that is the program's.
    pub(super) fn spawn(mut self) -> io::Result<Running> {
        let _turn = descriptors::turn();
        // What another part of this process, or the one who started it, left to be inherited.
        close_fds::set_fds_cloexec_threadsafe(3, &[]);
        let child = self.command.spawn()?;
        Ok(Running::new(child, self.script, self.output))
    }
}

impl Files {
    /// The script `program`, held in memory when somebody could change it.
    fn script(
        &mut self,
        program: &BoundFile,
        script: &Script,
    ) -> Result<PreparedScript, LaunchError> {
        let path = program.real_path.as_path();
        let text = if files::could_change(path) {
            let way = interpreters::way_of(script.interpreter.file.real_path.as_path())
                .ok_or_else(|| {
                    not_started(InterpreterProblem::Unknown {
                        interpreter: script.interpreter.file.real_path.to_string(),
                    })
                })?;
            let mut text = Vec::new();
            let file = self.unchanged_opened(program)?;
            let read = files::digest(&file, MOST_BYTES, |part| {
                text.extend_from_slice(part);
                Ok(())
            });
            self.expect(program, path, read.map_err(not_started)?)?;
            ScriptText::Held(text, way)
        } else {
            self.unchanged(program)?;
            ScriptText::InPlace(path.to_owned())
        };
        Ok(PreparedScript {
            argument: script.interpreter.argument.clone(),
            text,
        })
    }

    /// The path `file` is used by: its own, or that of a copy when somebody could change it.
    fn private(
        &mut self,
        file: &BoundFile,
        folder: &mut RunFolder,
        copies: &mut Vec<ReadFile>,
    ) -> Result<PathBuf, LaunchError> {
        let path = file.real_path.as_path();
        if !files::could_change(path) {
            self.unchanged(file)?;
            return Ok(path.to_owned());
        }
        let opened = self.unchanged_opened(file)?;
        let copied = folder.copy(&opened, path)?.ok_or_else(|| changed(file))?;
        self.expect(file, path, Some((copied.digest, copied.length)))?;
        copies.push(ReadFile {
            path: copied.path.clone(),
            digest: copied.digest,
            length: copied.length,
            original: file.real_path.clone(),
        });
        Ok(copied.path)
    }

    /// Reads `file`, which stays where it is.
    fn unchanged(&mut self, file: &BoundFile) -> Result<(), LaunchError> {
        let opened = self.unchanged_opened(file)?;
        let read = files::digest(&opened, MOST_BYTES, |_| Ok(())).map_err(not_started)?;
        self.expect(file, file.real_path.as_path(), read)
    }

    /// Opens `file` where it was found.
    fn unchanged_opened(&self, file: &BoundFile) -> Result<File, LaunchError> {
        open_in_place(file.real_path.as_path()).ok_or_else(|| changed(file))
    }

    /// Takes note of `file` for the last look, when what was `read` of it is what was bound.
    fn expect(
        &mut self,
        file: &BoundFile,
        path: &Path,
        read: Option<(Digest, u64)>,
    ) -> Result<(), LaunchError> {
        let (digest, length) = read
            .filter(|(digest, _)| *digest == file.digest)
            .ok_or_else(|| changed(file))?;
        self.read.push(ReadFile {
            path: path.to_owned(),
            digest,
            length,
            original: file.real_path.clone(),
        });
        Ok(())
    }

    /// The last look: every file and every copy is read again, and then, in a moment, all of them are
    /// looked at once more, since the first could change while the last was read.
    pub(super) fn check(&self) -> Result<(), LaunchError> {
        let stamps = self
            .read
            .iter()
            .map(ReadFile::read_again)
            .collect::<Result<Vec<_>, _>>()?;
        if !is_in_place(self.folder.as_path()) {
            return Err(LaunchError::Changed(self.folder.clone()));
        }
        for place in &self.absent {
            if !matches!(files::real_path_of_file(place), Ok(None)) {
                let path = AbsolutePath::from_path(place);
                return Err(LaunchError::Changed(
                    path.unwrap_or_else(|_| self.folder.clone()),
                ));
            }
        }
        for (file, stamp) in self.read.iter().zip(stamps) {
            if !Stamp::at(&file.path).is_ok_and(|now| now == stamp) {
                return Err(LaunchError::Changed(file.original.clone()));
            }
        }
        Ok(())
    }
}

impl ReadFile {
    /// Reads it again, no further than it went before, and gives the state it was in.
    fn read_again(&self) -> Result<Stamp, LaunchError> {
        let read = || -> Option<Stamp> {
            let file = open_in_place(&self.path)?;
            let stamp = Stamp::of(&file).ok()?;
            let (digest, _) = files::digest(&file, self.length, |_| Ok(())).ok()??;
            (digest == self.digest).then_some(stamp)
        };
        read().ok_or_else(|| LaunchError::Changed(self.original.clone()))
    }
}

/// Opens the file at `path` when that is still its real path.
fn open_in_place(path: &Path) -> Option<File> {
    let file = files::open(path).ok()?;
    is_in_place(path).then_some(file)
}

/// Whether no part of `path` became a link.
fn is_in_place(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|real| real == path)
}

fn changed(file: &BoundFile) -> LaunchError {
    LaunchError::Changed(file.real_path.clone())
}

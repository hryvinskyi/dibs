//! A program to give secrets to. It does what its first argument says:
//!
//! - `report` writes what it was started with, one thing to a line;
//! - `write <count> <count>` writes that many bytes to its standard output and its standard error;
//! - `listen <name>` opens a socket of that name among its temporary files, and says where and what rights
//!   their folder has.

#[cfg(unix)]
fn main() -> std::io::Result<()> {
    recipient::run()
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
mod recipient {
    use std::env;
    use std::fs::{self, File};
    use std::io::{self, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::process::{Command, Stdio};
    use std::thread;

    pub fn run() -> io::Result<()> {
        let arguments: Vec<_> = env::args().collect();
        match arguments.get(1).map(String::as_str) {
            Some("write") => {
                let count = |index: usize| -> u64 {
                    arguments
                        .get(index)
                        .and_then(|count| count.parse().ok())
                        .unwrap_or(0)
                };
                let (to_stdout, to_stderr) = (count(2), count(3));
                let errors = thread::spawn(move || fill(b'e', to_stderr, io::stderr()));
                fill(b'o', to_stdout, io::stdout())?;
                errors.join().unwrap_or(Ok(()))
            }
            Some("listen") => {
                let folder = env::temp_dir();
                let socket = folder.join(arguments.get(2).map_or("socket", String::as_str));
                UnixListener::bind(&socket)?;
                println!("listens {}", socket.display());
                println!(
                    "rights {:o}",
                    fs::metadata(folder)?.permissions().mode() & 0o7777
                );
                Ok(())
            }
            // As an interpreter it is given more words before this one.
            _ => report(&arguments),
        }
    }

    fn fill(byte: u8, count: u64, mut to: impl Write) -> io::Result<()> {
        io::copy(&mut io::repeat(byte).take(count), &mut to)?;
        to.flush()
    }

    fn report(arguments: &[String]) -> io::Result<()> {
        // Before anything else is opened here.
        let descriptors = descriptors()?;
        for argument in arguments {
            println!("argument {argument}");
        }
        println!("program {}", env::current_exe()?.display());
        println!("folder {}", env::current_dir()?.display());
        for descriptor in descriptors {
            println!("descriptor {descriptor}");
        }
        for (name, value) in env::vars() {
            println!("variable {name}={value}");
            if let Some(name) = name.strip_prefix("YW_SECRET_FD_") {
                let mut given = String::new();
                File::open(format!("/dev/fd/{value}"))?.read_to_string(&mut given)?;
                println!("value {name}={given}");
            }
        }
        for argument in arguments.iter().filter(|word| word.starts_with("/dev/fd/")) {
            println!("script {}", fs::read_to_string(argument)?.len());
        }
        println!("input {}", io::copy(&mut io::stdin(), &mut io::sink())?);
        Ok(())
    }

    /// The numbers of the descriptors that are open, as far up as one could be expected. A shell gets
    /// the same ones and tries to copy each. The names at `/dev/fd` are no way to ask: macOS leaves one
    /// out now and then while other programs ask too.
    fn descriptors() -> io::Result<Vec<String>> {
        // The copy goes to a number that is free, or the shell would keep one of its own meanwhile.
        let script =
            "exec 2>/dev/null; for ((n = 0; n < 200; n++)); do : 200<&$n && echo $n; done; :";
        let found = Command::new("/bin/bash")
            .args(["-c", script])
            .stdin(Stdio::inherit())
            .stderr(Stdio::inherit())
            .output()?;
        let found = String::from_utf8(found.stdout).map_err(io::Error::other)?;
        Ok(found.lines().map(str::to_owned).collect())
    }
}

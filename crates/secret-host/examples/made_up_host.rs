//! A host process of its own over the home it is given, with the real files, programs and signals, and
//! a made-up vault and person. Every run is allowed for always with its output returned, and every value
//! typed is `made-up value`; for the secret `broken`, the window fails with that value in its words. It
//! says `serves` once it does, and ends also when its standard input does.

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    made_up::main()
}

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
mod made_up {
    use std::error::Error;
    use std::path::Path;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::{env, io, thread};

    use yw_secret::fakes::{
        FakeApprover, FakeAuthenticator, FakeOutputWindow, FakeSecretEntry, FakeVault,
    };
    use yw_secret::model::{Approval, Declined, Fixed, Output, Permissions, Scope, SecretValue};
    use yw_secret::use_cases::Ports;
    use yw_secret_host::{
        Account, End, FileBinder, Host, JournalFile, KernelProcesses, Log, Places, PrivateRuns,
        SealedOutputs, SystemClock, SystemRandom, end_on_signals, keep_no_core_files,
        say_only_where_a_thread_failed,
    };

    const VALUE: &str = "made-up value";

    pub fn main() -> ExitCode {
        match serve() {
            Ok(End::Told) => ExitCode::SUCCESS,
            Ok(End::Displaced) => ExitCode::from(3),
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        }
    }

    fn serve() -> Result<End, Box<dyn Error>> {
        say_only_where_a_thread_failed();
        keep_no_core_files()?;
        let home = env::args_os().nth(1).ok_or("a home is needed")?;
        let places = Places::under(Path::new(&home));
        let account = Account::current()?.with_home(Path::new(&home));
        let clock = Arc::new(SystemClock);
        let random = Arc::new(SystemRandom);
        let runs = Arc::new(PrivateRuns::new(places.clone(), account, random.clone()));
        let ports = Ports {
            vault: Arc::new(FakeVault::default()),
            journal: Arc::new(JournalFile::new(places.clone())),
            binder: Arc::new(FileBinder::new()),
            launcher: runs.clone(),
            outputs: Arc::new(SealedOutputs::new(places.clone(), random.clone())),
            approver: Arc::new(FakeApprover::new(|_| {
                Ok(Approval {
                    scope: Scope::Always,
                    fixed: Fixed::All,
                    permissions: Permissions {
                        output: Output::Returned,
                        ..Permissions::default()
                    },
                })
            })),
            secret_entry: Arc::new(FakeSecretEntry::new(|ask| {
                let broken = ask.name.as_str() == "broken";
                assert!(!broken, "the window broke over {VALUE}");
                SecretValue::parse(VALUE).map_err(|_| Declined::Unavailable)
            })),
            authenticator: Arc::new(FakeAuthenticator::confirming()),
            output_window: Arc::new(FakeOutputWindow::default()),
            processes: Arc::new(KernelProcesses::new()),
            clock: clock.clone(),
            random,
        };
        let host = Host::new(ports, Log::new(io::stderr(), clock)).at_start(move |log| {
            if let Err(error) = runs.clear() {
                log.problem("clearing the runs", &error);
            }
        });
        let stop = host.stopper();
        end_on_signals(&stop)?;
        let serving = host.serve(&places)?;
        println!("serves");
        thread::spawn(move || {
            let _ = io::copy(&mut io::stdin(), &mut io::sink());
            stop.stop();
        });
        Ok(serving.wait())
    }
}

//! One keychain file of a test, what other programs do to it, and the vault over it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::{fs, io};

use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
use security_framework::os::macos::keychain::{CreateOptions, SecKeychain};
use security_framework::random::SecRandom;
use tempfile::TempDir;
use yw_secret::model::{JournalKey, OutputKey, SecretName, SecretValue, VaultDocument, VaultId};
use yw_secret::ports::{Random, RandomUnavailable};
use yw_secret_macos::{KeychainVault, PointerStore};

pub const PASSWORD: &str = "a made-up password";
pub const SERVICE: &str = "yw test vault";

/// A pointer in memory, whose writing a test can make fail.
#[derive(Default)]
pub struct Pointer {
    name: Mutex<Option<String>>,
    failing: Mutex<bool>,
}

impl Pointer {
    pub fn get(&self) -> Option<String> {
        self.name.lock().unwrap().clone()
    }

    pub fn set(&self, name: Option<&str>) {
        *self.name.lock().unwrap() = name.map(str::to_owned);
    }

    pub fn fail(&self) {
        *self.failing.lock().unwrap() = true;
    }
}

impl PointerStore for Pointer {
    fn read(&self) -> io::Result<Option<String>> {
        Ok(self.get())
    }

    fn write(&self, name: &str) -> io::Result<()> {
        if *self.failing.lock().unwrap() {
            return Err(io::Error::other("the disk is full"));
        }
        self.set(Some(name));
        Ok(())
    }
}

struct SystemRandom;

impl Random for SystemRandom {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        SecRandom::default()
            .copy_bytes(bytes)
            .map_err(|_| RandomUnavailable)
    }
}

/// A keychain file of its own for one test. It goes with its directory.
pub struct Bench {
    pub dir: TempDir,
    pub pointer: Arc<Pointer>,
}

impl Bench {
    pub fn new() -> Self {
        let bench = Self {
            dir: tempfile::tempdir().unwrap(),
            pointer: Arc::default(),
        };
        CreateOptions::new()
            .password(PASSWORD)
            .create(bench.keychain())
            .unwrap();
        bench
    }

    pub fn keychain(&self) -> PathBuf {
        self.dir.path().join("vault.keychain-db")
    }

    /// A vault over the file, as a host process that starts makes it.
    pub fn vault(&self) -> KeychainVault {
        KeychainVault::new(
            self.keychain(),
            SERVICE,
            self.pointer.clone(),
            Arc::new(SystemRandom),
        )
        .unwrap()
    }

    /// The accounts of the items of `service`, in order. An item without one counts as `None`.
    pub fn accounts_of(&self, service: &str) -> Vec<Option<String>> {
        let keychain = SecKeychain::open(self.keychain()).unwrap();
        let found = ItemSearchOptions::new()
            .keychains(&[keychain])
            .class(ItemClass::generic_password())
            .service(service)
            .limit(Limit::All)
            .load_attributes(true)
            .search();
        let mut accounts: Vec<_> = match found {
            Ok(items) => items
                .iter()
                .map(|item| item.simplify_dict().unwrap().remove("acct"))
                .collect(),
            // There is none.
            Err(error) if error.code() == -25300 => Vec::new(),
            Err(error) => panic!("the items could not be listed: {error}"),
        };
        accounts.sort();
        accounts
    }

    pub fn accounts(&self) -> Vec<Option<String>> {
        self.accounts_of(SERVICE)
    }

    /// Another program adds an item any program may read.
    pub fn plant(&self, service: &str, account: &str, content: &[u8]) {
        let hex: String = content.iter().map(|byte| format!("{byte:02x}")).collect();
        self.security(&[
            "add-generic-password",
            "-A",
            "-s",
            service,
            "-a",
            account,
            "-X",
            &hex,
        ]);
    }

    /// Another program deletes an item.
    pub fn take_away(&self, account: &str) {
        self.security(&["delete-generic-password", "-s", SERVICE, "-a", account]);
    }

    pub fn lock(&self) {
        self.security(&["lock-keychain"]);
    }

    pub fn unlock(&self) {
        self.security(&["unlock-keychain", "-p", PASSWORD]);
    }

    fn security(&self, arguments: &[&str]) {
        succeed(
            Command::new("/usr/bin/security")
                .args(arguments)
                .arg(self.keychain()),
        );
    }
}

/// Runs a command that has to succeed.
pub fn succeed(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
    output
}

/// A document of one secret with `value`.
pub fn document(value: &str) -> VaultDocument {
    VaultDocument::new(
        VaultId::from_bytes([1; 16]),
        JournalKey::from_bytes([2; 32]),
        OutputKey::from_bytes([3; 32]),
    )
    .with_secret(
        SecretName::parse("made-up").unwrap(),
        SecretValue::parse(value).unwrap(),
        OutputKey::from_bytes([4; 32]),
    )
}

/// A file made executable.
pub fn write_program(path: &Path, content: &[u8]) {
    use std::os::unix::fs::PermissionsExt;

    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

//! Which programs the system gives the vault's content to, by the signature they run under.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use security_framework::os::macos::keychain::CreateOptions;

use crate::support::{Bench, PASSWORD, SERVICE, succeed, write_program};

/// The value the helper keeps.
const VALUE: &str = "a-made-up-value";

/// What every copy of the helper says it is. The identifier alone is no proof of who signed.
const IDENTIFIER: &str = "com.example.yw-secret-vault-helper";

/// An identity to sign with, in a keychain file of its own that is in no search list.
struct Identity {
    keychain: PathBuf,
    fingerprint: String,
}

impl Identity {
    /// Makes one. Every one has the same name.
    fn new(dir: &Path, file: &str) -> Self {
        let at = |extension: &str| dir.join(file).with_extension(extension);
        fs::write(
            at("cnf"),
            "[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n\
             [dn]\nCN=yw test\n\
             [ext]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\n\
             extendedKeyUsage=critical,codeSigning\n",
        )
        .unwrap();
        let openssl = || Command::new("/usr/bin/openssl");
        succeed(
            openssl()
                .args([
                    "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
                ])
                .arg("-config")
                .arg(at("cnf"))
                .arg("-keyout")
                .arg(at("key"))
                .arg("-out")
                .arg(at("pem")),
        );
        succeed(
            openssl()
                .args(["pkcs12", "-export", "-passout", "pass:made-up", "-inkey"])
                .arg(at("key"))
                .arg("-in")
                .arg(at("pem"))
                .arg("-out")
                .arg(at("p12")),
        );
        let keychain = at("keychain-db");
        CreateOptions::new()
            .password(PASSWORD)
            .create(&keychain)
            .unwrap();
        let security = || Command::new("/usr/bin/security");
        succeed(
            security()
                .arg("import")
                .arg(at("p12"))
                .arg("-k")
                .arg(&keychain)
                .args(["-P", "made-up", "-T", "/usr/bin/codesign"]),
        );
        succeed(
            security()
                .args(["set-key-partition-list", "-s", "-S", "apple-tool:,apple:"])
                .args(["-k", PASSWORD])
                .arg(&keychain),
        );
        let printed = succeed(
            openssl()
                .args(["x509", "-noout", "-fingerprint", "-sha1", "-in"])
                .arg(at("pem")),
        );
        let printed = String::from_utf8(printed.stdout).unwrap();
        let (_, fingerprint) = printed.trim().split_once('=').unwrap();
        Self {
            keychain,
            fingerprint: fingerprint.replace(':', ""),
        }
    }

    /// A copy of the helper, of the given build, signed with this identity.
    fn sign(&self, path: PathBuf, build: &[u8; 4]) -> PathBuf {
        const MARK: &[u8] = b"yw-secret-vault-helper build ";
        let mut program = fs::read(env!("CARGO_BIN_EXE_yw-secret-vault-helper")).unwrap();
        let mark = program
            .windows(MARK.len())
            .position(|bytes| bytes == MARK)
            .unwrap()
            + MARK.len();
        program[mark..mark + build.len()].copy_from_slice(build);
        write_program(&path, &program);
        succeed(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--timestamp=none", "--identifier", IDENTIFIER])
                .arg("--keychain")
                .arg(&self.keychain)
                .args(["--sign", &self.fingerprint])
                .arg(&path),
        );
        path
    }
}

fn helper(program: &Path, bench: &Bench, what: &str, value: Option<&str>) -> Output {
    Command::new(program)
        .arg(what)
        .arg(bench.keychain())
        .arg(SERVICE)
        .arg(bench.dir.path().join("pointer"))
        .args(value)
        .output()
        .unwrap()
}

/// A vault that a signed helper made, the helper, and the identity.
fn kept() -> (Bench, PathBuf, Identity) {
    let bench = Bench::new();
    let identity = Identity::new(bench.dir.path(), "identity");
    let host = identity.sign(bench.dir.path().join("host"), b"0001");
    let kept = helper(&host, &bench, "keep", Some(VALUE));
    assert_eq!(kept.stdout, b"kept\n", "{kept:?}");
    (bench, host, identity)
}

#[test]
fn a_rebuild_under_the_same_identity_opens_the_vault_and_a_program_signed_otherwise_does_not() {
    let (bench, _, identity) = kept();
    let path = |name: &str| bench.dir.path().join(name);
    let other = Identity::new(bench.dir.path(), "other");
    let rebuild = identity.sign(path("rebuild"), b"0002");
    let stranger = other.sign(path("stranger"), b"0001");
    assert_eq!(
        succeed(&mut Command::new(&rebuild)).stdout,
        b"yw-secret-vault-helper build 0002\n"
    );

    let opened = helper(&rebuild, &bench, "open", None);
    let refused = helper(&stranger, &bench, "open", None);

    assert_eq!(
        String::from_utf8(opened.stdout).unwrap(),
        format!("opened {VALUE}\n")
    );
    assert!(!refused.status.success() && refused.stdout.is_empty());
    assert_eq!(
        String::from_utf8(refused.stderr).unwrap(),
        "the system refused access to the vault\n"
    );
}

/// On a desktop the system opens a dialog for this one, so it runs only where somebody asked for it with
/// `YW_TEST_KEYCHAIN_PROMPT=1`. The dialog may stay for half a minute after the program that asked has
/// ended. Whatever is answered in it then reaches nobody.
#[test]
fn the_system_s_own_tool_does_not_print_the_vault() {
    if std::env::var("YW_TEST_KEYCHAIN_PROMPT").as_deref() != Ok("1") {
        eprintln!("skipped: YW_TEST_KEYCHAIN_PROMPT is not 1");
        return;
    }
    let (bench, host, _) = kept();

    let mut tool = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-w", "-s", SERVICE])
        .arg(bench.keychain())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let asked = Instant::now();
    while tool.try_wait().unwrap().is_none() && asked.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let waited = tool.try_wait().unwrap().is_none();
    tool.kill().unwrap();
    let ended = tool.wait_with_output().unwrap();
    eprintln!("the tool waited for an answer: {waited}; it ended as {ended:?}");

    assert!(ended.stdout.is_empty(), "it printed something");
    assert!(waited || !ended.status.success(), "{ended:?}");
    let opened = helper(&host, &bench, "open", None);
    assert_eq!(
        opened.stdout,
        format!("opened {VALUE}\n").into_bytes(),
        "there was something to print"
    );
}

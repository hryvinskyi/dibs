//! The `yw-server` binary: it starts on an ephemeral port against a fresh database file and
//! answers `/health`, and it refuses a configuration naming the variable at fault, or a channel
//! it cannot set up before it opens the database.

#[cfg(test)]
mod binary {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    const BINARY: &str = env!("CARGO_BIN_EXE_yw-server");

    /// Kills the server when the test ends, however it ends.
    struct Running(Child);

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// The address the server logged that it listens on.
    fn listening_address(child: &mut Child) -> SocketAddr {
        started(child).0
    }

    /// The address the server logged that it listens on, and the log entries written before it.
    fn started(child: &mut Child) -> (SocketAddr, Vec<serde_json::Value>) {
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(entry) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if sender.send(entry).is_err() {
                    break;
                }
            }
        });
        let mut before = Vec::new();
        loop {
            let entry = receiver.recv_timeout(Duration::from_secs(30)).unwrap();
            if entry["fields"]["message"] == "listening" {
                let address = entry["fields"]["address"]
                    .as_str()
                    .unwrap()
                    .parse()
                    .unwrap();
                return (address, before);
            }
            before.push(entry);
        }
    }

    /// The exit status of a server that must stop on its own within ten seconds, and what it
    /// wrote on standard error.
    fn stopped(mut server: Running) -> (Option<i32>, String) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = server.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the server still runs after 10 seconds"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut stderr = String::new();
        server
            .0
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (status.code(), stderr)
    }

    fn get(address: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn the_binary_serves_health_on_an_ephemeral_port() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("yw.db");
        let child = Command::new(BINARY)
            .env_clear()
            .env("YW_DATABASE", &database)
            .env("YW_LISTEN", "127.0.0.1:0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut running = Running(child);
        let address = listening_address(&mut running.0);
        let health = get(address, "/health");
        assert!(health.starts_with("HTTP/1.1 200"), "{health}");
        assert!(
            health
                .to_ascii_lowercase()
                .contains("cache-control: no-store")
        );
        assert!(health.ends_with(r#"{"ok":true}"#), "{health}");
        let me = get(address, "/v1/me");
        assert!(me.starts_with("HTTP/1.1 401"), "{me}");
        assert!(database.exists());
    }

    #[test]
    fn a_refused_configuration_exits_2_naming_the_variable() {
        let missing = Command::new(BINARY).env_clear().output().unwrap();
        assert_eq!(missing.status.code(), Some(2));
        let stderr = String::from_utf8(missing.stderr).unwrap();
        assert!(stderr.contains("YW_DATABASE is not set"), "{stderr}");
        let invalid = Command::new(BINARY)
            .env_clear()
            .env("YW_DATABASE", "yw.db")
            .env("YW_LISTEN", "nowhere")
            .output()
            .unwrap();
        assert_eq!(invalid.status.code(), Some(2));
        let stderr = String::from_utf8(invalid.stderr).unwrap();
        assert!(stderr.contains("YW_LISTEN is not valid"), "{stderr}");
    }

    #[test]
    fn a_channel_it_cannot_set_up_exits_2_before_the_database_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("yw.db");
        let server = Running(
            Command::new(BINARY)
                .env_clear()
                .env("YW_DATABASE", &database)
                .env("YW_LISTEN", "127.0.0.1:0")
                .env("YW_PUBLIC_URL", "https://yw.example.com")
                .env("YW_SMTP_HOST", "smtp.example.com")
                .env("YW_SMTP_FROM", "nobody-at-example")
                .env("YW_SMTP_USERNAME", "yw")
                .env("YW_SMTP_PASSWORD", "made-up-smtp-password")
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let (status, stderr) = stopped(server);
        assert_eq!(status, Some(2), "{stderr}");
        assert!(stderr.contains("the email channel"), "{stderr}");
        assert!(!stderr.contains("nobody-at-example"), "{stderr}");
        assert!(!stderr.contains("made-up-smtp-password"), "{stderr}");
        assert!(!database.exists());
    }

    #[test]
    fn a_token_key_file_of_another_length_exits_2_naming_it_before_the_database_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("yw.db");
        let key = dir.path().join("token.key");
        std::fs::write(&key, [7u8; 16]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o400)).unwrap();
        }
        let server = Running(
            Command::new(BINARY)
                .env_clear()
                .env("YW_DATABASE", &database)
                .env("YW_LISTEN", "127.0.0.1:0")
                .env("YW_TOKEN_KEY_FILE", &key)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let (status, stderr) = stopped(server);
        assert_eq!(status, Some(2), "{stderr}");
        assert!(stderr.contains(&key.display().to_string()), "{stderr}");
        assert!(stderr.contains("32 bytes"), "{stderr}");
        assert!(!database.exists());
    }

    #[test]
    fn the_older_name_of_the_database_is_read_and_named_in_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("x.db");
        let child = Command::new(BINARY)
            .env_clear()
            .env("DIBS_DATABASE", &database)
            .env("YW_LISTEN", "127.0.0.1:0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut running = Running(child);
        let (address, log) = started(&mut running.0);
        let health = get(address, "/health");
        assert!(health.starts_with("HTTP/1.1 200"), "{health}");
        assert!(database.exists());
        let named: Vec<&serde_json::Value> = log
            .iter()
            .filter(|entry| {
                entry["fields"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("DIBS_DATABASE"))
            })
            .collect();
        assert_eq!(named.len(), 1, "{log:?}");
        assert_eq!(named[0]["level"], "WARN", "{log:?}");
    }

    #[test]
    fn two_names_of_the_database_set_to_different_files_exit_2_before_either_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("a.db");
        let old = dir.path().join("b.db");
        let server = Running(
            Command::new(BINARY)
                .env_clear()
                .env("YW_DATABASE", &new)
                .env("DIBS_DATABASE", &old)
                .env("YW_LISTEN", "127.0.0.1:0")
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let (status, stderr) = stopped(server);
        assert_eq!(status, Some(2), "{stderr}");
        assert!(
            stderr.contains("YW_DATABASE") && stderr.contains("DIBS_DATABASE"),
            "{stderr}"
        );
        assert!(!new.exists() && !old.exists());
    }

    /// Sends `PUT path` with `body` as `bearer`, and answers the whole response.
    fn put(address: SocketAddr, path: &str, bearer: &str, body: &str) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "PUT {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {bearer}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    /// Sends `GET path` as `bearer`, and answers the whole response.
    fn get_as(address: SocketAddr, path: &str, bearer: &str) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {bearer}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn a_stored_token_is_checked_with_the_github_its_variable_names() {
        let github = yw_fake_endpoints::FakeGitHub::start().unwrap();
        let token = "ghp_binaryMadeUpToken0000000000000000000";
        github.user(token, "alice", Some("repo, project"));
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("yw.db");
        let key = dir.path().join("token.key");
        std::fs::write(&key, [7u8; 32]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let init = Command::new(BINARY)
            .env_clear()
            .env("YW_DATABASE", &database)
            .args([
                "admin",
                "init",
                "--project",
                "widgets",
                "--admin",
                "alice",
                "--name",
                "Alice",
            ])
            .output()
            .unwrap();
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        let member = String::from_utf8(init.stdout).unwrap().trim().to_owned();
        let child = Command::new(BINARY)
            .env_clear()
            .env("YW_DATABASE", &database)
            .env("YW_LISTEN", "127.0.0.1:0")
            .env("YW_TOKEN_KEY_FILE", &key)
            .env("YW_GITHUB_API_URL", github.url())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut running = Running(child);
        let address = listening_address(&mut running.0);
        let stored = put(address, "/v1/tracker/token", &member, token);
        assert!(stored.starts_with("HTTP/1.1 200"), "{stored}");
        assert!(stored.contains(r#""login":"alice""#), "{stored}");
        let asked: Vec<_> = github
            .requests()
            .into_iter()
            .filter(|request| request.method == "GET" && request.path == "/user")
            .collect();
        assert_eq!(asked.len(), 1);
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {token}").as_str())
        );
        let status = get_as(address, "/v1/tracker/status", &member);
        assert!(status.starts_with("HTTP/1.1 409"), "{status}");
        assert!(status.contains(r#""code":"tracker_off""#), "{status}");
    }
}

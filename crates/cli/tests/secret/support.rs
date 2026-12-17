//! What the tests read out of what a command gave.

use std::process::{Command, Output};

use serde_json::Value;

use crate::machine::{Machine, SECRET, VALUE, finish};

/// What a command said, all of it text. **No command says the value**, so each is looked at for it here,
/// whatever the test is about.
pub struct Said {
    pub status: i32,
    pub out: String,
    pub err: String,
}

impl Said {
    pub fn of(output: &Output) -> Self {
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
        let said = Self {
            status: output.status.code().unwrap(),
            out: text(&output.stdout),
            err: text(&output.stderr),
        };
        assert!(
            !said.out.contains(VALUE) && !said.err.contains(VALUE),
            "{said:?}"
        );
        said
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|_| panic!("no JSON: {self:?}"))
    }
}

impl std::fmt::Debug for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exit {}\nstdout: {}\nstderr: {}",
            self.status, self.out, self.err
        )
    }
}

impl Machine {
    /// What `yw secret` says to `args`.
    pub fn said(&self, args: &[&str]) -> Said {
        Said::of(&finish(self.yw(args)))
    }

    /// What it says to `args`, as data.
    pub fn data(&self, args: &[&str]) -> Value {
        self.said(&[args, &["--json"]].concat()).json()
    }

    /// `yw secret run` for the program `name` in the folder with the secret.
    pub fn run(&self, options: &[&str], name: &str) -> Command {
        let env = format!("TOKEN={SECRET}");
        let given = ["run", "--env", &env, "--reason", "to deploy"];
        self.yw(&[&given[..], options, &["--", name]].concat())
    }
}

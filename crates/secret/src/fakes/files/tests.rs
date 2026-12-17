use std::sync::Arc;

use crate::model::testing::{first, mappings, path};
use crate::model::{
    AbsolutePath, Fixed, Permissions, Shape, UseRequest, UseRequestParts, VaultDocument,
};
use crate::ports::{BindProblem, Binder, LaunchError, LaunchOrder, Launcher, Withdrawal};

use super::*;

const SCRIPT: &str = "#!/usr/bin/env bash\necho done\n";

fn files() -> Arc<MemoryFiles> {
    let files = MemoryFiles::default();
    files.write_program("/bin/bash", "bash");
    files.write_program("/work/deploy.sh", SCRIPT);
    files.write("/work/first.conf", "first");
    files.write("/work/second.conf", "second");
    files.link("/work/link.conf", "/etc/tool.conf");
    files.write("/etc/tool.conf", "tool");
    Arc::new(files)
}

fn request(bind: Vec<AbsolutePath>) -> UseRequest {
    UseRequest::new(UseRequestParts {
        program: "./deploy.sh".to_owned(),
        arguments: vec!["first.conf".to_owned(), "second.conf".to_owned()],
        folder: path("/work"),
        mappings: mappings(&[("PASS", "deploy-password")]),
        bind,
        asker: None,
    })
    .unwrap()
}

#[test]
fn a_file_named_among_the_free_arguments_may_change_or_go() {
    let files = files();
    let binder = FakeBinder::new(files.clone());
    let request = request(Vec::new());
    let shape = Shape {
        fixed: first(1),
        bound: Default::default(),
    };
    let key = || binder.bind(&request, &shape).unwrap().key();

    let approved = key();
    files.write("/work/second.conf", "changed");
    assert_eq!(key(), approved);
    files.remove("/work/second.conf");
    assert_eq!(key(), approved);
    files.write("/work/first.conf", "changed");
    assert_ne!(key(), approved);
}

#[test]
fn a_binding_follows_links_and_resolves_the_interpreter() {
    let binder = FakeBinder::new(files());
    let request = request(vec![path("/work/link.conf")]);
    let bound = binder.bind(&request, &request.exact_shape()).unwrap();
    let paths: Vec<_> = bound.files().map(|file| file.real_path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/work/deploy.sh",
            "/bin/bash",
            "/work/first.conf",
            "/work/second.conf",
            "/etc/tool.conf"
        ]
    );
    assert_eq!(bound.fixed(), Fixed::All);
    let script = bound.script().unwrap();
    assert_eq!(script.text.text(), Some(SCRIPT));
}

#[test]
fn a_missing_bound_file_is_a_problem_and_not_a_smaller_binding() {
    let binder = FakeBinder::new(files());
    let request = request(vec![path("/etc/missing")]);
    let problem = binder.bind(&request, &request.exact_shape());
    assert!(
        matches!(problem, Err(BindProblem::File { .. })),
        "{problem:?}"
    );
}

#[test]
fn a_program_whose_file_changed_after_the_binding_does_not_start() {
    let files = files();
    let request = request(Vec::new());
    let bound = FakeBinder::new(files.clone())
        .bind(&request, &request.exact_shape())
        .unwrap();
    let document = VaultDocument::new(
        crate::model::VaultId::from_bytes([1; 16]),
        crate::model::JournalKey::from_bytes([2; 32]),
        crate::model::OutputKey::from_bytes([3; 32]),
    )
    .with_secret(
        crate::model::SecretName::parse("deploy-password").unwrap(),
        crate::model::SecretValue::parse("made-up").unwrap(),
        crate::model::OutputKey::from_bytes([3; 32]),
    );
    let values = document.values_for(bound.mappings()).unwrap();
    let launcher = FakeLauncher::new(files.clone());
    let withdrawal = Withdrawal::default();
    let launch = || {
        launcher.launch(&LaunchOrder {
            bound: &bound,
            permissions: Permissions::default(),
            values: &values,
            withdrawal: &withdrawal,
        })
    };

    assert!(launch().is_ok());
    files.write("/work/first.conf", "changed");
    assert!(matches!(launch(), Err(LaunchError::Changed(at)) if at == path("/work/first.conf")));
    assert_eq!(launcher.started().len(), 1);
}

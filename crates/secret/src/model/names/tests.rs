use crate::model::*;

#[test]
fn a_secret_is_named_in_lowercase_letters_digits_and_three_marks() {
    let longest = "a".repeat(64);
    for name in ["a", "0", "dev-1_db.password", &longest] {
        assert_eq!(
            SecretName::parse(name).map(String::from),
            Ok(name.to_owned())
        );
    }
    let too_long = "a".repeat(65);
    for name in ["", "-a", ".a", "_a", "Api", "a b", "a/b", "é", &too_long] {
        assert!(SecretName::parse(name).is_err(), "{name:?}");
    }
}

#[test]
fn a_variable_is_a_c_identifier() {
    let longest = "A".repeat(64);
    for name in ["PASS", "_pass2", &longest] {
        assert_eq!(
            VariableName::parse(name).map(String::from),
            Ok(name.to_owned())
        );
    }
    let too_long = "A".repeat(65);
    for name in ["", "2PASS", "A-B", "A=B", "É", &too_long] {
        assert_eq!(
            VariableName::parse(name),
            Err(VariableNameError::Malformed),
            "{name:?}"
        );
    }
}

#[test]
fn a_variable_that_steers_the_program_cannot_carry_a_secret() {
    let fixed = ["HOME", "USER", "LOGNAME", "SHELL", "PATH", "LANG", "TMPDIR"];
    let exact = [
        "BASH_ENV",
        "BASHOPTS",
        "DEVELOPER_DIR",
        "ENV",
        "IFS",
        "NODE_OPTIONS",
        "NODE_PATH",
        "PERLLIB",
        "PHP_INI_SCAN_DIR",
        "PHPRC",
        "RUBYLIB",
        "RUBYOPT",
        "SDKROOT",
        "SHELLOPTS",
        "TOOLCHAINS",
        "ZDOTDIR",
    ];
    let families = [
        "DYLD_INSERT_LIBRARIES",
        "LD_PRELOAD",
        "PERL5OPT",
        "PYTHONSTARTUP",
        "GIT_SSH_COMMAND",
        "SSH_ASKPASS",
        "xcrun_nocache",
        "YW_SECRET_FD_PASS",
    ];
    for name in fixed.into_iter().chain(exact).chain(families) {
        assert_eq!(
            VariableName::parse(name),
            Err(VariableNameError::Reserved),
            "{name}"
        );
    }
    // Only the whole name is taken, not every name that begins like it.
    for name in [
        "ENVIRONMENT_KEY",
        "PATH_TOKEN",
        "LDAP_PASSWORD",
        "GITHUB_TOKEN",
    ] {
        assert!(VariableName::parse(name).is_ok(), "{name}");
    }
}

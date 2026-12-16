use std::path::Path;

use super::*;

const FILE: &str = "/run/secrets/yw/token.key";

#[test]
fn a_key_file_of_thirty_two_bytes_its_owners_alone_is_taken() {
    for mode in [Some(0o100_400), Some(0o100_600), None] {
        assert_eq!(
            check(Path::new(FILE), NamedBy::Variable, 32, mode),
            Ok(()),
            "{mode:?}"
        );
    }
}

#[test]
fn a_key_file_is_refused_naming_the_file_what_named_it_and_the_rule_it_breaks() {
    let variable = (NamedBy::Variable, "YW_TOKEN_KEY_FILE");
    let option = (NamedBy::SourceKeyOption, "--source-key");
    let cases = [
        (variable, 31, Some(0o100_400), "32 bytes"),
        (variable, 33, Some(0o100_400), "32 bytes"),
        (variable, 0, None, "32 bytes"),
        (variable, 32, Some(0o100_440), "its owner alone"),
        (variable, 32, Some(0o100_404), "its owner alone"),
        (option, 31, Some(0o100_400), "32 bytes"),
        (option, 32, Some(0o100_440), "its owner alone"),
    ];
    for ((named_by, name), length, mode, rule) in cases {
        let refused = check(Path::new(FILE), named_by, length, mode).unwrap_err();
        let text = refused.to_string();
        for part in [FILE, name, rule] {
            assert!(text.contains(part), "{length} {mode:?}: {text}");
        }
    }
}

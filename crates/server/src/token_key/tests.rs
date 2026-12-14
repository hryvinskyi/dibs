use std::path::Path;

use super::*;

const FILE: &str = "/run/secrets/yw/token.key";

#[test]
fn a_key_file_of_thirty_two_bytes_its_owners_alone_is_taken() {
    for mode in [Some(0o100_400), Some(0o100_600), None] {
        assert_eq!(check(Path::new(FILE), 32, mode), Ok(()), "{mode:?}");
    }
}

#[test]
fn a_key_file_is_refused_naming_the_file_and_the_rule_it_breaks() {
    let cases: [(usize, Option<u32>, &str); 5] = [
        (31, Some(0o100_400), "32 bytes"),
        (33, Some(0o100_400), "32 bytes"),
        (0, None, "32 bytes"),
        (32, Some(0o100_440), "its owner alone"),
        (32, Some(0o100_404), "its owner alone"),
    ];
    for (length, mode, rule) in cases {
        let refused = check(Path::new(FILE), length, mode).unwrap_err();
        let text = refused.to_string();
        assert!(text.contains(FILE), "{length} {mode:?}: {text}");
        assert!(
            text.contains("YW_TOKEN_KEY_FILE"),
            "{length} {mode:?}: {text}"
        );
        assert!(text.contains(rule), "{length} {mode:?}: {text}");
    }
}

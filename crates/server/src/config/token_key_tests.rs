use std::collections::HashMap;
use std::path::PathBuf;

use super::{Config, ConfigError};

fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    Config::from_lookup(|var| map.get(var).cloned())
}

#[test]
fn the_token_key_file_is_named_by_its_variable_and_its_absence_leaves_tokens_off() {
    let on = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_TOKEN_KEY_FILE", " /run/secrets/yw/token.key "),
    ])
    .unwrap();
    assert_eq!(
        on.token_key,
        Some(PathBuf::from("/run/secrets/yw/token.key"))
    );
    let off = parse(&[("YW_DATABASE", "yw.db")]).unwrap();
    assert_eq!(off.token_key, None);
}

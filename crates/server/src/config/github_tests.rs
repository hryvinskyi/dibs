use std::collections::HashMap;

use super::{Config, ConfigError};

fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    Config::from_lookup(|var| map.get(var).cloned())
}

#[test]
fn github_is_reached_at_its_public_api_unless_another_address_is_named() {
    let public = parse(&[("YW_DATABASE", "yw.db")]).unwrap();
    assert_eq!(public.github_api, "https://api.github.com");
    let named = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_GITHUB_API_URL", " http://127.0.0.1:8080/api/v3/ "),
    ])
    .unwrap();
    assert_eq!(named.github_api, "http://127.0.0.1:8080/api/v3");
}

#[test]
fn an_address_of_github_that_is_not_an_http_url_is_refused_naming_its_variable() {
    let error = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_GITHUB_API_URL", "api.github.com"),
    ])
    .unwrap_err();
    assert!(
        error.to_string().starts_with("YW_GITHUB_API_URL"),
        "{error}"
    );
}

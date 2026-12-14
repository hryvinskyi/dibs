use super::*;

const SECRET: &str = "ghp_fakeQzxvFakeQzxvFakeQzxvFakeQzxv0001";

/// Whether `text` holds any four bytes of the secret in a row.
fn shows_part_of_secret(text: &str) -> bool {
    SECRET
        .as_bytes()
        .windows(4)
        .any(|part| text.as_bytes().windows(4).any(|window| window == part))
}

#[test]
fn a_token_prints_no_part_of_its_secret() {
    let token = TrackerToken::parse(SECRET).unwrap();
    let shown = format!("{token:?} {:?}", Some(&token));
    assert!(!shows_part_of_secret(&shown), "{shown}");
    assert_eq!(token.expose(), SECRET);
}

#[test]
fn a_token_is_its_text_without_the_blanks_around_it() {
    let token = TrackerToken::from_bytes(format!("  {SECRET}\r\n").as_bytes()).unwrap();
    assert_eq!(token.expose(), SECRET);
    let longest = "a".repeat(MAX_TOKEN_CHARS);
    assert_eq!(TrackerToken::parse(&longest).unwrap().expose(), longest);
}

#[test]
fn a_text_that_cannot_be_a_token_is_refused_without_repeating_it() {
    let json = format!("{{\"token\":\"{SECRET}\"}}");
    let too_long = format!("{SECRET}{}", "a".repeat(MAX_TOKEN_CHARS));
    let cases: [(&str, Vec<u8>); 5] = [
        ("nothing", b" \n".to_vec()),
        ("a blank inside", format!("{SECRET} {SECRET}").into_bytes()),
        ("a JSON value", json.into_bytes()),
        ("longer than a token", too_long.into_bytes()),
        ("not UTF-8", [SECRET.as_bytes(), &[0xff, 0xfe]].concat()),
    ];
    for (case, body) in cases {
        let refused = TrackerToken::from_bytes(&body).err().unwrap();
        let text = format!("{refused} {refused:?}");
        assert!(!shows_part_of_secret(&text), "{case}: {text}");
    }
}

/// A row: the case, the scopes the token reports, and the scopes it lacks.
type ScopeCase = (&'static str, Option<Vec<String>>, Vec<&'static str>);

#[test]
fn a_token_needs_the_repo_and_project_scopes_unless_it_reports_none() {
    let scopes =
        |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
    let cases: [ScopeCase; 6] = [
        ("a fine-grained token reports no scopes", None, vec![]),
        (
            "both, beside others",
            Some(scopes(&["read:org", "repo", "project", "workflow"])),
            vec![],
        ),
        (
            "as gh signs in by default",
            Some(scopes(&["gist", "read:org", "repo", "workflow"])),
            vec!["project"],
        ),
        (
            "reading projects is not writing them",
            Some(scopes(&["repo", "read:project"])),
            vec!["project"],
        ),
        ("no repo", Some(scopes(&["project"])), vec!["repo"]),
        ("none at all", Some(vec![]), vec!["repo", "project"]),
    ];
    for (case, reported, missing) in cases {
        assert_eq!(missing_scopes(reported.as_deref()), missing, "{case}");
    }
}

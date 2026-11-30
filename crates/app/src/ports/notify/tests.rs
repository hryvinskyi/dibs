use super::*;

#[test]
fn a_public_address_is_https_or_loopback_http_with_no_path() {
    let cases: &[(&str, Result<&str, PublicUrlError>)] = &[
        ("https://dibs.example.com/", Ok("https://dibs.example.com")),
        ("http://localhost:8080", Ok("http://localhost:8080")),
        ("http://[::1]:8080/", Ok("http://[::1]:8080")),
        ("http://dibs.example.com", Err(PublicUrlError::NotLoopback)),
        ("ftp://dibs.example.com", Err(PublicUrlError::Scheme)),
        ("https://", Err(PublicUrlError::Host)),
        ("https://dibs.example.com/ui", Err(PublicUrlError::Path)),
        ("https://dibs.example.com/?a=1", Err(PublicUrlError::Path)),
    ];
    for (text, expected) in cases {
        let parsed = PublicUrl::parse(text);
        assert_eq!(
            parsed
                .as_ref()
                .map(PublicUrl::as_str)
                .map_err(|error| *error),
            *expected,
            "{text}"
        );
    }
    let base = PublicUrl::parse("https://dibs.example.com/").unwrap();
    assert_eq!(
        base.join("/ui/inbox/7#m-9"),
        "https://dibs.example.com/ui/inbox/7#m-9"
    );
}

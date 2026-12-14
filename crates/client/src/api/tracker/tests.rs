use super::*;

const SECRET: &str = "ghp_tpYlSXpfKtHFvUCsMehGAkWvjFAcQeWJKYuv";

#[test]
fn the_token_sent_prints_no_part_of_itself() {
    let secret = TrackerSecret::parse(&format!("{SECRET}\n")).unwrap();
    let shown = format!("{secret:?} {:?}", Some(&secret));
    assert!(
        !SECRET
            .as_bytes()
            .windows(4)
            .any(|part| shown.as_bytes().windows(4).any(|window| window == part)),
        "{shown}"
    );
    assert_eq!(secret.expose(), SECRET);
}

#[test]
fn nothing_to_send_is_no_token() {
    assert!(TrackerSecret::parse(" \n").is_none());
}

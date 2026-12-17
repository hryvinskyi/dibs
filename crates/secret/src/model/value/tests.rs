use crate::model::*;

#[test]
fn a_value_is_one_line_of_at_most_8192_bytes() {
    let longest = "v".repeat(8192);
    for text in ["v", " spaces and é ", &longest] {
        assert_eq!(SecretValue::parse(text).unwrap().expose(), text);
    }
    let too_long = format!("{longest}v");
    let refused = [
        ("", SecretValueError::Empty),
        (too_long.as_str(), SecretValueError::TooLong),
        ("two\nlines", SecretValueError::LineBreak),
        ("two\rlines", SecretValueError::LineBreak),
        ("nul\0", SecretValueError::Nul),
    ];
    for (text, why) in refused {
        assert_eq!(SecretValue::parse(text).err(), Some(why));
    }
}

#[test]
fn what_is_secret_never_prints() {
    let value = SecretValue::parse("made-up value").unwrap();
    let key = JournalKey::from_bytes([77; 32]);
    let output = OutputKey::from_bytes([77; 32]);
    let shown = format!("{value:?} {key:?} {output:?}");
    assert_eq!(shown, "SecretValue(***) JournalKey(***) OutputKey(***)");
}

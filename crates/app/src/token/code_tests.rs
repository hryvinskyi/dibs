use super::*;

#[test]
fn a_code_is_the_low_five_bits_of_the_first_ten_characters_of_a_secret() {
    let padding = "A".repeat(22);
    let cases = [
        (format!("dibs_ABCDEFGHIJ{padding}"), "ABCDEFGHJK"),
        (format!("dibs_-_98765432{padding}"), "89765432ZY"),
    ];
    for (secret, code) in cases {
        let secret = SecretToken::parse(&secret).unwrap();
        assert_eq!(confirm_code(&secret).expose(), code, "{secret:?}");
    }
}

use crate::digests::expected_files;
use crate::error::DigestError;

const CONFIG: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const TOKENIZER: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const WEIGHTS: &str = "3333333333333333333333333333333333333333333333333333333333333333";

#[test]
fn every_file_takes_the_digest_on_the_line_that_names_it() {
    let text = format!(
        "{TOKENIZER}  tokenizer.json\n{CONFIG}  config.json\n\n{WEIGHTS}  model.safetensors\n"
    );

    let files = expected_files(&text).unwrap();

    let found: Vec<(&str, &str)> = files.iter().map(|file| (file.name, file.sha256)).collect();
    assert_eq!(
        found,
        vec![
            ("config.json", CONFIG),
            ("tokenizer.json", TOKENIZER),
            ("model.safetensors", WEIGHTS),
        ]
    );
}

#[test]
fn a_file_no_line_names_is_refused_by_its_name() {
    let text = format!("{CONFIG}  config.json\n{WEIGHTS}  model.safetensors\n");

    assert_eq!(
        expected_files(&text).err(),
        Some(DigestError::Missing("tokenizer.json"))
    );
}

#[test]
fn a_line_whose_digest_is_not_one_is_refused_by_its_number() {
    let text = format!(
        "{CONFIG}  config.json\nnot-a-digest  tokenizer.json\n{WEIGHTS}  model.safetensors\n"
    );

    assert_eq!(
        expected_files(&text).err(),
        Some(DigestError::Malformed { line: 2 })
    );
}

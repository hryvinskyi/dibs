use crate::files::{ModelFile, model_version};

#[test]
fn the_version_changes_with_the_digest_of_every_file() {
    let built_for = [
        ModelFile {
            name: "config.json",
            sha256: "1111111111111111111111111111111111111111111111111111111111111111",
        },
        ModelFile {
            name: "tokenizer.json",
            sha256: "2222222222222222222222222222222222222222222222222222222222222222",
        },
        ModelFile {
            name: "model.safetensors",
            sha256: "3333333333333333333333333333333333333333333333333333333333333333",
        },
    ];
    let version = model_version(&built_for);
    for (changed, original) in built_for.iter().enumerate() {
        let mut files = built_for;
        if let Some(file) = files.get_mut(changed) {
            file.sha256 = "0000000000000000000000000000000000000000000000000000000000000000";
        }
        assert_ne!(
            model_version(&files),
            version,
            "another {} keeps the version",
            original.name
        );
    }
}

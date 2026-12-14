//! The lists of names a project declares for its items' modules, environments and work types.

use crate::hot_rule::HotRuleRegistry;
use crate::settings::{ListKind, ProjectSettings, SettingsError};
use crate::testing::{document, settings};

fn parse(json: &str) -> Result<ProjectSettings, SettingsError> {
    ProjectSettings::parse(&document(json), &HotRuleRegistry::standard())
}

#[test]
fn each_list_keeps_its_names_in_the_order_written_and_survives_a_round_trip() {
    let parsed = settings(
        r#"{"lists":{"modules":["search","billing"],
                     "environments":["production"],
                     "work_types":["code","infra","docs"]}}"#,
    );
    let lists = parsed.lists();
    assert_eq!(lists.names(ListKind::Modules), ["search", "billing"]);
    assert_eq!(lists.names(ListKind::Environments), ["production"]);
    assert_eq!(lists.names(ListKind::WorkTypes), ["code", "infra", "docs"]);
    let again =
        ProjectSettings::parse(&parsed.to_document(), &HotRuleRegistry::standard()).unwrap();
    assert_eq!(again, parsed);
    assert!(settings("{}").to_document().lists.is_empty());
}

#[test]
fn a_listed_name_is_1_to_40_lowercase_letters_digits_or_dashes_each_once() {
    let forty = "n".repeat(40);
    assert!(parse(&format!(r#"{{"lists":{{"modules":["{forty}","a-1"]}}}}"#)).is_ok());
    let rows: [(String, &str); 5] = [
        (
            format!(r#"{{"lists":{{"modules":["{forty}n"]}}}}"#),
            "lists.modules: 'nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn' is not 1 to 40 lowercase letters, digits or dashes",
        ),
        (
            r#"{"lists":{"environments":["Production"]}}"#.to_owned(),
            "lists.environments: 'Production' is not 1 to 40 lowercase letters, digits or dashes",
        ),
        (
            r#"{"lists":{"work_types":[""]}}"#.to_owned(),
            "lists.work_types: '' is not 1 to 40 lowercase letters, digits or dashes",
        ),
        (
            r#"{"lists":{"work_types":["code","code"]}}"#.to_owned(),
            "lists.work_types names 'code' twice",
        ),
        (
            r#"{"lists":{"modules":["billing"],"environments":["billing","billing"]}}"#.to_owned(),
            "lists.environments names 'billing' twice",
        ),
    ];
    for (json, message) in rows {
        assert_eq!(parse(&json).unwrap_err().to_string(), message, "{json}");
    }
}

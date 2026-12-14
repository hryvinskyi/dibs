//! How a name yw writes is matched to the options a board offers, and which column, field or
//! listed value of a project's settings a board lacks.

use crate::testing::settings;
use crate::tracker::{
    BoardMismatch, OfferedField, OptionMatch, STATUS_FIELD, board_mismatch, match_option,
};

fn offered(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn an_option_is_matched_by_its_whole_name_in_any_case_or_by_the_one_option_it_begins() {
    let options = offered(&[
        "Todo",
        "Todo later",
        "In progress",
        "Code review",
        "Closed won't do",
    ]);
    let rows = [
        ("todo", OptionMatch::Found("Todo")),
        ("code", OptionMatch::Found("Code review")),
        ("To", OptionMatch::Several(vec!["Todo", "Todo later"])),
        ("Done", OptionMatch::Missing),
    ];
    for (wanted, expected) in rows {
        assert_eq!(match_option(&options, wanted), expected, "{wanted:?}");
    }
}

/// A project listing the modules `billing` and `search` and the environment `production`, its
/// tracker writing `columns` and `fields` (each a JSON object's members).
fn project(columns: &str, fields: &str) -> crate::settings::ProjectSettings {
    settings(&format!(
        r#"{{"repos":[{{"id":"widgets","remote":"https://github.com/acme/widgets"}}],
            "lists":{{"modules":["billing","search"],"environments":["production"]}},
            "tracker":{{"kind":"github",
                "board":{{"owner":"acme","number":3,"owner_type":"organization"}},
                "repos":["acme/widgets"],"default_repo":"acme/widgets","reader":"alice",
                "columns":{{{columns}}},"fields":{{{fields}}}}}}}"#
    ))
}

/// The board every case starts from: its columns, a severity field offering S1 to S4 with their
/// words, a module field, and an environment field that takes any text.
fn board() -> Vec<(String, Vec<String>)> {
    vec![
        (
            STATUS_FIELD.to_owned(),
            offered(&["Todo", "In progress", "Code review", "Ready for QA", "Done"]),
        ),
        (
            "Severity".to_owned(),
            offered(&["S1 critical", "S2 major", "S3 minor", "S4 trivial"]),
        ),
        ("Module".to_owned(), offered(&["Billing", "Search", "Auth"])),
        ("Environment".to_owned(), Vec::new()),
    ]
}

fn check(
    settings: &crate::settings::ProjectSettings,
    board: &[(String, Vec<String>)],
) -> Option<BoardMismatch> {
    let fields: Vec<OfferedField<'_>> = board
        .iter()
        .map(|(name, options)| OfferedField { name, options })
        .collect();
    board_mismatch(settings.tracker().unwrap(), settings.lists(), &fields)
}

#[test]
fn a_board_offering_every_column_field_and_listed_value_fits_the_settings() {
    let settings = project(
        r#""published":"todo","claimed":"In progress","in_review":"Code review",
           "ready_for_qa":"Ready for QA""#,
        r#""severity":"severity","module":"Module","environment":"Environment""#,
    );
    assert_eq!(check(&settings, &board()), None);
}

#[test]
fn a_column_the_board_does_not_offer_is_named_with_the_columns_it_offers() {
    let settings = project(r#""claimed":"Doing""#, "");
    assert_eq!(
        check(&settings, &board()),
        Some(BoardMismatch::Column {
            column: "Doing".to_owned(),
            offered: offered(&["Todo", "In progress", "Code review", "Ready for QA", "Done"]),
        })
    );
    let without_status: Vec<(String, Vec<String>)> = board().into_iter().skip(1).collect();
    assert_eq!(
        check(&settings, &without_status),
        Some(BoardMismatch::Column {
            column: "Doing".to_owned(),
            offered: Vec::new(),
        }),
        "a board without a status field offers no column"
    );
}

#[test]
fn a_field_the_board_does_not_have_is_named_with_the_fields_it_has() {
    let settings = project("", r#""work_type":"Type""#);
    assert_eq!(
        check(&settings, &board()),
        Some(BoardMismatch::Field {
            field: "Type".to_owned(),
            offered: offered(&[STATUS_FIELD, "Severity", "Module", "Environment"]),
        })
    );
}

#[test]
fn every_value_a_mapped_field_can_carry_must_be_an_option_of_that_field() {
    let settings = project("", r#""module":"Module""#);
    let mut narrow = board();
    narrow[2].1 = offered(&["Billing", "Auth"]);
    assert_eq!(
        check(&settings, &narrow),
        Some(BoardMismatch::Value {
            field: "Module".to_owned(),
            value: "search".to_owned(),
            offered: offered(&["Billing", "Auth"]),
        })
    );

    let severity = project("", r#""severity":"Severity""#);
    let mut three = board();
    three[1].1 = offered(&["S1 critical", "S2 major", "S3 minor"]);
    assert_eq!(
        check(&severity, &three),
        Some(BoardMismatch::Value {
            field: "Severity".to_owned(),
            value: "S4".to_owned(),
            offered: offered(&["S1 critical", "S2 major", "S3 minor"]),
        }),
        "every severity is a value the field must offer"
    );
}

#[test]
fn a_field_that_takes_any_text_and_a_list_no_field_maps_need_no_options() {
    let settings = project("", r#""environment":"Environment""#);
    let mut board = board();
    board[2].1 = offered(&["Auth"]);
    assert_eq!(
        check(&settings, &board),
        None,
        "the module list is not checked while no field maps it, and the environment field takes any text"
    );
}

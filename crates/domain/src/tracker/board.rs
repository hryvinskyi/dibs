//! A board's own names: how a name yw writes is matched to an option a board offers, and which
//! column, field or listed value of a project's settings a board does not offer.

use crate::settings::{ItemLists, ListKind, TrackerSettings};

/// The name of the board field whose options are the board's columns.
pub const STATUS_FIELD: &str = "Status";

/// The severities, by the names an item's severity is written with.
const SEVERITIES: [&str; 4] = ["S1", "S2", "S3", "S4"];

/// A field of a board and the options it offers, as the tracker names them; a field that takes
/// any text offers none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfferedField<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its options.
    pub options: &'a [String],
}

/// Which option of a field a name yw writes stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionMatch<'a> {
    /// This one.
    Found(&'a str),
    /// None of them alone: the name begins each of these.
    Several(Vec<&'a str>),
    /// None.
    Missing,
}

/// The option `wanted` stands for among `offered`: the option of that whole name, its case aside;
/// else the one option whose name begins with it, so that a short name stands for an option whose
/// label carries more words. A name that begins several options stands for none of them.
pub fn match_option<'a>(offered: &'a [String], wanted: &str) -> OptionMatch<'a> {
    let wanted = wanted.to_lowercase();
    if let Some(exact) = offered
        .iter()
        .find(|option| option.to_lowercase() == wanted)
    {
        return OptionMatch::Found(exact);
    }
    let begun: Vec<&str> = offered
        .iter()
        .filter(|option| option.to_lowercase().starts_with(&wanted))
        .map(String::as_str)
        .collect();
    match begun.as_slice() {
        [] => OptionMatch::Missing,
        [one] => OptionMatch::Found(one),
        _ => OptionMatch::Several(begun),
    }
}

/// The field of `fields` named `name`, its case aside.
pub fn match_field<'a, 'b>(
    fields: &'b [OfferedField<'a>],
    name: &str,
) -> Option<&'b OfferedField<'a>> {
    let name = name.to_lowercase();
    fields
        .iter()
        .find(|field| field.name.to_lowercase() == name)
}

/// A name of a project's tracker settings that its board does not offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardMismatch {
    /// A column the board's status field does not offer.
    Column {
        /// The column, as the settings name it.
        column: String,
        /// The columns the board offers.
        offered: Vec<String>,
    },
    /// A field the board does not have.
    Field {
        /// The field, as the settings name it.
        field: String,
        /// The fields the board has.
        offered: Vec<String>,
    },
    /// A value an item's field may carry that the board's field does not offer.
    Value {
        /// The board's field, as the settings name it.
        field: String,
        /// The value.
        value: String,
        /// The options the field offers.
        offered: Vec<String>,
    },
}

/// The first name of `tracker` that the board of `fields` does not offer, matched as the tracker
/// is written to: each column among the status field's options; each mapped field among the
/// board's fields; and every value a mapped field may carry — every severity for the severity
/// field, every name of the project's list for the module, environment and work type fields —
/// among that field's options, unless it takes any text. `None` when the board offers them all.
pub fn board_mismatch(
    tracker: &TrackerSettings,
    lists: &ItemLists,
    fields: &[OfferedField<'_>],
) -> Option<BoardMismatch> {
    let columns = tracker.columns();
    let no_columns: &[String] = &[];
    let offered_columns =
        match_field(fields, STATUS_FIELD).map_or(no_columns, |status| status.options);
    for column in [
        &columns.published,
        &columns.claimed,
        &columns.in_review,
        &columns.ready_for_qa,
    ]
    .into_iter()
    .flatten()
    {
        if !matches!(
            match_option(offered_columns, column.as_str()),
            OptionMatch::Found(_)
        ) {
            return Some(BoardMismatch::Column {
                column: column.as_str().to_owned(),
                offered: offered_columns.to_vec(),
            });
        }
    }
    let mapped = tracker.fields();
    let severities: Vec<String> = SEVERITIES.iter().map(|name| (*name).to_owned()).collect();
    let carried: [(&Option<_>, &[String]); 4] = [
        (&mapped.severity, &severities),
        (&mapped.module, lists.names(ListKind::Modules)),
        (&mapped.environment, lists.names(ListKind::Environments)),
        (&mapped.work_type, lists.names(ListKind::WorkTypes)),
    ];
    for (name, values) in carried {
        let Some(name) = name.as_ref() else {
            continue;
        };
        let Some(field) = match_field(fields, name.as_str()) else {
            return Some(BoardMismatch::Field {
                field: name.as_str().to_owned(),
                offered: fields.iter().map(|field| field.name.to_owned()).collect(),
            });
        };
        if field.options.is_empty() {
            continue;
        }
        if let Some(value) = values
            .iter()
            .find(|value| !matches!(match_option(field.options, value), OptionMatch::Found(_)))
        {
            return Some(BoardMismatch::Value {
                field: name.as_str().to_owned(),
                value: value.clone(),
                offered: field.options.to_vec(),
            });
        }
    }
    None
}

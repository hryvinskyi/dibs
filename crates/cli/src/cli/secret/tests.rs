use clap::{CommandFactory, Parser};

use crate::cli::Cli;

/// The command line is kept in histories and process lists, and whoever types it may be the one the
/// value is kept from.
#[test]
fn setting_a_secret_takes_its_name_and_nothing_else() {
    let command = Cli::command();
    let set = ["secret", "set"].iter().fold(&command, |command, name| {
        command.find_subcommand(name).unwrap()
    });
    let taken: Vec<_> = set.get_arguments().map(|given| given.get_id()).collect();
    assert_eq!(taken, ["name"]);
}

#[test]
fn a_summary_is_of_one_item_and_an_output_is_opened_alone() {
    let run = "0101010101010101";
    let rows: [(&[&str], bool); 6] = [
        (&[], true),
        (&["--summary", "--item", "acme/widgets#42"], true),
        (&["--summary"], false),
        (&["--item", "acme/widgets#42"], false),
        (&["--open", run], true),
        (
            &["--open", run, "--summary", "--item", "acme/widgets#42"],
            false,
        ),
    ];
    for (given, taken) in rows {
        let line = ["yw", "secret", "log"].iter().chain(given);
        assert_eq!(Cli::try_parse_from(line).is_ok(), taken, "{given:?}");
    }
}

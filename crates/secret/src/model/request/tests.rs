use crate::model::testing::{mappings, path};
use crate::model::*;

fn parts() -> UseRequestParts {
    UseRequestParts {
        program: "deploy".to_owned(),
        arguments: vec!["--target".to_owned()],
        folder: path("/work"),
        mappings: mappings(&[("PASS", "deploy-password")]),
        bind: Vec::new(),
        asker: None,
    }
}

/// A row: the case, the change to the request, and why it is refused, if it is.
type Row = (&'static str, fn(&mut UseRequestParts), Option<RequestError>);

#[test]
fn a_request_holds_no_more_than_the_window_can_show() {
    let rows: [Row; 12] = [
        ("as it is", |_| {}, None),
        (
            "no program",
            |p| p.program.clear(),
            Some(RequestError::Program),
        ),
        (
            "a program's word too long for a path",
            |p| p.program = "p".repeat(4097),
            Some(RequestError::Program),
        ),
        (
            "256 arguments",
            |p| p.arguments = vec![String::new(); 256],
            None,
        ),
        (
            "257 arguments",
            |p| p.arguments = vec![String::new(); 257],
            Some(RequestError::TooManyArguments),
        ),
        (
            "32 KiB of arguments",
            |p| p.arguments = vec!["a".repeat(16 * 1024); 2],
            None,
        ),
        (
            "a byte more than 32 KiB of them in all",
            |p| p.arguments = vec!["a".repeat(16 * 1024), "a".repeat(16 * 1024 + 1)],
            Some(RequestError::ArgumentsTooLong),
        ),
        (
            "an argument no program can be given",
            |p| p.arguments = vec!["a\0b".to_owned()],
            Some(RequestError::Nul),
        ),
        (
            "a program's word no system can look up",
            |p| p.program = "a\0b".to_owned(),
            Some(RequestError::Nul),
        ),
        ("32 files", |p| p.bind = files(32), None),
        (
            "33 files",
            |p| p.bind = files(33),
            Some(RequestError::TooManyFiles),
        ),
        ("no arguments at all", |p| p.arguments.clear(), None),
    ];
    for (what, change, refused) in rows {
        let mut parts = parts();
        change(&mut parts);
        assert_eq!(UseRequest::new(parts).err(), refused, "{what}");
    }
}

fn files(count: usize) -> Vec<AbsolutePath> {
    (0..count).map(|n| path(&format!("/etc/{n}"))).collect()
}

#[test]
fn a_request_maps_1_to_16_variables_each_once() {
    let mapping = |n: usize| Mapping {
        variable: VariableName::parse(&format!("V{n}")).unwrap(),
        secret: SecretName::parse("shared").unwrap(),
    };
    let map = |count: usize| Mappings::new((0..count).map(mapping));
    assert_eq!(map(0), Err(MappingsError::Count));
    assert_eq!(map(17), Err(MappingsError::Count));
    assert_eq!(map(1).unwrap().iter().count(), 1);
    assert_eq!(map(16).unwrap().iter().count(), 16);
    assert_eq!(
        Mappings::new([mapping(1), mapping(1)]),
        Err(MappingsError::Duplicate)
    );
}

#[test]
fn a_reason_is_1_to_500_characters_that_say_something() {
    for reason in ["r".to_owned(), "é".repeat(500)] {
        assert_eq!(Reason::parse(&reason).map(String::from), Ok(reason));
    }
    for reason in [String::new(), " \n".to_owned(), "é".repeat(501)] {
        assert!(Reason::parse(&reason).is_err(), "{reason:?}");
    }
}

#[test]
fn an_item_is_named_on_one_line_of_at_most_200_characters() {
    let longest = "é".repeat(200);
    for label in ["acme/widgets#42", &longest] {
        assert_eq!(
            ItemLabel::parse(label).map(String::from),
            Ok(label.to_owned())
        );
    }
    let too_long = "é".repeat(201);
    for label in ["", "#1\n#2", &too_long] {
        assert!(ItemLabel::parse(label).is_err(), "{label:?}");
    }
}

#[test]
fn a_path_says_where_it_is_from_the_root() {
    let longest = format!("/{}", "p".repeat(4095));
    for text in ["/", "/work/a b", &longest] {
        assert_eq!(
            AbsolutePath::parse(text).map(String::from),
            Ok(text.to_owned())
        );
    }
    let too_long = format!("{longest}p");
    for text in ["", "work", "./work", "~/work", "/a\0b", &too_long] {
        assert!(AbsolutePath::parse(text).is_err(), "{text:?}");
    }
}

/// The system's first process ends only with the system, and 0 and what is past the kernel's own
/// range address groups of processes when a signal is sent.
#[test]
fn an_asker_is_a_process_that_can_end() {
    for number in [0, 1, u32::MAX, i32::MAX as u32 + 1] {
        assert_eq!(ProcessId::new(number), None, "{number}");
    }
    for number in [2, i32::MAX as u32] {
        assert_eq!(ProcessId::new(number).map(ProcessId::get), Some(number));
    }
}

use super::*;

/// A rule for a task ends with the process it is tied to. The process that started this one is often
/// a shell that ends with this very command, and it is no process the person knows.
#[test]
fn the_asker_is_the_process_the_agent_host_names_and_never_a_guess() {
    let registry = hosts::registry();
    let names = registry
        .adapters()
        .find_map(|host| Some((host.session_var()?, host.process_var()?)));
    let (session, process) = names.unwrap();
    type Variables<'a> = &'a [(&'a str, &'a str)];
    let rows: [(&str, Variables, Option<u32>); 4] = [
        (
            "a session and its process",
            &[(session, "a-session"), (process, "4242")],
            Some(4242),
        ),
        ("a session alone", &[(session, "a-session")], None),
        (
            "a process no rule may be tied to",
            &[(session, "a-session"), (process, "1")],
            None,
        ),
        ("no agent host", &[], None),
    ];
    for (what, variables, expected) in rows {
        let var = |name: &str| {
            let found = variables.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| (*value).to_owned())
        };
        let found = asker(&registry, var).map(ProcessId::get);
        assert_eq!(found, expected, "{what}");
    }
}

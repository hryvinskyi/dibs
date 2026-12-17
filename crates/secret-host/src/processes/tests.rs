use std::cell::Cell;

use super::*;

fn id(number: u32) -> ProcessId {
    ProcessId::new(number).unwrap()
}

#[test]
fn a_number_that_went_to_another_process_on_the_way_up_is_not_followed() {
    // 30 was started by 20, and 20 by 10. When 20 ends, 30 has no parent that can ask. Its number then
    // goes to a process that 40 started.
    let ended = Cell::new(false);
    let parent = |process: ProcessId| match (process.get(), ended.get()) {
        (30, false) => Some(id(20)),
        (20, false) => Some(id(10)),
        (20, true) => Some(id(40)),
        _ => None,
    };
    assert!(leads_up_to(id(10), id(30), parent));

    let ends_after_the_first_look = |process| {
        let found = parent(process);
        ended.set(true);
        found
    };
    assert!(!leads_up_to(id(40), id(30), ends_after_the_first_look));
}

#[test]
fn a_way_up_without_an_end_is_given_up() {
    let asked = Cell::new(0);
    let each_other = |process: ProcessId| {
        asked.set(asked.get() + 1);
        assert!(asked.get() < 100_000, "it goes on and on");
        Some(id(if process == id(20) { 30 } else { 20 }))
    };
    assert!(!leads_up_to(id(10), id(30), each_other));
}

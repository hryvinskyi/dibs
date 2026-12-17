use super::{Part, share};

const fn part(wanted: f64, least: f64) -> Part {
    Part { wanted, least }
}

#[test]
fn parts_that_fit_get_what_they_want() {
    let parts = [part(50.0, 30.0), part(20.0, 30.0), part(100.0, 40.0)];

    assert_eq!(share(170.0, &parts), [50.0, 20.0, 100.0]);
}

#[test]
fn where_the_room_is_short_the_last_part_gives_way_first_and_none_below_its_least() {
    let parts = [part(50.0, 30.0), part(80.0, 30.0), part(100.0, 40.0)];

    for (room, shares) in [
        (200.0, [50.0, 80.0, 70.0]),
        (150.0, [50.0, 60.0, 40.0]),
        (110.0, [40.0, 30.0, 40.0]),
        (10.0, [30.0, 30.0, 40.0]),
    ] {
        assert_eq!(share(room, &parts), shares, "in {room}");
    }
}

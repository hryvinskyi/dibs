use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use super::{Seat, Seats, Work};

/// A connection that sits down.
struct Arrived {
    seat: Seat,
    /// The other end, whose reads do not wait.
    there: UnixStream,
    /// What its thread talks over, so that to give up the seat alone does not end the connection.
    _here: Arc<UnixStream>,
}

fn arrive(seats: &Arc<Seats>) -> Option<Arrived> {
    let (here, there) = UnixStream::pair().unwrap();
    there.set_nonblocking(true).unwrap();
    let here = Arc::new(here);
    Some(Arrived {
        seat: seats.take(&here)?,
        there,
        _here: here,
    })
}

fn is_ended(mut there: &UnixStream) -> bool {
    there.read(&mut [0]).is_ok_and(|count| count == 0)
}

/// A connection that only sits there gives way to a newer one, and one whose request is worked on
/// never does.
#[test]
fn the_longest_seated_that_asked_nothing_yet_gives_way_once_all_seats_are_taken() {
    let seats = Arc::new(Seats::default());
    let seated: Vec<_> = (0..32).map(|_| arrive(&seats).unwrap()).collect();
    let (first, second) = (&seated[0], &seated[1]);
    assert!(first.seat.begin(&Work::Short));

    let newcomer = arrive(&seats).unwrap();

    assert!(is_ended(&second.there));
    assert!(
        !second.seat.begin(&Work::Short),
        "its seat is another one's"
    );
    for (index, arrived) in seated.iter().enumerate().filter(|(index, _)| *index != 1) {
        assert!(!is_ended(&arrived.there), "{index}");
    }
    assert!(newcomer.seat.begin(&Work::Short));
}

#[test]
fn nobody_gives_way_while_every_request_is_worked_on_and_a_seat_that_was_left_is_free() {
    let seats = Arc::new(Seats::default());
    let mut seated: Vec<_> = (0..32).map(|_| arrive(&seats).unwrap()).collect();
    assert!(
        seated
            .iter()
            .all(|arrived| arrived.seat.begin(&Work::Short))
    );
    assert!(arrive(&seats).is_none());
    seated.pop();
    assert!(arrive(&seats).is_some());
}

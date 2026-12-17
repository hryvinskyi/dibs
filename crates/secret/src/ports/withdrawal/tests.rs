use std::time::{Duration, Instant};

use super::*;

#[test]
fn a_withdrawal_reaches_a_thread_that_waits_for_it() {
    let withdrawal = Withdrawal::default();
    assert!(!withdrawal.wait(Duration::ZERO), "nobody withdrew yet");

    let started = Instant::now();
    std::thread::scope(|scope| {
        let other_side = withdrawal.clone();
        scope.spawn(move || {
            // Long enough that the other thread waits by then, as a rule.
            std::thread::sleep(Duration::from_millis(50));
            other_side.withdraw();
        });
        assert!(withdrawal.wait(Duration::from_secs(20)));
    });
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the wait went on to its limit"
    );
    assert!(withdrawal.is_withdrawn());
}

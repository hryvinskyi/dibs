use std::num::NonZeroUsize;

use crate::threads::default_threads;

#[test]
fn the_model_takes_half_the_cores_and_at_least_one() {
    let cases: &[(usize, usize)] = &[(1, 1), (8, 4)];
    for (cores, threads) in cases {
        let cores = NonZeroUsize::new(*cores).unwrap();
        assert_eq!(default_threads(cores).get(), *threads, "{cores} cores");
    }
}

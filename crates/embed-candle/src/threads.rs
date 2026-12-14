//! How many threads the model's work takes when the operator does not say.

use std::num::NonZeroUsize;

/// Half of `cores`, and at least one: a burst of embedding then leaves the other half of the host
/// to the services it shares the host with.
pub fn default_threads(cores: NonZeroUsize) -> NonZeroUsize {
    NonZeroUsize::new(cores.get() / 2).unwrap_or(NonZeroUsize::MIN)
}

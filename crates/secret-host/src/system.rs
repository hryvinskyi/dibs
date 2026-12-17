//! The clock and the random numbers of this machine.

use rand::TryRng;
use rand::rngs::SysRng;
use time::OffsetDateTime;

use yw_secret::ports::{Clock, Random, RandomUnavailable};

/// The system's clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// The system's own source of random numbers, with nothing kept between two draws.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRandom;

impl Random for SystemRandom {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        SysRng.try_fill_bytes(bytes).map_err(|_| RandomUnavailable)
    }
}

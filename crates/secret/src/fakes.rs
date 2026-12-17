//! In-memory implementations of every port, for tests of this crate and of the crates that drive its
//! use cases. They behave as the real adapters promise to: the vault keeps its document as the bytes
//! it is written in, the binder reads the files of a small file system in memory and looks at nothing
//! that is free, the launcher starts nothing after one of them changed, a process that ended is not
//! alive under its number, a journal is the text it is written in, an output is read only with the key
//! it was kept under, and nobody answers one who is gone. What a person or a program does is for the
//! test to say.

mod files;
mod journal;
mod outputs;
mod person;
mod system;
mod vault;

pub use files::{FakeBinder, FakeLauncher, MemoryFiles, StartedRun};
pub use journal::FakeJournal;
pub use outputs::FakeOutputStore;
pub use person::{FakeApprover, FakeAuthenticator, FakeOutputWindow, FakeSecretEntry, SeenAsk};
pub use system::{CountingRandom, FakeProcesses, FixedClock};
pub use vault::FakeVault;

use crate::sync::locked;

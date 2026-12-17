//! The adapters over real files and processes. Every file is in a temporary directory.

#![cfg(unix)]

#[cfg(test)]
mod account;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod binder;
#[cfg(test)]
mod caller;
#[cfg(test)]
mod directory;
#[cfg(test)]
mod interpreters;
#[cfg(test)]
mod journal;
#[cfg(test)]
mod launcher;
#[cfg(test)]
mod leaving;
#[cfg(test)]
mod machine;
#[cfg(test)]
mod outputs;
#[cfg(test)]
mod own_process;
#[cfg(test)]
mod places;
#[cfg(test)]
mod pointer;
#[cfg(test)]
mod processes;
#[cfg(test)]
mod requests;
#[cfg(test)]
mod run_folders;
#[cfg(test)]
mod support;
#[cfg(test)]
mod tasks;
#[cfg(test)]
mod trouble;

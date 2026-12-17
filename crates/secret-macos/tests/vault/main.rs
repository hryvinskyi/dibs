//! The vault over keychain files the tests make, in temporary directories, under made-up passwords and
//! with made-up values. The login keychain and the search list are not touched.

#![cfg(target_os = "macos")]

#[cfg(test)]
mod keeping;
#[cfg(test)]
mod signatures;
#[cfg(test)]
mod support;

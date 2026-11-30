//! The channels against stand-ins of their endpoints on this machine: what each one sends, how
//! each answer of the channel is reported, and that nothing an adapter returns or prints carries
//! its credentials.

#[cfg(test)]
mod support;

#[cfg(test)]
mod email;
#[cfg(test)]
mod secrets;
#[cfg(test)]
mod slack;
#[cfg(test)]
mod telegram;

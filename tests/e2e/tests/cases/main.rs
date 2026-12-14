//! The built `yw-server` and `yw` binaries run as separate processes: concurrent claims, the
//! guard's hooks, the checkouts of a project over several repositories, an integration's import
//! feeding the ready list, a message acknowledged by its recipient, a wide claim whose edits wait
//! for the acknowledgement of the area's holder, slots taken by racing members and handed to the
//! one waiting, a shell command refused while another member holds the slot it needs, a member
//! removed while they held a claim and a slot, a claim through review that an integration's
//! merge report completes, an overlap of two members' branches reported by an integration, a
//! feature claim that receives the area a debt claim hands over, the figures of a pilot that
//! members' machines reported, and a session waiting for its person woken by a message about the
//! item it works on, and the worktrees of a pool lent to one member's agents.

#[cfg(test)]
mod harness;

#[cfg(test)]
mod acks;
#[cfg(test)]
mod handover;
#[cfg(test)]
mod hooks;
#[cfg(test)]
mod item_answers;
#[cfg(test)]
mod people;
#[cfg(test)]
mod pilot;
#[cfg(test)]
mod push;
#[cfg(test)]
mod race;
#[cfg(test)]
mod radar;
#[cfg(test)]
mod ready;
#[cfg(test)]
mod repositories;
#[cfg(test)]
mod review;
#[cfg(test)]
mod similar_new;
#[cfg(test)]
mod slots;
#[cfg(test)]
mod wide;
#[cfg(test)]
mod worktrees;

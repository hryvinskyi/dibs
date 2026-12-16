//! A cipher for tests: it hides nothing, and opens exactly what the real one would.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::ports::{KeyId, SealError, SealedToken, TokenOwner, TokenSealer};
use crate::tracker_token::TrackerToken;

/// A sealer under the key whose id a test names. A token it sealed opens under the same key for
/// the same project and member, and for nobody else; what it keeps is the token written backwards,
/// so that no sealed token reads as the token itself.
#[derive(Debug)]
pub struct FakeSealer {
    key: KeyId,
    sealed: AtomicU64,
}

impl FakeSealer {
    /// A sealer under the key of this id.
    pub fn new(key: KeyId) -> Self {
        Self {
            key,
            sealed: AtomicU64::new(0),
        }
    }
}

/// What a token of `owner` starts with once sealed.
fn mark(owner: TokenOwner) -> Vec<u8> {
    format!("{}:{}:", owner.project, owner.member).into_bytes()
}

impl TokenSealer for FakeSealer {
    fn key(&self) -> KeyId {
        self.key
    }

    fn seal(&self, token: &TrackerToken, owner: TokenOwner) -> Result<SealedToken, SealError> {
        let drawn = self.sealed.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(SealedToken {
            key: self.key,
            nonce: [self.key.as_bytes().as_slice(), &drawn.to_be_bytes()].concat(),
            ciphertext: mark(owner)
                .into_iter()
                .chain(token.expose().bytes().rev())
                .collect(),
        })
    }

    fn open(&self, sealed: &SealedToken, owner: TokenOwner) -> Option<TrackerToken> {
        if sealed.key != self.key {
            return None;
        }
        let hidden = sealed.ciphertext.strip_prefix(mark(owner).as_slice())?;
        let token: Vec<u8> = hidden.iter().rev().copied().collect();
        TrackerToken::from_bytes(&token).ok()
    }
}

#[cfg(test)]
mod tests {
    use yw_domain::ids::{MemberId, ProjectId};

    use super::*;

    #[test]
    fn a_token_opens_only_under_the_key_and_for_the_owner_it_was_sealed_for() {
        let (key, other_key) = (KeyId::from_bytes([1; 8]), KeyId::from_bytes([2; 8]));
        let owner = TokenOwner {
            project: ProjectId(1),
            member: MemberId(2),
        };
        let sealed = FakeSealer::new(key)
            .seal(&TrackerToken::parse("alice-token").unwrap(), owner)
            .unwrap();
        let elsewhere = TokenOwner {
            project: ProjectId(3),
            ..owner
        };
        let someone_else = TokenOwner {
            member: MemberId(3),
            ..owner
        };
        for (key, owner, opens) in [
            (key, owner, true),
            (other_key, owner, false),
            (key, elsewhere, false),
            (key, someone_else, false),
        ] {
            let opened = FakeSealer::new(key).open(&sealed, owner);
            let token = opened.as_ref().map(TrackerToken::expose);
            assert_eq!(token, opens.then_some("alice-token"), "{key} {owner:?}");
        }
    }
}

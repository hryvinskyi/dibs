use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use yw_app::ports::{KeyId, SealedToken, TokenOwner, TokenSealer};
use yw_app::tracker_token::TrackerToken;
use yw_domain::ids::{MemberId, ProjectId};

use super::*;

const SECRET: &str = "ghp_madeUpToken0000000000000000000000007";

const ALICE: TokenOwner = TokenOwner {
    project: ProjectId(1),
    member: MemberId(11),
};

/// Nonces whose bytes are all one counter, which moves on every nonce drawn.
#[derive(Default)]
struct CountingNonces(AtomicU8);

impl NonceSource for CountingNonces {
    fn nonce(&self) -> Result<[u8; 24], CipherError> {
        Ok([self.0.fetch_add(1, Ordering::SeqCst); 24])
    }
}

fn sealer(key_byte: u8) -> XChaChaSealer {
    let key = TokenKey::from_bytes(&[key_byte; 32]).unwrap();
    XChaChaSealer::new(key, Arc::new(CountingNonces::default()))
}

fn token() -> TrackerToken {
    TrackerToken::parse(SECRET).unwrap()
}

#[test]
fn a_sealed_token_opens_for_its_owner_under_its_key() {
    let sealer = sealer(7);
    let sealed = sealer.seal(&token(), ALICE).unwrap();
    assert_eq!(sealed.key, sealer.key());
    assert!(
        !sealed
            .ciphertext
            .windows(8)
            .any(|window| SECRET.as_bytes().windows(8).any(|part| part == window)),
        "the ciphertext holds no part of the token"
    );
    let opened = sealer.open(&sealed, ALICE).unwrap();
    assert_eq!(opened.expose(), SECRET);
}

#[test]
fn a_sealed_token_opens_for_nobody_else_under_no_other_key_and_never_once_changed() {
    let sealer = sealer(7);
    let other_key = self::sealer(8);
    let sealed = sealer.seal(&token(), ALICE).unwrap();
    let tampered = {
        let mut ciphertext = sealed.ciphertext.clone();
        ciphertext[0] ^= 1;
        SealedToken {
            ciphertext,
            ..sealed.clone()
        }
    };
    let nonce_changed = {
        let mut nonce = sealed.nonce.clone();
        nonce[0] ^= 1;
        SealedToken {
            nonce,
            ..sealed.clone()
        }
    };
    let bob = TokenOwner {
        member: MemberId(12),
        ..ALICE
    };
    let other_project = TokenOwner {
        project: ProjectId(2),
        ..ALICE
    };
    let named_for_other_key = SealedToken {
        key: other_key.key(),
        ..sealed.clone()
    };
    let cases: [(&str, &XChaChaSealer, &SealedToken, TokenOwner); 6] = [
        (
            "a byte of the ciphertext changed",
            &sealer,
            &tampered,
            ALICE,
        ),
        (
            "a byte of the nonce changed",
            &sealer,
            &nonce_changed,
            ALICE,
        ),
        ("another member", &sealer, &sealed, bob),
        ("another project", &sealer, &sealed, other_project),
        ("the row names another key", &other_key, &sealed, ALICE),
        (
            "another key, the row naming it",
            &other_key,
            &named_for_other_key,
            ALICE,
        ),
    ];
    for (case, opener, sealed, owner) in cases {
        assert!(opener.open(sealed, owner).is_none(), "{case}");
    }
}

#[test]
fn every_seal_draws_a_nonce_of_its_own() {
    let sealer = sealer(7);
    let first = sealer.seal(&token(), ALICE).unwrap();
    let second = sealer.seal(&token(), ALICE).unwrap();
    assert_ne!(first.nonce, second.nonce);
    assert_ne!(first.ciphertext, second.ciphertext);
    assert_eq!(sealer.open(&second, ALICE).unwrap().expose(), SECRET);
}

#[test]
fn the_key_id_is_the_first_eight_bytes_of_the_keys_sha256() {
    let key = TokenKey::from_bytes(&[0; 32]).unwrap();
    assert_eq!(
        key.id(),
        KeyId::from_bytes([0x66, 0x68, 0x7a, 0xad, 0xf8, 0x62, 0xbd, 0x77])
    );
}

#[test]
fn a_key_is_exactly_thirty_two_bytes() {
    for length in [31, 33] {
        let refused = TokenKey::from_bytes(&vec![1; length]).err().unwrap();
        assert!(
            refused.to_string().contains("32 bytes"),
            "{length}: {refused}"
        );
    }
}

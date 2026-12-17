//! What is kept, replaced, refused and tidied.

use yw_secret::model::VaultFormatError;
use yw_secret::ports::{Vault, VaultError};
use yw_secret_macos::Tidied;

use crate::support::{Bench, SERVICE, document};

#[test]
fn there_is_no_vault_where_no_item_is() {
    let bench = Bench::new();

    for pointer in [None, Some("0123456789abcdef0123456789abcdef")] {
        bench.pointer.set(pointer);

        assert!(matches!(bench.vault().open(), Err(VaultError::Absent)));
        assert_eq!(
            bench.vault().tidy().unwrap(),
            Tidied {
                deleted: 0,
                left: 0
            }
        );
    }
}

#[test]
fn a_document_is_kept_for_the_next_start_and_takes_the_place_of_the_one_before() {
    let bench = Bench::new();

    bench.vault().replace(&document("first")).unwrap();
    let first = bench.pointer.get();
    assert_eq!(bench.vault().open().unwrap(), document("first"));

    bench.vault().replace(&document("second")).unwrap();

    assert_eq!(bench.vault().open().unwrap(), document("second"));
    assert_ne!(bench.pointer.get(), first);
    assert_eq!(bench.accounts(), [bench.pointer.get()]);
}

#[test]
fn a_vault_nothing_points_to_is_lost_and_stays_as_it_is() {
    let bench = Bench::new();
    bench.vault().replace(&document("first")).unwrap();
    let there = bench.accounts();

    // The system finds any item under an empty name.
    for pointer in [None, Some("0123456789abcdef0123456789abcdef"), Some("")] {
        bench.pointer.set(pointer);
        let vault = bench.vault();

        assert!(matches!(vault.open(), Err(VaultError::Lost)));
        assert!(matches!(
            vault.replace(&document("second")),
            Err(VaultError::Lost)
        ));
        assert!(matches!(vault.tidy(), Err(VaultError::Lost)));
        assert_eq!(bench.accounts(), there);
        assert_eq!(bench.pointer.get().as_deref(), pointer);
    }

    bench.pointer.set(there[0].as_deref());
    assert_eq!(bench.vault().open().unwrap(), document("first"));
}

#[test]
fn a_new_value_is_not_written_to_an_item_another_program_planted() {
    let bench = Bench::new();
    bench.vault().replace(&document("first")).unwrap();
    let name = bench.pointer.get().unwrap();
    bench.take_away(&name);
    bench.plant(SERVICE, &name, &document("planted").encode());
    assert_eq!(
        bench.vault().open().unwrap(),
        document("planted"),
        "any program may read this item, so its planter reads what is written to it"
    );

    bench.vault().replace(&document("second")).unwrap();

    assert_ne!(bench.pointer.get(), Some(name));
    assert_eq!(bench.accounts(), [bench.pointer.get()]);
    assert_eq!(bench.vault().open().unwrap(), document("second"));
}

#[test]
fn tidying_leaves_the_vault_alone_of_its_service() {
    let bench = Bench::new();
    bench.vault().replace(&document("first")).unwrap();
    let name = bench.pointer.get().unwrap();
    for leftover in ["", "leftover", &name.to_uppercase(), &name[1..]] {
        bench.plant(SERVICE, leftover, b"left");
    }
    bench.plant("another service", "leftover", b"not ours");

    assert_eq!(
        bench.vault().tidy().unwrap(),
        Tidied {
            deleted: 4,
            left: 0
        }
    );

    assert_eq!(bench.accounts(), [Some(name)]);
    assert_eq!(
        bench.accounts_of("another service"),
        [Some("leftover".to_owned())]
    );
    assert_eq!(bench.vault().open().unwrap(), document("first"));
}

#[test]
fn a_locked_keychain_says_so_and_nothing_changes() {
    let bench = Bench::new();
    bench.vault().replace(&document("first")).unwrap();
    bench.plant(SERVICE, "leftover", b"left");
    let there = bench.accounts();
    bench.lock();
    let vault = bench.vault();

    assert!(matches!(vault.open(), Err(VaultError::Locked)));
    assert!(matches!(
        vault.replace(&document("second")),
        Err(VaultError::Locked)
    ));
    assert!(matches!(vault.tidy(), Err(VaultError::Locked)));

    bench.unlock();
    assert_eq!(bench.accounts(), there);
    assert_eq!(vault.open().unwrap(), document("first"));
}

#[test]
fn an_item_that_is_no_document_is_not_replaced() {
    let bench = Bench::new();
    bench.plant(SERVICE, "planted", b"no document");
    bench.pointer.set(Some("planted"));
    let vault = bench.vault();

    assert!(matches!(
        vault.open(),
        Err(VaultError::Damaged(VaultFormatError::Damaged))
    ));
    assert!(matches!(
        vault.replace(&document("second")),
        Err(VaultError::Damaged(_))
    ));
    assert_eq!(bench.accounts(), [Some("planted".to_owned())]);
}

#[test]
fn the_vault_stays_when_the_pointer_cannot_be_moved() {
    let bench = Bench::new();
    bench.vault().replace(&document("first")).unwrap();
    let there = bench.accounts();
    bench.pointer.fail();

    let replaced = bench.vault().replace(&document("second"));

    assert!(matches!(replaced, Err(VaultError::Unavailable(_))));
    assert_eq!(bench.accounts(), there, "the new item is taken back");
    assert_eq!(bench.vault().open().unwrap(), document("first"));
}

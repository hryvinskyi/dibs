use super::*;
use crate::model::{JournalKey, OutputKey, VaultId};

fn document(id: u8) -> VaultDocument {
    VaultDocument::new(
        VaultId::from_bytes([id; 16]),
        JournalKey::from_bytes([2; 32]),
        OutputKey::from_bytes([3; 32]),
    )
}

#[test]
fn a_vault_answers_by_what_became_of_its_item() {
    let vault = FakeVault::default();
    assert!(matches!(vault.open(), Err(VaultError::Absent)));
    vault.replace(&document(1)).unwrap();
    assert_eq!(vault.open().unwrap(), document(1));

    vault.lose_pointer();
    assert!(matches!(vault.open(), Err(VaultError::Lost)));
    assert!(matches!(vault.replace(&document(2)), Err(VaultError::Lost)));
    vault.find_pointer();
    assert_eq!(
        vault.open().unwrap(),
        document(1),
        "nothing was written while it was lost"
    );

    vault.damage();
    assert!(matches!(vault.open(), Err(VaultError::Damaged(_))));
    vault.delete_item();
    assert!(matches!(vault.open(), Err(VaultError::Absent)));
}

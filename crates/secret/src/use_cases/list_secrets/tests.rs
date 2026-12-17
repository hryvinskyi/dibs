use crate::model::testing::secret;
use crate::model::*;
use crate::ports::VaultError;
use crate::use_cases::testing::*;
use crate::use_cases::*;

#[test]
fn the_names_are_listed_in_order_and_before_the_first_secret_there_are_none() {
    let names = |machine: Machine| {
        let host = machine.host(allowing(Scope::Once));
        ListSecrets::new(&host.deps).execute().unwrap()
    };
    assert_eq!(names(Machine::new()), [secret(UNUSED), secret(USED)]);
    assert_eq!(names(Machine::without_vault()), []);
}

/// To take a vault that does not open for an empty one would tell a person that everything is gone.
#[test]
fn a_vault_that_does_not_open_is_no_empty_one_to_any_reader() {
    let machine = Machine::new();
    let deps = machine.host(allowing(Scope::Once)).deps;
    machine.vault.lose_pointer();
    let item = ItemLabel::parse("widgets/7").unwrap();
    let readers = [
        ListSecrets::new(&deps).execute().err(),
        ListRules::new(&deps).execute().err(),
        ReadJournal::new(&deps).execute().err(),
        SummariseItem::new(&deps).execute(&item).err(),
    ];
    for (reader, error) in readers.into_iter().enumerate() {
        assert!(
            matches!(error, Some(SecretError::Vault(VaultError::Lost))),
            "reader {reader}: {error:?}"
        );
    }
}

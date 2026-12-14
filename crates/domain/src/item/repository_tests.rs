use super::*;

fn asked(
    reference: Option<&str>,
    by: Role,
    repo: Option<&str>,
) -> Result<ItemRepository, CreateRefused> {
    let settings = crate::testing::settings(
        r#"{"repos":[
            {"id":"api","remote":"https://github.com/acme/api.git"},
            {"id":"web","remote":"git@github.com:acme/web.git"}]}"#,
    );
    let reference = reference.map(|text| ExternalRef::parse(text).unwrap());
    decide_create_item(
        reference.as_ref(),
        by,
        &settings,
        &RefSchemeRegistry::standard(),
    )?
    .asked(repo.map(|name| RepoId::parse(name).unwrap()))
}

#[test]
fn the_repository_asked_for_is_the_items_own_unless_its_reference_names_another() {
    let api = || RepoId::parse("api").unwrap();
    let differs = || Err(CreateRefused::RepositoryDiffers { asked: api() });
    let cases = [
        // Nothing asked: the reference decides.
        (None, Role::Member, None, Ok(ItemRepository::Unnamed)),
        // A local item is placed in the repository asked for.
        (
            None,
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // So is an item whose reference names no repository.
        (
            Some("jira:ACME-12"),
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // A reference naming the repository asked for agrees with it.
        (
            Some("gh:acme/api#1"),
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // A reference naming another listed repository is refused.
        (Some("gh:acme/web#1"), Role::Member, Some("api"), differs()),
        // So is one naming a repository the project does not list.
        (
            Some("gh:acme/search#3"),
            Role::Importer,
            Some("api"),
            differs(),
        ),
    ];
    for (reference, by, repo, expected) in cases {
        assert_eq!(
            asked(reference, by, repo),
            expected,
            "{reference:?} {repo:?}"
        );
    }
}

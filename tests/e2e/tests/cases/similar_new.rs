//! A new item like an open one, through the built binaries: `yw new` creates nothing until its
//! person says how the new work relates to each similar open item, prints the command that says
//! it, and stores the answer as a link once given.

use std::time::{Duration, Instant};

use crate::harness::{Team, text};

const SETTINGS: &str = r#"
[[areas]]
name = "billing"
paths = ["src/billing/**"]
"#;

const REMOTE: &str = "git@example.com:acme/widgets.git";

#[test]
fn a_new_item_like_an_open_one_is_created_once_its_person_answers_how_they_relate() {
    let team = Team::start(SETTINGS);
    let work = team.checkout("work", None, REMOTE);
    let (alice, bob) = (&team.alice, &team.bob);
    let (code, first) = alice.json(&work, &["new", "Refund rounding loses half-cents"]);
    assert_eq!(code, Some(0), "{first}");
    let first = first["item"]["id"].as_u64().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, found) = bob.json(&work, &["search", "refund rounding"]);
        if found["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == first))
        {
            break;
        }
        assert!(Instant::now() < deadline, "never indexed: {found}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let title = "Refund rounding of half-cents";

    let asked = bob.run(&work, &["new", title]);

    assert_eq!(asked.status.code(), Some(1));
    let printed = format!("{}{}", text(&asked.stdout), text(&asked.stderr));
    assert!(
        printed.contains("Refund rounding loses half-cents"),
        "{printed}"
    );
    assert!(
        printed.contains(&format!("yw new '{title}' --differs {first}")),
        "{printed}"
    );

    let first_text = first.to_string();
    let (code, created) = bob.json(&work, &["new", title, "--differs", &first_text]);

    assert_eq!(code, Some(0), "{created}");
    assert_eq!(created["outcome"], "created");
    let new = created["item"]["id"].as_u64().unwrap().to_string();
    let (_, shown) = bob.json(&work, &["item", &new]);
    assert_eq!(shown["context"]["links"][0]["to"], first, "{shown}");
    assert_eq!(shown["context"]["links"][0]["kind"], "differs");
}

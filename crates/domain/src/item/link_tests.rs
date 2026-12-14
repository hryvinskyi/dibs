use super::*;

#[test]
fn an_answer_to_a_similar_item_is_one_of_five_and_each_names_the_link_it_stores() {
    let cases = [
        ("same", SimilarAnswer::Same, None),
        (
            "follow_up",
            SimilarAnswer::FollowUp,
            Some(LinkKind::FollowUp),
        ),
        ("sibling", SimilarAnswer::Sibling, Some(LinkKind::Sibling)),
        ("twin", SimilarAnswer::Twin, Some(LinkKind::Twin)),
        ("differs", SimilarAnswer::Differs, Some(LinkKind::Differs)),
    ];
    for (name, answer, link) in cases {
        assert_eq!(SimilarAnswer::parse(name), Ok(answer), "{name}");
        assert_eq!(answer.as_str(), name);
        assert_eq!(answer.link(), link, "{name}");
    }
    for refused in ["found_at", "duplicate"] {
        assert_eq!(
            SimilarAnswer::parse(refused),
            Err(ItemError::SimilarAnswer),
            "{refused}"
        );
    }
}

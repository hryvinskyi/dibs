use serde_json::json;

use super::{TrackerInput, TrackerRequest, TrackerTokenInput, TrackerTokenRequest};

fn request(value: serde_json::Value) -> Result<TrackerTokenRequest, String> {
    serde_json::from_value::<TrackerTokenInput>(value)
        .map_err(|error| error.to_string())?
        .request()
        .map_err(|failure| failure.message)
}

#[test]
fn a_token_is_read_or_cleared_and_never_given() {
    assert_eq!(
        request(json!({"action": "status"})),
        Ok(TrackerTokenRequest::Status)
    );
    assert_eq!(
        request(json!({"action": " clear "})),
        Ok(TrackerTokenRequest::Clear)
    );
    let set = request(json!({"action": "set"})).unwrap_err();
    assert!(set.contains("yw tracker token set"), "{set}");
    assert!(
        request(json!({"action": "status", "token": "ghp_SwMFLZDefrESQedUStPKRCsTyQwbDwkNhFdn"}))
            .is_err(),
        "no field carries a token"
    );
}

fn writes(value: serde_json::Value) -> Result<TrackerRequest, String> {
    serde_json::from_value::<TrackerInput>(value)
        .map_err(|error| error.to_string())?
        .request()
        .map_err(|failure| failure.message)
}

#[test]
fn the_writes_are_shown_without_an_id_and_one_is_retried_or_cancelled_only_by_its_id() {
    assert_eq!(
        writes(json!({"action": "status"})),
        Ok(TrackerRequest::Status)
    );
    assert_eq!(
        writes(json!({"action": "retry", "id": 7})),
        Ok(TrackerRequest::Retry(7))
    );
    assert_eq!(
        writes(json!({"action": "cancel", "id": 7})),
        Ok(TrackerRequest::Cancel(7))
    );
    let unnamed = writes(json!({"action": "retry"})).unwrap_err();
    assert!(unnamed.contains("`id`"), "{unnamed}");
    let unknown = writes(json!({"action": "close", "id": 7})).unwrap_err();
    assert!(unknown.contains("status, retry or cancel"), "{unknown}");
}

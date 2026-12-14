use serde_json::json;

use super::{TrackerTokenInput, TrackerTokenRequest};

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

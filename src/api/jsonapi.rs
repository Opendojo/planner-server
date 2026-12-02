//! JSON:API error-object helpers for API error responses (G4).

use serde_json::Value;

/// Build a JSON:API error response body for a failed request.
///
/// The body uses the JSON:API error object shape: a top-level `errors` array
/// whose first entry carries the machine-readable `type` URI, a human `title`,
/// the `status` code and a safe `detail` message.
pub fn error_body(status: u16, type_name: &str, title: &str, detail: &str) -> Value {
    serde_json::json!({
        "errors": [{
            "status": status,
            "title": title,
            "detail": detail,
            "type": format!("https://planner.example/errors/{type_name}"),
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_wraps_the_error_object() {
        let body = error_body(
            401,
            "unauthorized",
            "Unauthorized",
            "Missing or invalid Bearer key",
        );
        let errors = body["errors"].as_array().expect("errors array");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["status"], 401);
        assert_eq!(errors[0]["title"], "Unauthorized");
        assert_eq!(errors[0]["detail"], "Missing or invalid Bearer key");
        assert!(
            errors[0]["type"]
                .as_str()
                .expect("type uri")
                .starts_with("https://")
        );
    }
}

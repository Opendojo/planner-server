//! JSON:API error-object helpers for API error responses (G4).

use serde_json::Value;

use crate::domain::Task;
use crate::domain::time::to_rfc3339_z;
use crate::store::backend::TaskPage;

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

/// The task resource object — the bare JSON:API resource member for a single
/// task: `{ "type": …, "id": …, "attributes": … }`.
///
/// Single-task responses wrap it in the top-level `data` member via
/// [`resource_envelope`]; collections place bare objects directly in the
/// `data` array via [`task_collection`].
pub fn task_resource(task: &Task) -> Value {
    serde_json::json!({
        "type": "tasks",
        "id": task.id.as_uuid().to_string(),
        "attributes": {
            "title": task.title,
            "description": task.description,
            "assignee": task.assignee,
            "status": task.status.as_token(),
            "substate": task.substate.as_token(),
            "reason": task.reason,
            "priority": task.priority,
            "due": task.due.map(|due| to_rfc3339_z(due.0)),
            "estimated_duration": task.estimated_duration,
            "created_at": to_rfc3339_z(task.created_at.0),
            "updated_at": to_rfc3339_z(task.updated_at.0),
            "completed_at": task.completed_at.map(|c| to_rfc3339_z(c.0)),
        },
    })
}

/// The JSON:API response envelope for a single task:
/// `{ "data": <resource> }` around the [`task_resource`] object.
pub fn resource_envelope(task: &Task) -> Value {
    serde_json::json!({
        "data": task_resource(task),
    })
}

/// The task collection envelope: `{ "data": [ … ], "meta": { … } }` with the
/// JSON:API `page[number]` / `page[size]` pagination metadata.
pub fn task_collection(task_page: &TaskPage, page: u32, page_size: u32) -> Value {
    serde_json::json!({
        "data": task_page
            .items
            .iter()
            .map(task_resource)
            .collect::<Vec<Value>>(),
        "meta": {
            "total": task_page.total,
            "page": page,
            "page_size": page_size,
        },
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

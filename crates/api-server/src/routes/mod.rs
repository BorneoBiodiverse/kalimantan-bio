//! Route handlers for the unified Axum API server.
//!
//! Each handler composes the public `pub fn` interface of a module crate.

use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

pub mod comparison;
pub mod knowledge;
pub mod relationship;
pub mod revision;
pub mod search;
pub mod taxonomy;

/// Build a structured JSON error body (`status`, `code`, `message`).
pub(crate) fn error(
    status: StatusCode,
    code: &str,
    message: impl Into<String>,
) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({
            "status": "error",
            "code": code,
            "message": message.into(),
        })),
    )
}

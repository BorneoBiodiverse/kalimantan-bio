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

/// Shared constructors for route unit tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use kalimantanbio_shared::core::Species;
    use species_relationships::types::{InteractionAssertion, InteractionType};

    use crate::store::{MemoryStore, Store};
    use crate::AppState;

    /// Owner key used by route tests that exercise moderation.
    pub(crate) const OWNER_KEY: &str = "test-owner-key";

    /// Five species from the shared fixture (ids 1–5).
    pub(crate) fn fixture_species() -> Vec<Species> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../shared/fixtures/species.json"
        );
        let raw = std::fs::read_to_string(path).expect("fixture must exist");
        serde_json::from_str(&raw).expect("fixture must parse")
    }

    /// Species-only state with an empty in-memory store.
    pub(crate) fn test_state(species: Result<Vec<Species>, String>) -> AppState {
        AppState {
            species: Arc::new(species),
            store: Arc::new(Store::memory()),
            owner_key: Some(OWNER_KEY.to_string()),
        }
    }

    /// State with seeded vocabulary and assertions for interaction tests.
    pub(crate) fn seeded_state(
        species: Vec<Species>,
        types: Vec<InteractionType>,
        assertions: Vec<InteractionAssertion>,
        owner_key: Option<String>,
    ) -> AppState {
        AppState {
            species: Arc::new(Ok(species)),
            store: Arc::new(Store::Memory(MemoryStore::seeded(types, assertions))),
            owner_key,
        }
    }
}

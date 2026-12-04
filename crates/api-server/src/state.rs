// Shared application state for the unified API server.

use std::sync::Arc;

use kalimantanbio_shared::core::{Observation, Species};
use taxonomy::types::SynonymRecord;

#[derive(Clone)]
/// Shared application state used by API route handlers.
pub struct AppState {
    pub(crate) species: Arc<Result<Vec<Species>, String>>,
    pub(crate) observations: Arc<Result<Vec<Observation>, String>>,
    pub(crate) synonyms: Arc<Vec<SynonymRecord>>,
}

impl AppState {
    pub(crate) fn unavailable(reason: impl Into<String>) -> Self {
        let msg = reason.into();
        Self {
            species: Arc::new(Err(msg.clone())),
            observations: Arc::new(Err(msg)),
            synonyms: Arc::new(taxonomy::dummy_synonym_records()),
        }
    }
}

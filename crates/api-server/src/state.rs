// Shared application state for the unified API server.

use std::sync::Arc;
use kalimantanbio_shared::core::Species;

#[derive(Clone)]
/// Shared application state used by API route handlers.
pub struct AppState {
    pub(crate) species: Arc<Result<Vec<Species>, String>>,
}

impl AppState {
    pub(crate) fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            species: Arc::new(Err(reason.into())),
        }
    }
}
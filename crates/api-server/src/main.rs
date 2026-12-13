//! Unified Axum API server.
//!
//! Exposes the planned routes of all five modules (MASTERPLAN A8.2). Route
//! handlers compose the module `pub fn` interfaces at the application layer.
//! No module crate depends on another module crate.
//!
//! > **Status: partial implementation.** Module 2 (relationships plus the
//! > public revision queue) and Module 4 are implemented; the remaining
//! > handlers are `todo!()` stubs.

#![warn(missing_docs)]

mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::http::{HeaderValue, Method};
use axum::Router;
use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::db::{create_pool, fetch_all_species};
use serde::{Deserialize, Serialize};
use species_relationships::types::RelationshipRevision;
use tower_http::cors::CorsLayer;

/// Append-only revision store, persisted to the revisions log.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RevisionStore {
    /// Next monotonic revision id.
    pub next_id: u64,
    /// All revisions, oldest first.
    pub revisions: Vec<RelationshipRevision>,
}

/// Shared API state: the species snapshot used by route handlers.
///
/// `Err(reason)` means the data source is unavailable; handlers answer
/// `503 service_unavailable` with the reason logged (planning Modul 2 §8).
#[derive(Clone)]
pub struct AppState {
    /// Snapshot; swapped atomically by approval. The inner `Arc` lets readers
    /// clone cheaply instead of copying the Vec.
    #[allow(clippy::type_complexity)]
    pub species: Arc<tokio::sync::RwLock<Arc<Result<Vec<Species>, String>>>>,
    /// In-memory mirror of the revisions log.
    pub revisions: Arc<tokio::sync::RwLock<RevisionStore>>,
    /// Owner key from `OWNER_API_KEY`; `None` → owner routes answer 503.
    pub owner_key: Option<String>,
}

/// Current Unix time in seconds (0 before the epoch — dev only).
pub(crate) fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Path of the revisions log (`REVISIONS_LOG`, cwd-relative default).
fn revisions_log_path() -> String {
    std::env::var("REVISIONS_LOG").unwrap_or_else(|_| "relationship_revisions.json".to_string())
}

/// Read the revisions log; a missing file yields an empty store.
fn load_revisions() -> Result<RevisionStore, String> {
    let path = revisions_log_path();
    match std::fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map_err(|e| format!("revisions log unreadable ({path}): {e}")),
        Err(_) if !std::path::Path::new(&path).exists() => Ok(RevisionStore::default()),
        Err(e) => Err(format!("revisions log unreadable ({path}): {e}")),
    }
}

/// Atomically persist the store: write a temp file, then rename.
pub(crate) fn persist_revisions(store: &RevisionStore) -> Result<(), String> {
    let path = revisions_log_path();
    let tmp = format!("{path}.tmp");
    let raw = serde_json::to_string_pretty(store)
        .map_err(|e| format!("cannot serialize revisions: {e}"))?;
    std::fs::write(&tmp, raw).map_err(|e| format!("cannot write {tmp}: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("cannot rename {tmp} to {path}: {e}"))
}

/// Load the species snapshot for the API.
///
/// Reads `DATABASE_URL` first (production source through the shared
/// `create_pool` / `fetch_all_species` adapter); otherwise falls back to the
/// shared fixture file (`SPECIES_FIXTURE`, default
/// `crates/shared/fixtures/species.json`). Approved revisions from the
/// `REVISIONS_LOG` file are folded over the base snapshot.
///
/// # Returns
///
/// `Ok(snapshot)` or `Err(reason)` describing why the source is unavailable.
async fn load_species(revisions: &[RelationshipRevision]) -> Result<Vec<Species>, String> {
    // ponytail: no timeout/retry config yet; also `create_pool` /
    // `fetch_all_species` in shared are still `todo!()` — the DATABASE_URL
    // path panics until shared lands the db fns. Fixture path (no env var)
    // is the working default. Upgrade: pool options + deployment config crate.
    let base = if let Ok(url) = std::env::var("DATABASE_URL") {
        let pool = create_pool(&url)
            .await
            .map_err(|e| format!("database unreachable: {e}"))?;
        fetch_all_species(&pool)
            .await
            .map_err(|e| format!("species query failed: {e}"))?
    } else {
        // ponytail: fixture path is relative to the repo root when
        // SPECIES_FIXTURE is unset; override the env var from other cwds.
        let path = std::env::var("SPECIES_FIXTURE")
            .unwrap_or_else(|_| "crates/shared/fixtures/species.json".to_string());
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("fixture unreadable ({path}): {e}"))?;
        serde_json::from_str(&raw).map_err(|e| format!("fixture invalid ({path}): {e}"))?
    };

    // Community corrections are re-applied on every startup so the in-memory
    // snapshot matches the approved history loaded once by main().
    Ok(species_relationships::apply_approved_revisions(
        &base, revisions,
    ))
}

/// Build the CORS layer allowed for the Django client origin.
///
/// The origin comes from `CORS_ORIGIN` and defaults to
/// `http://localhost:8000` (planning Modul 2 §8, MASTERPLAN §9). An
/// unparsable value falls back to permissive CORS.
fn build_cors() -> CorsLayer {
    let origin = std::env::var("CORS_ORIGIN").unwrap_or_else(|_| "http://localhost:8000".into());
    match origin.parse::<HeaderValue>() {
        Ok(value) => CorsLayer::new()
            .allow_origin(value)
            .allow_methods([Method::GET, Method::POST]),
        Err(_) => CorsLayer::permissive(),
    }
}

/// Build the unified application router with all module routes.
///
/// # Arguments
///
/// * `state` - Shared [`AppState`] holding the species snapshot.
///
/// # Returns
///
/// The composed [`Router`] for the whole API.
///
/// # Example
///
/// ```rust,ignore
/// let state = AppState {
///     species: Arc::new(tokio::sync::RwLock::new(Arc::new(Ok(species)))),
///     revisions: Arc::new(tokio::sync::RwLock::new(RevisionStore::default())),
///     owner_key: None,
/// };
/// let app = build_router(state);
/// ```
pub fn build_router(state: AppState) -> Router {
    Router::new()
        // Module 1 — Intelligent Species Search
        .route(
            "/api/v1/search",
            axum::routing::get(routes::search::search_species),
        )
        .route(
            "/api/v1/search/recommendations",
            axum::routing::get(routes::search::recommend_queries),
        )
        .route(
            "/api/v1/search/parse",
            axum::routing::get(routes::search::parse_search_query),
        )
        // Module 2 — Species Relationship Explorer
        .route(
            // axum 0.7 memakai sintaks `:param`, bukan `{param}` (axum 0.8)
            "/api/v1/species/:id/relationships",
            axum::routing::get(routes::relationship::get_relationships),
        )
        // Module 2 — relationship revisions (public + owner)
        .route(
            "/api/v1/species/:id/relationships/revisions",
            axum::routing::post(routes::revision::submit_revision)
                .get(routes::revision::list_species_revisions),
        )
        .route(
            "/api/v1/revisions",
            axum::routing::get(routes::revision::list_revisions),
        )
        .route(
            "/api/v1/revisions/:id/approve",
            axum::routing::post(routes::revision::approve_revision),
        )
        .route(
            "/api/v1/revisions/:id/reject",
            axum::routing::post(routes::revision::reject_revision),
        )
        // Module 3 — Taxonomy & Classification Explorer
        .route(
            "/api/v1/taxonomy/tree",
            axum::routing::get(routes::taxonomy::get_tree),
        )
        .route(
            "/api/v1/taxonomy/explore",
            axum::routing::get(routes::taxonomy::get_explore),
        )
        .route(
            "/api/v1/taxonomy/diversity",
            axum::routing::get(routes::taxonomy::get_diversity),
        )
        .route(
            "/api/v1/taxonomy/gaps",
            axum::routing::get(routes::taxonomy::get_gaps),
        )
        .route(
            "/api/v1/taxonomy/endemic",
            axum::routing::get(routes::taxonomy::get_endemic),
        )
        .route(
            "/api/v1/taxonomy/distribution",
            axum::routing::get(routes::taxonomy::get_distribution),
        )
        .route(
            "/api/v1/taxonomy/synonyms",
            axum::routing::get(routes::taxonomy::get_synonyms),
        )
        // Module 4 — Comparative Species Explorer
        .route(
            "/api/v1/compare",
            axum::routing::post(routes::comparison::compare_species),
        )
        // Module 5 — Biodiversity Knowledge & Citation Explorer
        .route(
            "/api/v1/publications",
            axum::routing::get(routes::knowledge::get_publications),
        )
        .route(
            "/api/v1/citations",
            axum::routing::get(routes::knowledge::export_citations),
        )
        .layer(build_cors())
        .with_state(state)
}

/// Application entry point.
#[tokio::main]
pub async fn main() {
    let store = load_revisions().unwrap_or_else(|reason| {
        eprintln!("[api-server] refusing to start: {reason}");
        std::process::exit(1);
    });
    let species = load_species(&store.revisions).await;
    match &species {
        Ok(records) => {
            println!("species snapshot loaded: {} records", records.len());
        }
        Err(reason) => {
            eprintln!("[api-server] data source unavailable: {reason}");
            eprintln!(
                "[api-server] relationship requests will answer 503 until the source recovers"
            );
        }
    }
    let owner_key = std::env::var("OWNER_API_KEY")
        .ok()
        .filter(|key| !key.is_empty());
    let state = AppState {
        species: Arc::new(tokio::sync::RwLock::new(Arc::new(species))),
        revisions: Arc::new(tokio::sync::RwLock::new(store)),
        owner_key,
    };

    let app = build_router(state);
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind address");

    println!("Axum API server listening on {addr}");

    axum::serve(listener, app).await.expect("server error");
}

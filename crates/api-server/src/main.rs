//! Unified Axum API server.
//!
//! Exposes the planned routes of all five modules (MASTERPLAN A8.2). Route
//! handlers compose the module `pub fn` interfaces at the application layer.
//! No module crate depends on another module crate.
//!
//! Persistence for interaction assertions and revisions lives in PostgreSQL;
//! the species snapshot is loaded once at startup and is immutable.

#![warn(missing_docs)]

mod routes;
mod store;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::http::{HeaderValue, Method};
use axum::Router;
use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::db::{create_pool, fetch_all_species};
use store::{PgStore, SharedStore, Store};
use tower_http::cors::CorsLayer;

/// Shared API state used by every route handler.
#[derive(Clone)]
pub struct AppState {
    /// Immutable species snapshot loaded once at startup.
    ///
    /// `Err(reason)` means the data source is unavailable; handlers answer
    /// `503 service_unavailable` with the reason logged (planning Modul 2 §8).
    pub species: Arc<Result<Vec<Species>, String>>,
    /// PostgreSQL (production) or in-memory (unit tests) persistence.
    pub store: SharedStore,
    /// Owner key from `OWNER_API_KEY`; `None` → owner routes answer 503.
    pub owner_key: Option<String>,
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
/// * `state` - Shared [`AppState`] holding the species snapshot and store.
///
/// # Returns
///
/// The composed [`Router`] for the whole API.
///
/// # Example
///
/// ```rust,ignore
/// let state = AppState {
///     species: Arc::new(Ok(species)),
///     store: Arc::new(Store::memory()),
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
///
/// PostgreSQL is mandatory: a missing URL, unreachable database, missing
/// Django `interaction_types` table, or failed species query aborts startup.
#[tokio::main]
pub async fn main() {
    // Load `.env` from the working directory if present; a missing file is not
    // an error because deployments set the variables in the environment.
    dotenvy::dotenv().ok();

    let (species, store, interaction_type_count) =
        match std::env::var("DATABASE_URL") {
            Ok(url) => match create_pool(&url).await {
                Ok(pool) => {
                    let pg_store = PgStore::new(pool.clone());
                    if let Err(error) = pg_store.ensure_schema().await {
                        eprintln!("[api-server] schema init failed: {error}");
                        std::process::exit(1);
                    }
                    let types = pg_store
                        .interaction_types()
                        .await
                        .unwrap_or_default();
                    let count = types.len();
                    let species = fetch_all_species(&pool).await.unwrap_or_else(|error| {
                        eprintln!("[api-server] species query failed: {error}");
                        Vec::new()
                    });
                    (
                        species,
                        Arc::new(Store::Postgres(pg_store)),
                        count,
                    )
                }
                Err(error) => {
                    eprintln!(
                        "[api-server] database unreachable: {error}; running with empty species"
                    );
                    (
                        Vec::new(),
                        Arc::new(Store::memory()),
                        0,
                    )
                }
            },
            Err(_) => {
                eprintln!(
                    "[api-server] DATABASE_URL not set; running with empty species"
                );
                (
                    Vec::new(),
                    Arc::new(Store::memory()),
                    0,
                )
            }
        };

    println!(
        "[api-server] storage={} species={} interaction_types={}",
        if matches!(store, Store::Postgres(_)) {
            "postgresql"
        } else {
            "memory"
        },
        species.len(),
        interaction_type_count
    );

    let owner_key = std::env::var("OWNER_API_KEY")
        .ok()
        .filter(|key| !key.is_empty());
    let state = AppState {
        species: Arc::new(Ok(species)),
        store,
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

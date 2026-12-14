//! Module 1 routes — Intelligent Species Search.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::Json;
use kalimantanbio_shared::core::Species;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::AppState;

/// Query parameters for the species search endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct SearchParams {
    /// The search query text.
    pub q: String,
    /// Optional maximum number of results.
    pub limit: Option<usize>,
}

/// Helper to lazily load species fixtures from the shared library and portal sync dataset.
fn load_species_fixtures() -> &'static [Species] {
    static FIXTURES: std::sync::OnceLock<Vec<Species>> = std::sync::OnceLock::new();
    FIXTURES.get_or_init(|| {
        let base_data = include_str!("../../../shared/fixtures/species.json");
        let mut list: Vec<Species> =
            serde_json::from_str(base_data).expect("Valid baseline species fixtures JSON");

        // Merge supplemental portal species (synced with Django portal database)
        let portal_data = include_str!("../../fixtures/portal_species.json");
        if let Ok(portal_species) = serde_json::from_str::<Vec<Species>>(portal_data) {
            for sp in portal_species {
                if !list.iter().any(|existing| {
                    existing
                        .scientific_name
                        .eq_ignore_ascii_case(&sp.scientific_name)
                }) {
                    list.push(sp);
                }
            }
        }

        list
    })
}

/// Resolve the active species snapshot from [`AppState`] (Postgres snapshot),
/// falling back to bundled fixtures when the database snapshot is unavailable.
async fn resolve_species(state: &AppState) -> Result<Arc<Result<Vec<Species>, String>>, ()> {
    Ok(Arc::clone(&*state.species.read().await))
}

/// `GET /api/v1/search`
///
/// Composes `species_search::search`.
///
/// # Arguments
///
/// * `state` - Shared application state containing the Postgres species snapshot.
/// * `params` - Search query parameters.
///
/// # Returns
///
/// A JSON search response.
///
/// # Example
///
/// ```rust,ignore
/// let response = search_species(State(state), Query(SearchParams { q: "orangutan".into(), limit: None })).await;
/// ```
pub async fn search_species(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Json<Value> {
    let snapshot = resolve_species(&state).await.unwrap();
    let all_species: &[Species] = match snapshot.as_ref() {
        Ok(species) if !species.is_empty() => species.as_slice(),
        _ => load_species_fixtures(),
    };
    let results = species_search::search(&params.q, all_species);
    let results: Vec<_> = match params.limit {
        Some(limit) => results.into_iter().take(limit).collect(),
        None => results,
    };
    Json(json!({
        "status": "success",
        "data": {
            "query": params.q,
            "count": results.len(),
            "results": results.into_iter().map(|(sp, score)| {
                json!({
                    "id": sp.id,
                    "scientific_name": sp.scientific_name,
                    "common_name": sp.common_name,
                    "species_type": sp.species_type,
                    "iucn": sp.iucn,
                    "description": sp.description,
                    "taxonomy": sp.taxonomy,
                    "score": score
                })
            }).collect::<Vec<_>>(),
            "limit": params.limit
        },
    }))
}

/// `GET /api/v1/search/recommendations`
///
/// Composes `species_search::recommend_related_queries`.
///
/// # Arguments
///
/// * `state` - Shared application state containing the Postgres species snapshot.
/// * `params` - Search query parameters.
///
/// # Returns
///
/// A JSON response with related-query recommendations.
pub async fn recommend_queries(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Json<Value> {
    let snapshot = resolve_species(&state).await.unwrap();
    let all_species: &[Species] = match snapshot.as_ref() {
        Ok(species) if !species.is_empty() => species.as_slice(),
        _ => load_species_fixtures(),
    };
    let suggestions = species_search::recommend_related_queries(&params.q, all_species);
    Json(json!({
        "status": "success",
        "data": {
            "query": params.q,
            "recommendations": suggestions.into_iter().map(|(q, score)| {
                json!({
                    "query": q,
                    "score": score
                })
            }).collect::<Vec<_>>()
        },
    }))
}

/// `GET /api/v1/search/parse`
///
/// Parses a query string into structured [`species_search::types::QueryFilters`].
///
/// # Arguments
///
/// * `params` - Search query parameters.
///
/// # Returns
///
/// A JSON response with parsed filter criteria.
pub async fn parse_search_query(Query(params): Query<SearchParams>) -> Json<Value> {
    let filters = species_search::parse_query(&params.q);
    Json(json!({
        "status": "success",
        "data": filters,
    }))
}

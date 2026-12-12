//! Module 1 routes — Intelligent Species Search.
//!
//! Handlers read the PostgreSQL-backed species snapshot from [`AppState`]
//! instead of embedded JSON files.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::error;
use crate::AppState;

/// Query parameters for the species search endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct SearchParams {
    /// The search query text.
    pub q: String,
    /// Optional maximum number of results.
    pub limit: Option<usize>,
}

/// `GET /api/v1/search`
///
/// Composes `species_search::search` over the database snapshot stored in
/// [`AppState`].
///
/// # Arguments
///
/// * `state` - Shared application state containing the PostgreSQL species snapshot.
/// * `params` - Search query parameters (`q` and optional `limit`).
///
/// # Returns
///
/// `200` with matching species ordered by relevance score, or `503 data_unavailable`
/// when the database snapshot could not be loaded.
///
/// # Example
///
/// ```rust,ignore
/// let response = search_species(State(state), Query(SearchParams { q: "orangutan".into(), limit: None })).await;
/// ```
pub async fn search_species(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let snapshot = Arc::clone(&*state.species.read().await);
    let all_species = snapshot.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;

    let results = species_search::search(&params.q, all_species);
    let results: Vec<_> = match params.limit {
        Some(limit) => results.into_iter().take(limit).collect(),
        None => results,
    };

    Ok(Json(json!({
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
    })))
}

/// `GET /api/v1/search/recommendations`
///
/// Composes `species_search::recommend_related_queries` over the database
/// snapshot stored in [`AppState`].
///
/// # Arguments
///
/// * `state` - Shared application state containing the PostgreSQL species snapshot.
/// * `params` - Search query parameters.
///
/// # Returns
///
/// `200` with related-query recommendations, or `503 data_unavailable` when the
/// database snapshot could not be loaded.
///
/// # Example
///
/// ```rust,ignore
/// let response = recommend_queries(State(state), Query(SearchParams { q: "orangutan".into(), limit: None })).await;
/// ```
pub async fn recommend_queries(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let snapshot = Arc::clone(&*state.species.read().await);
    let all_species = snapshot.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;

    let suggestions = species_search::recommend_related_queries(&params.q, all_species);
    Ok(Json(json!({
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
    })))
}

/// `GET /api/v1/search/parse`
///
/// Parses a query string into structured [`species_search::QueryFilters`].
///
/// # Arguments
///
/// * `params` - Search query parameters.
///
/// # Returns
///
/// A JSON response with parsed filter criteria.
///
/// # Example
///
/// ```rust,ignore
/// let response = parse_search_query(Query(SearchParams { q: "mamalia kritis".into(), limit: None })).await;
/// ```
pub async fn parse_search_query(Query(params): Query<SearchParams>) -> Json<Value> {
    let filters = species_search::parse_query(&params.q);
    Json(json!({
        "status": "success",
        "data": filters,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use kalimantanbio_shared::core::{Species, Taxonomy};
    use serde_json::Value;
    use tower::ServiceExt;

    use crate::{build_router, AppState, RevisionStore};

    fn sample_species() -> Vec<Species> {
        vec![Species {
            id: 1,
            scientific_name: "Pongo pygmaeus".to_string(),
            common_name: "Orangutan Kalimantan".to_string(),
            description: "Great ape endemic to Borneo, critically endangered.".to_string(),
            species_type: "Endemic".to_string(),
            iucn: "CR".to_string(),
            cites: "Appendix I".to_string(),
            p106: "Dilindungi".to_string(),
            is_verified: true,
            image_url: None,
            taxonomy: Taxonomy {
                kingdom: "Animalia".to_string(),
                kingdom_id: 1,
                phylum_division: "Chordata".to_string(),
                phylum_division_id: 2,
                class: "Mammalia".to_string(),
                class_id: 3,
                order: "Primates".to_string(),
                order_id: 4,
                family: "Hominidae".to_string(),
                family_id: 5,
                genus: "Pongo".to_string(),
                genus_id: 6,
            },
            habitats: Default::default(),
            characteristics: Default::default(),
            observation_count: 2,
            recorded_individuals_total: 7,
            latest_observation_year: Some(2025),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }]
    }

    fn state_with(species: Result<Vec<Species>, String>) -> AppState {
        AppState {
            species: Arc::new(tokio::sync::RwLock::new(Arc::new(species))),
            revisions: Arc::new(tokio::sync::RwLock::new(RevisionStore::default())),
            owner_key: None,
        }
    }

    async fn get_json(state: AppState, uri: &str) -> (StatusCode, Value) {
        let app = build_router(state);
        let response = app
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    #[tokio::test]
    async fn search_route_returns_matches_from_app_state() {
        let (status, body) = get_json(state_with(Ok(sample_species())), "/api/v1/search?q=orangutan").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "success");
        assert_eq!(body["data"]["count"], 1);
        assert_eq!(
            body["data"]["results"][0]["scientific_name"],
            "Pongo pygmaeus"
        );
    }

    #[tokio::test]
    async fn recommendations_route_returns_suggestions() {
        let (status, body) = get_json(
            state_with(Ok(sample_species())),
            "/api/v1/search/recommendations?q=orangutan",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "success");
        assert!(!body["data"]["recommendations"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn parse_route_serializes_canonical_enum_values() {
        let (status, body) = get_json(
            state_with(Ok(sample_species())),
            "/api/v1/search/parse?q=mamalia%20kritis%20tidak%20dilindungi",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["class"], "Mammalia");
        assert_eq!(body["data"]["iucn"], "CR");
        assert_eq!(body["data"]["p106"], "Tidak Dilindungi");
    }

    #[tokio::test]
    async fn search_route_returns_503_when_db_unavailable() {
        let (status, body) = get_json(
            state_with(Err("DATABASE_URL is not set".to_string())),
            "/api/v1/search?q=orangutan",
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "data_unavailable");
    }
}

//! Module 2 routes — Species Relationship Explorer.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use species_relationships::interaction::{build_interaction_graph, InteractionQuery};
use species_relationships::types::{
    InteractionConfidence, InteractionSnapshot, RelationshipMode, SimilarityBasis,
};
use species_relationships::{
    explore_relationships, ExplorerError, RelationshipQuery, ScoreWeights,
};

use super::error;
use crate::store::StoreError;
use crate::AppState;

/// Query parameters for the relationships endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct RelationshipParams {
    /// `taxonomic` (default) or `interaction`.
    pub mode: Option<String>,
    /// Taxonomic only: minimum similarity score (`0.0`–`1.0`, default `0.0`).
    pub min_score: Option<f64>,
    /// Maximum number of edges (default `50`).
    pub limit: Option<usize>,
    /// Taxonomic only: required basis (`taxonomy`, `habitat`, `characteristic`).
    pub required_basis: Option<String>,
    /// Interaction only: interaction-type code filter.
    pub interaction_type: Option<String>,
    /// Interaction only: exact confidence tier.
    pub confidence: Option<String>,
    /// Interaction only: include inferred edges (no-op in v1).
    pub include_inferred: Option<bool>,
}

/// Map pipeline errors to HTTP status and error codes (planning Modul 2 §8).
fn map_error(err: ExplorerError) -> (StatusCode, Json<Value>) {
    match err {
        ExplorerError::InvalidQuery(message) => {
            error(StatusCode::BAD_REQUEST, "invalid_query", message)
        }
        ExplorerError::SpeciesNotFound(id) => error(
            StatusCode::NOT_FOUND,
            "species_not_found",
            format!("species {id} not found"),
        ),
        // 500: generic message to the caller, diagnosis stays in the log.
        ExplorerError::InvalidDataset(diagnostic) => {
            eprintln!("[api-server] dataset error: {diagnostic}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "invalid_dataset",
                "species data is invalid",
            )
        }
        ExplorerError::InvalidWeights => {
            eprintln!("[api-server] scoring configuration error: weights are invalid");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "invalid_weights",
                "scoring configuration is invalid",
            )
        }
        ExplorerError::InvalidRevision(message) => {
            error(StatusCode::BAD_REQUEST, "invalid_revision", message)
        }
        ExplorerError::RevisionNotFound(id) => error(
            StatusCode::NOT_FOUND,
            "revision_not_found",
            format!("revision {id} not found"),
        ),
    }
}

/// Map persistence failures to the documented HTTP contract.
pub(crate) fn map_store_error(err: StoreError) -> (StatusCode, Json<Value>) {
    match err {
        StoreError::Unavailable(diagnostic) => {
            eprintln!("[api-server] storage unavailable: {diagnostic}");
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "data_unavailable",
                "relationship storage is temporarily unavailable",
            )
        }
    }
}

/// Parse the optional `required_basis` parameter into [`SimilarityBasis`].
fn parse_basis(raw: Option<&str>) -> Result<Option<SimilarityBasis>, (StatusCode, Json<Value>)> {
    match raw {
        None => Ok(None),
        Some("taxonomy") => Ok(Some(SimilarityBasis::Taxonomy)),
        Some("habitat") => Ok(Some(SimilarityBasis::Habitat)),
        Some("characteristic") => Ok(Some(SimilarityBasis::Characteristic)),
        Some(other) => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_basis",
            format!("required_basis must be taxonomy, habitat, or characteristic (got {other})"),
        )),
    }
}

/// Parse `mode`; a missing value defaults to `taxonomic` (D20).
fn parse_mode(raw: Option<&str>) -> Result<RelationshipMode, (StatusCode, Json<Value>)> {
    match raw {
        None | Some("taxonomic") => Ok(RelationshipMode::Taxonomic),
        Some("interaction") => Ok(RelationshipMode::Interaction),
        Some(other) => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_mode",
            format!("mode must be taxonomic or interaction (got {other})"),
        )),
    }
}

/// Parse an optional interaction confidence filter.
fn parse_confidence(
    raw: Option<&str>,
) -> Result<Option<InteractionConfidence>, (StatusCode, Json<Value>)> {
    match raw {
        None => Ok(None),
        Some("high") => Ok(Some(InteractionConfidence::High)),
        Some("medium") => Ok(Some(InteractionConfidence::Medium)),
        Some("low") => Ok(Some(InteractionConfidence::Low)),
        Some("inferred") => Ok(Some(InteractionConfidence::Inferred)),
        Some(other) => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            format!("confidence must be high, medium, low, or inferred (got {other})"),
        )),
    }
}

/// `GET /api/v1/species/{id}/relationships?mode={taxonomic|interaction}`
///
/// Taxonomic mode returns the existing similarity result plus `mode`, edge
/// `kind`, and `model`. Interaction mode returns only assertion-backed edges.
///
/// # Arguments
///
/// * `state` - Species snapshot and persistence handle.
/// * `id` - Center species identifier.
/// * `params` - Mode, filters, and limit.
///
/// # Returns
///
/// `200` with `{"status":"success","data":<ExplorerResult>}`, or an error body
/// mapped from planning Modul 2 §8.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_relationships(Path(1), Query(params), State(state)).await;
/// ```
pub async fn get_relationships(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Query(params): Query<RelationshipParams>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match parse_mode(params.mode.as_deref())? {
        RelationshipMode::Taxonomic => taxonomic_response(&state, id, &params),
        RelationshipMode::Interaction => interaction_response(&state, id, &params).await,
    }
}

fn taxonomic_response(
    state: &AppState,
    id: u64,
    params: &RelationshipParams,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if params.interaction_type.is_some()
        || params.confidence.is_some()
        || params.include_inferred.is_some()
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "interaction filters require mode=interaction",
        ));
    }

    let required_basis = parse_basis(params.required_basis.as_deref())?;
    let species = state.species.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;

    let query = RelationshipQuery {
        species_id: id,
        min_score: params.min_score.unwrap_or(0.0),
        limit: params.limit.unwrap_or(50),
        required_basis,
    };
    let weights = ScoreWeights::default();

    let result = explore_relationships(species, &query, &weights).map_err(map_error)?;
    let mut data = serde_json::to_value(result).map_err(|diagnostic| {
        eprintln!("[api-server] response serialization failed: {diagnostic}");
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invalid_dataset",
            "relationship response could not be serialized",
        )
    })?;
    data["mode"] = json!("taxonomic");
    data["model"] = json!({ "name": "taxonomic-similarity", "version": "v1" });
    if let Some(edges) = data
        .get_mut("network")
        .and_then(|network| network.get_mut("edges"))
        .and_then(Value::as_array_mut)
    {
        for edge in edges {
            edge["kind"] = json!("taxonomic");
        }
    }

    Ok(Json(json!({ "status": "success", "data": data })))
}

async fn interaction_response(
    state: &AppState,
    id: u64,
    params: &RelationshipParams,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if params.min_score.is_some() || params.required_basis.is_some() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "taxonomic filters require mode=taxonomic",
        ));
    }
    let confidence = parse_confidence(params.confidence.as_deref())?;
    let species = state.species.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;
    if !species.iter().any(|candidate| candidate.id == id) {
        return Err(error(
            StatusCode::NOT_FOUND,
            "species_not_found",
            format!("species {id} not found"),
        ));
    }

    let interaction_types = state
        .store
        .interaction_types()
        .await
        .map_err(map_store_error)?;
    let assertions = state
        .store
        .assertions_for_species(id)
        .await
        .map_err(map_store_error)?;
    let snapshot = InteractionSnapshot {
        species: species.clone(),
        assertions,
        interaction_types,
    };
    let query = InteractionQuery {
        limit: params.limit.unwrap_or(50),
        interaction_type: params.interaction_type.clone(),
        confidence,
        include_inferred: params.include_inferred.unwrap_or(false),
    };
    let graph = build_interaction_graph(&snapshot, id, &query).map_err(map_error)?;

    Ok(Json(json!({
        "status": "success",
        "data": {
            "mode": "interaction",
            "center_id": id,
            "related": [],
            "network": { "nodes": graph.nodes, "edges": graph.edges },
            "weights": null,
            "scoring_version": "interaction-evidence-v1",
            "model": {
                "name": "interaction-evidence",
                "version": "v1",
                "calibration": "none",
                "inference": "none",
            },
        },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::test_support::{fixture_species, seeded_state};
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use species_relationships::types::{
        AssertionStatus, Direction, EvidenceBasis, InteractionAssertion, InteractionEvidence,
        InteractionType,
    };
    use tower::ServiceExt;

    fn interaction_type(id: i64, code: &str, direction: Direction) -> InteractionType {
        InteractionType {
            id,
            code: code.to_string(),
            label: code.to_uppercase(),
            default_direction: direction,
            description: None,
            is_active: true,
            sort_order: i32::try_from(id).unwrap_or(i32::MAX),
        }
    }

    fn evidence(locality: &str) -> InteractionEvidence {
        InteractionEvidence {
            basis: EvidenceBasis::Literature,
            source: Some("https://example.org/record".to_string()),
            locality: Some(locality.to_string()),
            observed_at: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn assertion(
        id: u64,
        subject: u64,
        object: u64,
        type_id: i64,
        confidence: InteractionConfidence,
        status: AssertionStatus,
        locality: &str,
    ) -> InteractionAssertion {
        InteractionAssertion {
            id,
            subject_id: subject,
            object_id: object,
            interaction_type_id: type_id,
            direction: Direction::Directed,
            evidence: evidence(locality),
            confidence,
            status,
        }
    }

    fn seeded() -> AppState {
        seeded_state(
            fixture_species(),
            vec![
                interaction_type(1, "eats", Direction::Directed),
                interaction_type(2, "mutualist", Direction::Undirected),
            ],
            vec![
                assertion(
                    10,
                    1,
                    2,
                    1,
                    InteractionConfidence::High,
                    AssertionStatus::Active,
                    "A",
                ),
                assertion(
                    11,
                    3,
                    1,
                    1,
                    InteractionConfidence::Medium,
                    AssertionStatus::Active,
                    "B",
                ),
                assertion(
                    12,
                    1,
                    3,
                    2,
                    InteractionConfidence::Low,
                    AssertionStatus::Active,
                    "C",
                ),
                assertion(
                    13,
                    2,
                    1,
                    1,
                    InteractionConfidence::High,
                    AssertionStatus::Retracted,
                    "A",
                ),
            ],
        )
    }

    async fn get(state: AppState, uri: &str) -> (StatusCode, Value) {
        let response = crate::build_router(state)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn missing_mode_defaults_to_taxonomic_shape() {
        let (status, body) = get(seeded(), "/api/v1/species/1/relationships").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["mode"], "taxonomic");
        assert!(body["data"]["related"].is_array());
        assert_eq!(body["data"]["model"]["name"], "taxonomic-similarity");
        for edge in body["data"]["network"]["edges"].as_array().unwrap() {
            assert_eq!(edge["kind"], "taxonomic");
        }
    }

    #[tokio::test]
    async fn interaction_mode_returns_assertion_edges_only() {
        let (status, body) =
            get(seeded(), "/api/v1/species/1/relationships?mode=interaction").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["mode"], "interaction");
        assert_eq!(body["data"]["related"].as_array().unwrap().len(), 0);
        assert!(body["data"]["weights"].is_null());
        let edges = body["data"]["network"]["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 3);
        assert!(edges.iter().all(|edge| edge["assertion_id"].is_number()));
        assert!(!edges.iter().any(|edge| edge["assertion_id"] == 13));
    }

    #[tokio::test]
    async fn interaction_filters_apply() {
        let (_, body) = get(
            seeded(),
            "/api/v1/species/1/relationships?mode=interaction&interaction_type=eats&confidence=high",
        )
        .await;
        let edges = body["data"]["network"]["edges"].as_array().unwrap();

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0]["assertion_id"], 10);
    }

    #[tokio::test]
    async fn rejects_both_mode_and_cross_mode_filters() {
        let (status, body) = get(seeded(), "/api/v1/species/1/relationships?mode=both").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_mode");

        let (status, _) = get(
            seeded(),
            "/api/v1/species/1/relationships?mode=interaction&required_basis=habitat",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = get(
            seeded(),
            "/api/v1/species/1/relationships?interaction_type=eats",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn interaction_mode_rejects_unknown_center() {
        let (status, body) = get(
            seeded(),
            "/api/v1/species/99/relationships?mode=interaction",
        )
        .await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "species_not_found");
    }

    #[tokio::test]
    async fn public_revision_routes_are_removed() {
        for uri in [
            "/api/v1/revisions",
            "/api/v1/species/1/relationships/revisions",
        ] {
            let response = crate::build_router(seeded())
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }
}

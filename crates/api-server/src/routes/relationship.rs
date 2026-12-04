//! Module 2 routes — Species Relationship Explorer.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use species_relationships::types::{AttributeKind, ExplorerError, RelationshipQuery, ScoreWeights};

use super::error;
use crate::AppState;

/// Query parameters for the relationships endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct RelationshipParams {
    /// Minimum relationship score (`0.0`–`1.0`, default `0.0`).
    pub min_score: Option<f64>,
    /// Maximum number of related species (default `50`).
    pub limit: Option<usize>,
    /// Optional required evidence basis: `taxonomy`, `habitat`, or
    /// `characteristic`; any other value fails with `400 invalid_basis`.
    pub required_basis: Option<String>,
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

/// Parse the optional `required_basis` parameter into [`AttributeKind`].
fn parse_basis(raw: Option<&str>) -> Result<Option<AttributeKind>, (StatusCode, Json<Value>)> {
    match raw {
        None => Ok(None),
        Some("taxonomy") => Ok(Some(AttributeKind::Taxonomy)),
        Some("habitat") => Ok(Some(AttributeKind::Habitat)),
        Some("characteristic") => Ok(Some(AttributeKind::Characteristic)),
        Some(other) => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_basis",
            format!("required_basis must be taxonomy, habitat, or characteristic (got {other})"),
        )),
    }
}

/// `GET /api/v1/species/{id}/relationships`
///
/// Composes `species_relationships::explore_relationships` over the snapshot
/// in [`AppState`].
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 service_unavailable`.
/// * `id` - Center species identifier.
/// * `params` - `min_score`, `limit`, and optional `required_basis`.
///
/// # Returns
///
/// `200` with `{"status":"success","data":<ExplorerResult>}` (an empty result
/// still contains the center node), or an error body with `code` and
/// `message` mapped from planning Modul 2 §8: `400 invalid_query` /
/// `invalid_basis`, `404 species_not_found`, `500 invalid_dataset` /
/// `invalid_weights`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_relationships(Path(1), Query(params)).await;
/// ```
pub async fn get_relationships(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Query(params): Query<RelationshipParams>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let required_basis = parse_basis(params.required_basis.as_deref())?;

    let snapshot = Arc::clone(&*state.species.read().await);
    let species = snapshot.as_ref().as_ref().map_err(|reason| {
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

    match species_relationships::explore_relationships(species, &query, &weights) {
        Ok(result) => Ok(Json(json!({ "status": "success", "data": result }))),
        Err(err) => Err(map_error(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use kalimantanbio_shared::core::Species;
    use std::sync::Arc;
    use tower::ServiceExt;

    use crate::RevisionStore;

    /// Snapshot dari fixture bersama (5 spesies, id 1–5).
    fn test_state(species: Result<Vec<Species>, String>) -> AppState {
        AppState {
            species: Arc::new(tokio::sync::RwLock::new(Arc::new(species))),
            revisions: Arc::new(tokio::sync::RwLock::new(RevisionStore::default())),
            owner_key: Some("test-owner-key".to_string()),
        }
    }

    fn fixture_state() -> AppState {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../shared/fixtures/species.json"
        );
        let raw = std::fs::read_to_string(path).expect("fixture must exist");
        let species: Vec<Species> = serde_json::from_str(&raw).expect("fixture must parse");
        test_state(Ok(species))
    }

    fn unavailable_state() -> AppState {
        test_state(Err("database unreachable".to_string()))
    }

    async fn get(app: axum::Router, uri: &str) -> (StatusCode, Value) {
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
    async fn unknown_basis_is_rejected_with_400() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/1/relationships?required_basis=banana",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_basis");
        assert_eq!(body["status"], "error");
    }

    #[tokio::test]
    async fn known_basis_is_accepted_parameter() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/999/relationships?required_basis=habitat",
        )
        .await;
        // basis valid → lanjut ke pipeline; id 999 tidak ada → 404
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "species_not_found");
    }

    #[tokio::test]
    async fn missing_center_returns_404() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/999/relationships?min_score=0.2&limit=10",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "species_not_found");
        assert!(body["message"].as_str().unwrap().contains("999"));
    }

    #[tokio::test]
    async fn invalid_limit_returns_400() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/1/relationships?limit=99",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_query");
    }

    #[tokio::test]
    async fn data_source_outage_returns_503() {
        let (status, body) = get(
            build_router(unavailable_state()),
            "/api/v1/species/1/relationships",
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "data_unavailable");
    }

    #[tokio::test]
    async fn valid_request_returns_200_with_network() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/1/relationships?min_score=0.0&limit=10",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "success");

        let data = &body["data"];
        assert_eq!(data["center_id"], 1);
        assert_eq!(data["scoring_version"], "relationship-v1");

        let related = data["related"].as_array().expect("related must be a list");
        let nodes = data["network"]["nodes"]
            .as_array()
            .expect("nodes must be a list");
        let edges = data["network"]["edges"]
            .as_array()
            .expect("edges must be a list");
        assert_eq!(nodes.len(), related.len() + 1);
        assert_eq!(edges.len(), related.len());
        assert!(nodes
            .iter()
            .any(|node| node["id"] == 1 && node["is_center"] == true));
    }

    #[tokio::test]
    async fn second_center_request_reuses_network_contract() {
        // permintaan ulang dengan pusat baru (eksplorasi tetangga, §7)
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/3/relationships?min_score=0.2&limit=10&required_basis=taxonomy",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "success");
        assert_eq!(body["data"]["center_id"], 3);
        assert!(body["data"]["network"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == 3 && node["is_center"] == true));
    }

    #[tokio::test]
    async fn kingdom_gate_excludes_plants_from_primate_relationships() {
        let (status, body) = get(
            build_router(fixture_state()),
            "/api/v1/species/1/relationships?min_score=0.0&limit=10",
        )
        .await;

        assert_eq!(status, StatusCode::OK);

        let related = body["data"]["related"]
            .as_array()
            .expect("related must be a list");

        // Species 5 is Rafflesia (Plantae); must never relate to Primate 1
        assert!(!related.iter().any(|item| item["species"]["id"] == 5));

        // Species 3 is Pongo abelii (same genus); must be present with taxonomic_affinity "genus"
        assert!(related
            .iter()
            .any(|item| item["species"]["id"] == 3 && item["taxonomic_affinity"] == "genus"));
    }

    #[tokio::test]
    async fn same_kingdom_ecological_peers_surface_without_taxonomic_affinity() {
        let mut center: Species = serde_json::from_value(serde_json::json!({
            "id": 10,
            "scientific_name": "Pinus merkusii",
            "common_name": "Pinus",
            "description": "",
            "species_type": "native",
            "iucn": "VU",
            "cites": "-",
            "p106": "-",
            "is_verified": true,
            "image_url": null,
            "taxonomy": {
                "kingdom": "Plantae", "kingdom_id": 2,
                "phylum_division": "Tracheophyta", "phylum_division_id": 10,
                "class": "Pinopsida", "class_id": 20,
                "order": "Pinales", "order_id": 30,
                "family": "Pinaceae", "family_id": 40,
                "genus": "Pinus", "genus_id": 50
            },
            "habitats": ["montane"],
            "characteristics": ["pohon"],
            "observation_count": 0,
            "recorded_individuals_total": 0,
            "latest_observation_year": null,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        let mut plant_peer = center.clone();
        plant_peer.id = 11;
        plant_peer.scientific_name = "Shorea leprosula".to_string();
        plant_peer.taxonomy.order = "Malvales".to_string();
        plant_peer.taxonomy.family = "Dipterocarpaceae".to_string();
        plant_peer.taxonomy.genus = "Shorea".to_string();

        let mut animal_peer = center.clone();
        animal_peer.id = 12;
        animal_peer.scientific_name = "Pongo pygmaeus".to_string();
        animal_peer.taxonomy.kingdom = "Animalia".to_string();
        animal_peer.taxonomy.order = "Primates".to_string();
        animal_peer.taxonomy.family = "Hominidae".to_string();
        animal_peer.taxonomy.genus = "Pongo".to_string();
        center.habitats.insert("forest".to_string());

        let state = AppState {
            species: Arc::new(Ok(vec![center, plant_peer, animal_peer])),
        };

        let (status, body) = get(
            build_router(state),
            "/api/v1/species/10/relationships?min_score=0.0&limit=10",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let related = body["data"]["related"].as_array().expect("related list");
        assert_eq!(related.len(), 1);
        assert_eq!(related[0]["species"]["id"], 11);
        assert!(related[0].get("taxonomic_affinity").is_none());
    }
}

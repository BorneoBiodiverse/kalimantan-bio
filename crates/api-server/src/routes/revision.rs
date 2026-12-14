//! Module 2 revision routes — interaction assertions and owner moderation.
//!
//! Handlers compose the pure interaction revision engine and own every effect:
//! HTTP parsing, path/payload agreement, and store calls. Validation itself is
//! never duplicated here.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use species_relationships::interaction::{
    validate_revision, RevisionAction, RevisionProposal, RevisionTarget,
};
use species_relationships::types::{
    Direction, InteractionConfidence, InteractionEvidence, InteractionSnapshot, RevisionStatus,
};
use species_relationships::{ExplorerError, SpeciesId};

use super::error;
use super::relationship::map_store_error;
use crate::store::{parse_revision_status, ReviewDecision};
use crate::AppState;

/// JSON body accepted by the public submission route.
#[derive(Debug, Deserialize)]
pub struct RevisionPayload {
    /// Target assertion; required for `update`/`retract`, forbidden for `add`.
    #[serde(default)]
    pub assertion_id: Option<u64>,
    /// Assertion subject; required for `add`.
    #[serde(default)]
    pub subject_species_id: Option<SpeciesId>,
    /// Assertion object; required for `add`.
    #[serde(default)]
    pub object_species_id: Option<SpeciesId>,
    /// Interaction vocabulary row; required for `add`.
    #[serde(default)]
    pub interaction_type_id: Option<i64>,
    /// Assertion direction; required for `add`.
    #[serde(default)]
    pub direction: Option<Direction>,
    /// `add` | `update` | `retract`.
    pub action: String,
    /// Evidence and provenance; required for `add`.
    #[serde(default)]
    pub evidence: Option<InteractionEvidence>,
    /// Optional confidence override.
    #[serde(default)]
    pub confidence: Option<InteractionConfidence>,
    /// Public justification (10–500 characters).
    pub reason: String,
    /// Optional source URL (`http`/`https`).
    #[serde(default)]
    pub citation_url: Option<String>,
    /// Legacy habitat/characteristic field; always rejected.
    #[serde(default)]
    pub field: Option<Value>,
}

/// JSON body accepted by the rejection route.
#[derive(Debug, Deserialize)]
pub struct RejectPayload {
    /// Optional owner note.
    pub note: Option<String>,
}

/// Query parameters for the owner review queue.
#[derive(Debug, Deserialize)]
pub struct RevisionListParams {
    /// Optional `pending` | `approved` | `rejected` filter.
    pub status: Option<String>,
}

/// Parse the interaction action name.
fn parse_action(raw: &str) -> Result<RevisionAction, (StatusCode, Json<Value>)> {
    match raw {
        "add" => Ok(RevisionAction::Add),
        "update" => Ok(RevisionAction::Update),
        "retract" => Ok(RevisionAction::Retract),
        other => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            format!("action must be add, update, or retract (got {other})"),
        )),
    }
}

/// Parse the optional moderation status filter.
fn parse_status(raw: &str) -> Result<RevisionStatus, (StatusCode, Json<Value>)> {
    parse_revision_status(raw).ok_or_else(|| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            format!("status must be pending, approved, or rejected (got {raw})"),
        )
    })
}

/// Map domain revision errors to the documented HTTP contract.
fn map_revision_error(err: ExplorerError) -> (StatusCode, Json<Value>) {
    match err {
        ExplorerError::InvalidRevision(message) => {
            error(StatusCode::BAD_REQUEST, "invalid_revision", message)
        }
        ExplorerError::SpeciesNotFound(id) => error(
            StatusCode::NOT_FOUND,
            "species_not_found",
            format!("species {id} not found"),
        ),
        ExplorerError::RevisionNotFound(id) => error(
            StatusCode::NOT_FOUND,
            "revision_not_found",
            format!("revision {id} not found"),
        ),
        ExplorerError::InvalidQuery(message) => {
            error(StatusCode::BAD_REQUEST, "invalid_query", message)
        }
        ExplorerError::InvalidWeights => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invalid_weights",
            "scoring configuration is invalid",
        ),
        ExplorerError::InvalidDataset(diagnostic) => {
            eprintln!("[api-server] dataset error: {diagnostic}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "invalid_dataset",
                "species data is invalid",
            )
        }
    }
}

/// Enforce the shared owner key on moderation routes.
fn require_owner(state: &AppState, headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    let Some(expected) = state.owner_key.as_deref() else {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "owner_key_not_configured",
            "OWNER_API_KEY is not configured on the API server",
        ));
    };
    let provided = headers
        .get("x-owner-key")
        .and_then(|value| value.to_str().ok());
    if provided == Some(expected) {
        Ok(())
    } else {
        Err(error(
            StatusCode::UNAUTHORIZED,
            "invalid_owner_key",
            "a valid x-owner-key header is required",
        ))
    }
}

/// Build the validation snapshot for one proposal from PostgreSQL.
async fn validation_snapshot(
    state: &AppState,
    proposal: &RevisionProposal,
) -> Result<InteractionSnapshot, (StatusCode, Json<Value>)> {
    let species = state.species.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;

    let mut assertions = Vec::new();
    if let Some(assertion_id) = proposal.assertion_id {
        if let Some(assertion) = state
            .store
            .assertion_by_id(assertion_id)
            .await
            .map_err(map_store_error)?
        {
            assertions.push(assertion);
        }
    }
    let pair = match (proposal.subject_species_id, proposal.object_species_id) {
        (Some(subject), Some(object)) => Some((subject, object)),
        _ => assertions
            .first()
            .map(|assertion| (assertion.subject_id, assertion.object_id)),
    };
    if let Some((subject, object)) = pair {
        assertions.extend(
            state
                .store
                .assertions_for_pair(subject, object)
                .await
                .map_err(map_store_error)?,
        );
    }
    assertions.sort_by_key(|assertion| assertion.id);
    assertions.dedup_by_key(|assertion| assertion.id);

    Ok(InteractionSnapshot {
        species: species.clone(),
        assertions,
        interaction_types: state
            .store
            .interaction_types()
            .await
            .map_err(map_store_error)?,
    })
}

/// `POST /api/v1/species/{id}/relationships/revisions`
///
/// Validates and stores a pending interaction revision. The page species is
/// the subject for `add`, and either subject or object for `update`/`retract`.
///
/// # Arguments
///
/// * `state` - Species snapshot and persistence handle.
/// * `species_id` - Page species from the URL.
/// * `payload` - Interaction revision proposal.
///
/// # Returns
///
/// `201` with the pending revision, or `400 invalid_revision` /
/// `404 species_not_found` / `404 revision_not_found` / `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = submit_revision(State(state), Path(1), Json(payload)).await;
/// ```
pub async fn submit_revision(
    State(state): State<AppState>,
    Path(species_id): Path<u64>,
    Json(payload): Json<RevisionPayload>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if payload.field.is_some() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            "habitat and characteristic revisions are not accepted in Module 2",
        ));
    }

    let action = parse_action(&payload.action)?;
    let proposal = RevisionProposal {
        assertion_id: payload.assertion_id,
        subject_species_id: payload.subject_species_id,
        object_species_id: payload.object_species_id,
        interaction_type_id: payload.interaction_type_id,
        direction: payload.direction,
        action,
        evidence: payload.evidence,
        confidence: payload.confidence,
        reason: payload.reason.trim().to_string(),
        citation_url: payload
            .citation_url
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty()),
    };

    let snapshot = validation_snapshot(&state, &proposal).await?;
    let target = validate_revision(&snapshot, &proposal).map_err(map_revision_error)?;
    ensure_path_matches(species_id, &target)?;

    let revision = state
        .store
        .submit_revision(target, proposal.reason, proposal.citation_url)
        .await
        .map_err(map_store_error)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "status": "success",
            "data": { "revision": revision },
        })),
    ))
}

/// The URL species must be the subject for `add` and either side otherwise.
fn ensure_path_matches(
    species_id: SpeciesId,
    target: &RevisionTarget,
) -> Result<(), (StatusCode, Json<Value>)> {
    let matches = match target.action {
        RevisionAction::Add => target.subject_species_id == species_id,
        RevisionAction::Update | RevisionAction::Retract => {
            target.subject_species_id == species_id || target.object_species_id == species_id
        }
    };
    if matches {
        Ok(())
    } else {
        Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            "path species does not match the revision subject or object",
        ))
    }
}

/// `GET /api/v1/species/{id}/relationships/revisions`
///
/// Lists every revision that mentions the species as subject or object.
///
/// # Arguments
///
/// * `state` - Persistence handle.
/// * `id` - Species identifier.
///
/// # Returns
///
/// `200` with `{"status":"success","data":{"revisions":[...]}}`.
///
/// # Example
///
/// ```rust,ignore
/// let response = list_species_revisions(State(state), Path(1)).await;
/// ```
pub async fn list_species_revisions(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let revisions = state
        .store
        .list_species_revisions(id)
        .await
        .map_err(map_store_error)?;
    Ok(Json(json!({
        "status": "success",
        "data": { "revisions": revisions },
    })))
}

/// `GET /api/v1/revisions?status={pending|approved|rejected}`
///
/// Owner-only moderation queue, oldest first, with an optional status filter.
///
/// # Arguments
///
/// * `state` - Persistence handle.
/// * `params` - Optional status filter.
/// * `headers` - Must carry a valid `x-owner-key`.
///
/// # Returns
///
/// `200` with the revisions, or `401 invalid_owner_key` /
/// `503 owner_key_not_configured` / `400 invalid_revision`.
///
/// # Example
///
/// ```rust,ignore
/// let response = list_revisions(State(state), Query(params), headers).await;
/// ```
pub async fn list_revisions(
    State(state): State<AppState>,
    Query(params): Query<RevisionListParams>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    require_owner(&state, &headers)?;
    let filter = match params.status.as_deref() {
        None => None,
        Some(raw) => Some(parse_status(raw)?),
    };
    let revisions = state
        .store
        .list_queue(filter)
        .await
        .map_err(map_store_error)?;
    Ok(Json(json!({
        "status": "success",
        "data": { "revisions": revisions },
    })))
}

/// `POST /api/v1/revisions/{id}/approve`
///
/// Owner-only. Applies the revision and marks it approved in one transaction.
///
/// # Arguments
///
/// * `state` - Persistence handle.
/// * `id` - Revision identifier.
/// * `headers` - Must carry a valid `x-owner-key`.
///
/// # Returns
///
/// `200` with the approved revision, or `404 revision_not_found` /
/// `409 invalid_revision` / `401 invalid_owner_key`.
///
/// # Example
///
/// ```rust,ignore
/// let response = approve_revision(State(state), Path(12), headers).await;
/// ```
pub async fn approve_revision(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    require_owner(&state, &headers)?;
    review(&state, id, ReviewDecision::Approve, None).await
}

/// `POST /api/v1/revisions/{id}/reject`
///
/// Owner-only. Marks a pending revision rejected with an optional note.
///
/// # Arguments
///
/// * `state` - Persistence handle.
/// * `id` - Revision identifier.
/// * `headers` - Must carry a valid `x-owner-key`.
/// * `payload` - Optional owner note.
///
/// # Returns
///
/// `200` with the rejected revision, or `404 revision_not_found` /
/// `409 invalid_revision` / `401 invalid_owner_key`.
///
/// # Example
///
/// ```rust,ignore
/// let response = reject_revision(State(state), Path(12), headers, Json(payload)).await;
/// ```
pub async fn reject_revision(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    payload: Option<Json<RejectPayload>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    require_owner(&state, &headers)?;
    let note = payload
        .and_then(|Json(body)| body.note)
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    review(&state, id, ReviewDecision::Reject, note).await
}

async fn review(
    state: &AppState,
    id: u64,
    decision: ReviewDecision,
    note: Option<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let revision = state
        .store
        .review_revision(id, decision, note)
        .await
        .map_err(map_store_error)?;
    Ok(Json(json!({
        "status": "success",
        "data": { "revision": revision },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::test_support::{fixture_species, seeded_state, OWNER_KEY};
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use serde_json::json;
    use species_relationships::types::{
        AssertionStatus, EvidenceBasis, InteractionAssertion, InteractionType,
    };
    use tower::ServiceExt;

    fn types() -> Vec<InteractionType> {
        vec![
            InteractionType {
                id: 1,
                code: "eats".to_string(),
                label: "Eats".to_string(),
                default_direction: Direction::Directed,
                description: None,
                is_active: true,
                sort_order: 1,
            },
            InteractionType {
                id: 2,
                code: "mutualist".to_string(),
                label: "Mutualist".to_string(),
                default_direction: Direction::Undirected,
                description: None,
                is_active: true,
                sort_order: 2,
            },
        ]
    }

    fn assertions() -> Vec<InteractionAssertion> {
        vec![InteractionAssertion {
            id: 10,
            subject_id: 1,
            object_id: 2,
            interaction_type_id: 1,
            direction: Direction::Directed,
            evidence: InteractionEvidence {
                basis: EvidenceBasis::Literature,
                source: Some("https://example.org/record".to_string()),
                locality: Some("Gunung Palung".to_string()),
                observed_at: None,
                strength: None,
            },
            confidence: InteractionConfidence::High,
            status: AssertionStatus::Active,
        }]
    }

    fn state() -> AppState {
        seeded_state(
            fixture_species(),
            types(),
            assertions(),
            Some(OWNER_KEY.to_string()),
        )
    }

    async fn send(
        state: &AppState,
        method: &str,
        uri: &str,
        body: Option<Value>,
        owner: bool,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if owner {
            request = request.header("x-owner-key", OWNER_KEY);
        }
        let request = match body {
            Some(body) => request
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
            None => request.body(Body::empty()).unwrap(),
        };
        let response = crate::build_router(state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn add_body(subject: u64, object: u64) -> Value {
        json!({
            "subject_species_id": subject,
            "object_species_id": object,
            "interaction_type_id": 2,
            "direction": "undirected",
            "action": "add",
            "evidence": {
                "basis": "human_observation",
                "source": "https://example.org/observation",
                "locality": "Danum Valley"
            },
            "reason": "Field observation of a mutualistic association.",
            "citation_url": "https://example.org/paper"
        })
    }

    #[tokio::test]
    async fn add_creates_pending_revision() {
        let (status, body) = send(
            &state(),
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["data"]["revision"]["status"], "pending");
        assert_eq!(body["data"]["revision"]["target"]["subject_species_id"], 2);
        assert!(body["data"]["revision"]["target"]["assertion_id"].is_null());
    }

    #[tokio::test]
    async fn rejects_legacy_habitat_payload() {
        let (status, body) = send(
            &state(),
            "POST",
            "/api/v1/species/1/relationships/revisions",
            Some(json!({
                "field": "habitats",
                "action": "add",
                "value": "mangrove",
                "reason": "Legacy payload should be rejected."
            })),
            false,
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");
    }

    #[tokio::test]
    async fn rejects_path_species_mismatch() {
        let (status, _) = send(
            &state(),
            "POST",
            "/api/v1/species/3/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn retract_resolves_fields_from_assertion() {
        let (status, body) = send(
            &state(),
            "POST",
            "/api/v1/species/1/relationships/revisions",
            Some(json!({
                "assertion_id": 10,
                "action": "retract",
                "reason": "The original record was a misidentification."
            })),
            false,
        )
        .await;

        assert_eq!(status, StatusCode::CREATED);
        let target = &body["data"]["revision"]["target"];
        assert_eq!(target["subject_species_id"], 1);
        assert_eq!(target["object_species_id"], 2);
        assert_eq!(target["interaction_type_id"], 1);
        assert!(target["evidence"].is_null());
    }

    #[tokio::test]
    async fn update_requires_assertion_id() {
        let (status, _) = send(
            &state(),
            "POST",
            "/api/v1/species/1/relationships/revisions",
            Some(json!({
                "action": "update",
                "reason": "Missing the target assertion id."
            })),
            false,
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn approve_add_updates_interaction_graph() {
        let state = state();
        let (status, _) = send(
            &state,
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);

        let (status, body) = send(
            &state,
            "GET",
            "/api/v1/species/1/relationships?mode=interaction",
            None,
            false,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["data"]["network"]["edges"].as_array().unwrap().len(),
            1
        );

        let (status, body) = send(&state, "POST", "/api/v1/revisions/1/approve", None, true).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["revision"]["status"], "approved");

        let (_, body) = send(
            &state,
            "GET",
            "/api/v1/species/1/relationships?mode=interaction",
            None,
            false,
        )
        .await;
        assert_eq!(
            body["data"]["network"]["edges"].as_array().unwrap().len(),
            2
        );
    }

    #[tokio::test]
    async fn reject_leaves_graph_unchanged() {
        let state = state();
        send(
            &state,
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        let (status, _) = send(
            &state,
            "POST",
            "/api/v1/revisions/1/reject",
            Some(json!({ "note": "Not enough evidence." })),
            true,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (_, body) = send(
            &state,
            "GET",
            "/api/v1/species/1/relationships?mode=interaction",
            None,
            false,
        )
        .await;
        assert_eq!(
            body["data"]["network"]["edges"].as_array().unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn approve_requires_owner_key_and_pending_status() {
        let state = state();
        send(
            &state,
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        let (status, _) = send(&state, "POST", "/api/v1/revisions/1/approve", None, false).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, _) = send(&state, "POST", "/api/v1/revisions/1/approve", None, true).await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = send(&state, "POST", "/api/v1/revisions/1/approve", None, true).await;
        assert_eq!(status, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn revisions_are_visible_from_both_species() {
        let state = state();
        send(
            &state,
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        for species in [1, 2] {
            let (status, body) = send(
                &state,
                "GET",
                &format!("/api/v1/species/{species}/relationships/revisions"),
                None,
                false,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["data"]["revisions"].as_array().unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn retract_removes_edge_after_approval() {
        let state = state();
        send(
            &state,
            "POST",
            "/api/v1/species/1/relationships/revisions",
            Some(json!({
                "assertion_id": 10,
                "action": "retract",
                "reason": "The original record was a misidentification."
            })),
            false,
        )
        .await;
        let (status, _) = send(&state, "POST", "/api/v1/revisions/1/approve", None, true).await;
        assert_eq!(status, StatusCode::OK);

        let (_, body) = send(
            &state,
            "GET",
            "/api/v1/species/1/relationships?mode=interaction",
            None,
            false,
        )
        .await;
        assert_eq!(
            body["data"]["network"]["edges"].as_array().unwrap().len(),
            0
        );
    }

    #[tokio::test]
    async fn queue_filters_by_status() {
        let state = state();
        send(
            &state,
            "POST",
            "/api/v1/species/2/relationships/revisions",
            Some(add_body(2, 1)),
            false,
        )
        .await;

        let (status, body) = send(
            &state,
            "GET",
            "/api/v1/revisions?status=pending",
            None,
            true,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["revisions"].as_array().unwrap().len(), 1);

        let (_, body) = send(
            &state,
            "GET",
            "/api/v1/revisions?status=approved",
            None,
            true,
        )
        .await;
        assert_eq!(body["data"]["revisions"].as_array().unwrap().len(), 0);
    }
}

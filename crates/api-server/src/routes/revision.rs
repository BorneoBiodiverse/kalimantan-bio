//! Module 2 revision routes — public proposals and owner moderation.
//!
//! Handlers compose the pure revision functions from `species-relationships`
//! and own every effect: HTTP parsing, timestamps, the append-only log, and
//! the atomic snapshot swap.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use kalimantanbio_shared::text::normalize_text;
use serde::Deserialize;
use serde_json::{json, Value};
use species_relationships::types::{
    RelationshipRevision, RevisionAction, RevisionField, RevisionStatus,
};
use species_relationships::ExplorerError;

use super::error;
use crate::{now_epoch, persist_revisions, AppState, RevisionStore};

/// JSON body accepted by the public submission route.
#[derive(Debug, Deserialize)]
pub struct RevisionPayload {
    /// `habitats` | `characteristics`.
    pub field: String,
    /// `add` | `remove`.
    pub action: String,
    /// Raw label; normalized here (edge layer) before validation.
    pub value: String,
    /// Justification; trimmed here.
    pub reason: String,
    /// Optional source URL.
    pub citation_url: Option<String>,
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

/// Parse the evidence field name used by the public API.
fn parse_field(raw: &str) -> Result<RevisionField, (StatusCode, Json<Value>)> {
    match raw {
        "habitats" => Ok(RevisionField::Habitat),
        "characteristics" => Ok(RevisionField::Characteristic),
        other => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            format!("field must be habitats or characteristics (got {other})"),
        )),
    }
}

/// Parse the set mutation name used by the public API.
fn parse_action(raw: &str) -> Result<RevisionAction, (StatusCode, Json<Value>)> {
    match raw {
        "add" => Ok(RevisionAction::Add),
        "remove" => Ok(RevisionAction::Remove),
        other => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            format!("action must be add or remove (got {other})"),
        )),
    }
}

/// Parse the optional moderation status filter.
fn parse_status(raw: &str) -> Result<RevisionStatus, (StatusCode, Json<Value>)> {
    match raw {
        "pending" => Ok(RevisionStatus::Pending),
        "approved" => Ok(RevisionStatus::Approved),
        "rejected" => Ok(RevisionStatus::Rejected),
        other => Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            format!("status must be pending, approved, or rejected (got {other})"),
        )),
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

/// Assign a unique, monotonic id (first revision is `1`).
fn next_revision_id(store: &RevisionStore) -> u64 {
    let from_log = store
        .revisions
        .iter()
        .map(|revision| revision.id.saturating_add(1))
        .max()
        .unwrap_or(1);
    store.next_id.max(from_log)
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

/// `POST /api/v1/species/{id}/relationships/revisions`
///
/// Validates a public proposal against the current snapshot and appends it to
/// the moderation queue as `pending`.
///
/// # Arguments
///
/// * `state` - Shared revision store and species snapshot.
/// * `id` - Target species identifier.
/// * `payload` - Field, action, value, reason, and optional citation URL.
///
/// # Returns
///
/// `201` with the pending revision, or `400 invalid_revision` /
/// `404 species_not_found` / `503 data_unavailable` /
/// `500 revision_log_write_failed`.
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
    let field = parse_field(&payload.field)?;
    let action = parse_action(&payload.action)?;
    let value = normalize_text(&payload.value);
    let reason = payload.reason.trim().to_string();
    let citation_url = payload
        .citation_url
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());

    // Lock order: revisions before species (plan rule 8).
    let mut store = state.revisions.write().await;
    let snapshot = Arc::clone(&*state.species.read().await);
    let species = snapshot.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;

    let revision_id = next_revision_id(&store);
    let revision = RelationshipRevision {
        id: revision_id,
        species_id,
        field,
        action,
        value,
        reason,
        citation_url,
        status: RevisionStatus::Pending,
        submitted_at: Some(now_epoch()),
        reviewed_at: None,
        review_note: None,
    };

    species_relationships::validate_revision(&revision, species).map_err(map_revision_error)?;

    let duplicate_pending = store.revisions.iter().any(|existing| {
        existing.status == RevisionStatus::Pending
            && existing.species_id == revision.species_id
            && existing.field == revision.field
            && existing.action == revision.action
            && existing.value == revision.value
    });
    if duplicate_pending {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            "an identical pending revision already exists for this species",
        ));
    }

    let previous_next = store.next_id;
    store.next_id = revision_id.saturating_add(1);
    store.revisions.push(revision.clone());
    if let Err(reason) = persist_revisions(&store) {
        store.revisions.pop();
        store.next_id = previous_next;
        eprintln!("[api-server] revision log write failed: {reason}");
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "revision_log_write_failed",
            "the revision could not be persisted",
        ));
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "status": "success",
            "data": { "revision": revision },
        })),
    ))
}

/// `GET /api/v1/species/{id}/relationships/revisions`
///
/// Lists every revision for one species, newest first, with no owner key.
///
/// # Arguments
///
/// * `state` - Shared revision store.
/// * `id` - Target species identifier.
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
) -> Json<Value> {
    let store = state.revisions.read().await;
    let mut revisions: Vec<RelationshipRevision> = store
        .revisions
        .iter()
        .filter(|revision| revision.species_id == id)
        .cloned()
        .collect();
    revisions.sort_by_key(|revision| std::cmp::Reverse(revision.id));

    Json(json!({
        "status": "success",
        "data": { "revisions": revisions },
    }))
}

/// `GET /api/v1/revisions?status={pending|approved|rejected}`
///
/// Owner-only moderation queue, oldest first, with an optional status filter.
///
/// # Arguments
///
/// * `state` - Shared revision store.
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

    let store = state.revisions.read().await;
    let mut revisions: Vec<RelationshipRevision> = store
        .revisions
        .iter()
        .filter(|revision| filter.is_none_or(|status| revision.status == status))
        .cloned()
        .collect();
    revisions.sort_by_key(|revision| revision.id);

    Ok(Json(json!({
        "status": "success",
        "data": { "revisions": revisions },
    })))
}

/// `POST /api/v1/revisions/{id}/approve`
///
/// Owner-only. Applies the revision to a **new** snapshot, records the
/// decision, persists the log, and swaps the snapshot atomically.
///
/// # Arguments
///
/// * `state` - Shared revision store and species snapshot.
/// * `id` - Revision identifier.
/// * `headers` - Must carry a valid `x-owner-key`.
///
/// # Returns
///
/// `200` with the approved revision, or `400 invalid_revision` /
/// `404 revision_not_found` / `404 species_not_found` /
/// `503 data_unavailable` / `500 revision_log_write_failed`.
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

    // Lock order: revisions before species (plan rule 8).
    let mut store = state.revisions.write().await;
    let index = store
        .revisions
        .iter()
        .position(|revision| revision.id == id)
        .ok_or_else(|| {
            error(
                StatusCode::NOT_FOUND,
                "revision_not_found",
                format!("revision {id} not found"),
            )
        })?;
    if store.revisions[index].status != RevisionStatus::Pending {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            "only pending revisions can be approved",
        ));
    }

    // Hold the species write lock across read → apply → persist → swap so two
    // concurrent approvals cannot both fold the old snapshot and lose one.
    let mut species_guard = state.species.write().await;
    let species = species_guard.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })?;
    let next = species_relationships::apply_revision(species, &store.revisions[index])
        .map_err(map_revision_error)?;

    store.revisions[index].status = RevisionStatus::Approved;
    store.revisions[index].reviewed_at = Some(now_epoch());
    if let Err(reason) = persist_revisions(&store) {
        store.revisions[index].status = RevisionStatus::Pending;
        store.revisions[index].reviewed_at = None;
        eprintln!("[api-server] revision log write failed: {reason}");
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "revision_log_write_failed",
            "the approval could not be persisted",
        ));
    }
    let updated = store.revisions[index].clone();
    *species_guard = Arc::new(Ok(next));
    drop(species_guard);
    drop(store);

    Ok(Json(json!({
        "status": "success",
        "data": { "revision": updated },
    })))
}

/// `POST /api/v1/revisions/{id}/reject`
///
/// Owner-only. Marks a pending revision as rejected with an optional note;
/// the species snapshot is untouched.
///
/// # Arguments
///
/// * `state` - Shared revision store.
/// * `id` - Revision identifier.
/// * `headers` - Must carry a valid `x-owner-key`.
/// * `payload` - Optional owner note.
///
/// # Returns
///
/// `200` with the rejected revision, or `400 invalid_revision` /
/// `404 revision_not_found` / `401 invalid_owner_key` /
/// `503 owner_key_not_configured` / `500 revision_log_write_failed`.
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

    let mut store = state.revisions.write().await;
    let index = store
        .revisions
        .iter()
        .position(|revision| revision.id == id)
        .ok_or_else(|| {
            error(
                StatusCode::NOT_FOUND,
                "revision_not_found",
                format!("revision {id} not found"),
            )
        })?;
    if store.revisions[index].status != RevisionStatus::Pending {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_revision",
            "only pending revisions can be rejected",
        ));
    }

    let previous_note = store.revisions[index].review_note.clone();
    store.revisions[index].status = RevisionStatus::Rejected;
    store.revisions[index].reviewed_at = Some(now_epoch());
    store.revisions[index].review_note = note;
    if let Err(reason) = persist_revisions(&store) {
        store.revisions[index].status = RevisionStatus::Pending;
        store.revisions[index].reviewed_at = None;
        store.revisions[index].review_note = previous_note;
        eprintln!("[api-server] revision log write failed: {reason}");
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "revision_log_write_failed",
            "the rejection could not be persisted",
        ));
    }
    let updated = store.revisions[index].clone();

    Ok(Json(json!({
        "status": "success",
        "data": { "revision": updated },
    })))
}

#[cfg(test)]
// The guard serializes `REVISIONS_LOG` access across parallel single-threaded
// runtime tests; holding it across awaits is intentional.
#[allow(clippy::await_holding_lock)]
mod tests {
    use super::*;
    use crate::build_router;

    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use axum::Router;
    use kalimantanbio_shared::core::Species;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard};
    use tower::ServiceExt;

    const OWNER_KEY: &str = "test-owner-key";
    static LOG_LOCK: Mutex<()> = Mutex::new(());

    fn fixture_species() -> Vec<Species> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../shared/fixtures/species.json"
        );
        let raw = std::fs::read_to_string(path).expect("fixture must exist");
        serde_json::from_str(&raw).expect("fixture must parse")
    }

    fn test_state(species: Result<Vec<Species>, String>) -> AppState {
        AppState {
            species: Arc::new(tokio::sync::RwLock::new(Arc::new(species))),
            revisions: Arc::new(tokio::sync::RwLock::new(RevisionStore::default())),
            owner_key: Some(OWNER_KEY.to_string()),
        }
    }

    /// Serialize tests that touch `REVISIONS_LOG` and return a clean temp path.
    fn log_guard() -> (MutexGuard<'static, ()>, PathBuf) {
        let guard = LOG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = std::env::temp_dir().join(format!(
            "kalimantanbio-revisions-{}.json",
            std::process::id()
        ));
        std::env::set_var("REVISIONS_LOG", &path);
        let _ = std::fs::remove_file(&path);
        (guard, path)
    }

    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
        send(app, Request::get(uri).body(Body::empty()).unwrap()).await
    }

    async fn get_owner(app: &Router, uri: &str) -> (StatusCode, Value) {
        send(
            app,
            Request::get(uri)
                .header("x-owner-key", OWNER_KEY)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    async fn post_json(
        app: &Router,
        uri: &str,
        body: &Value,
        owner: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::post(uri).header("content-type", "application/json");
        if let Some(key) = owner {
            request = request.header("x-owner-key", key);
        }
        send(app, request.body(Body::from(body.to_string())).unwrap()).await
    }

    fn proposal(field: &str, action: &str, value: &str) -> Value {
        json!({
            "field": field,
            "action": action,
            "value": value,
            "reason": "IUCN lists mangrove habitat for this species.",
            "citation_url": "https://www.iucnredlist.org/",
        })
    }

    fn revision_id(body: &Value) -> u64 {
        body["data"]["revision"]["id"]
            .as_u64()
            .expect("revision id")
    }

    #[tokio::test]
    async fn submit_returns_201_pending() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));
        let (status, body) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["data"]["revision"]["status"], "pending");
        assert_eq!(body["data"]["revision"]["id"], 1);
        assert_eq!(body["data"]["revision"]["field"], "habitats");
        assert!(log.exists());
        let _ = std::fs::remove_file(log);
    }

    #[tokio::test]
    async fn submit_rejects_unknown_field_or_action() {
        let app = build_router(test_state(Ok(fixture_species())));

        let (status, body) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("banana", "add", "mangrove"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");

        let (status, body) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "upsert", "mangrove"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");
    }

    #[tokio::test]
    async fn submit_rejects_bad_reason() {
        let app = build_router(test_state(Ok(fixture_species())));
        let mut payload = proposal("habitats", "add", "mangrove");
        payload["reason"] = json!("short");

        let (status, body) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &payload,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");
    }

    #[tokio::test]
    async fn submit_rejects_unknown_species() {
        let app = build_router(test_state(Ok(fixture_species())));
        let (status, body) = post_json(
            &app,
            "/api/v1/species/999/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "species_not_found");
    }

    #[tokio::test]
    async fn owner_routes_require_key() {
        let app = build_router(test_state(Ok(fixture_species())));

        let (status, body) = get(&app, "/api/v1/revisions").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], "invalid_owner_key");

        let (status, body) = get_owner(&app, "/api/v1/revisions").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "success");
    }

    #[tokio::test]
    async fn owner_routes_report_unconfigured_key() {
        let mut state = test_state(Ok(fixture_species()));
        state.owner_key = None;
        let app = build_router(state);

        let (status, body) = get_owner(&app, "/api/v1/revisions").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "owner_key_not_configured");
    }

    #[tokio::test]
    async fn approve_applies_and_recomputes() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (status, before) =
            get(&app, "/api/v1/species/1/relationships?min_score=0&limit=10").await;
        assert_eq!(status, StatusCode::OK);
        assert!(!serde_json::to_string(&before["data"]["related"])
            .unwrap()
            .contains("mangrove"));

        for species_id in [1_u64, 3] {
            let (status, submitted) = post_json(
                &app,
                &format!("/api/v1/species/{species_id}/relationships/revisions"),
                &proposal("habitats", "add", "mangrove"),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::CREATED);
            let id = revision_id(&submitted);

            let (status, approved) = post_json(
                &app,
                &format!("/api/v1/revisions/{id}/approve"),
                &json!({}),
                Some(OWNER_KEY),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(approved["data"]["revision"]["status"], "approved");
        }

        let (status, after) =
            get(&app, "/api/v1/species/1/relationships?min_score=0&limit=10").await;
        assert_eq!(status, StatusCode::OK);
        let related = after["data"]["related"].as_array().expect("related");
        // Species 3 shares the Pongo genus, so it stays related; the shared
        // habitat must now appear in its evidence after both approvals.
        let species_three = related
            .iter()
            .find(|item| item["species"]["id"] == 3)
            .expect("species 3 remains related at min_score 0");
        assert!(serde_json::to_string(&species_three["score"])
            .unwrap()
            .contains("mangrove"));

        let _ = std::fs::remove_file(log);
    }

    #[tokio::test]
    async fn approve_requires_pending() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (_, submitted) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        let id = revision_id(&submitted);

        let (status, _) = post_json(
            &app,
            &format!("/api/v1/revisions/{id}/approve"),
            &json!({}),
            Some(OWNER_KEY),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = post_json(
            &app,
            &format!("/api/v1/revisions/{id}/approve"),
            &json!({}),
            Some(OWNER_KEY),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");

        let _ = std::fs::remove_file(log);
    }

    #[tokio::test]
    async fn approve_unknown_id_is_404() {
        let app = build_router(test_state(Ok(fixture_species())));
        let (status, body) = post_json(
            &app,
            "/api/v1/revisions/999/approve",
            &json!({}),
            Some(OWNER_KEY),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "revision_not_found");
    }

    #[tokio::test]
    async fn reject_keeps_data_unchanged() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (_, before) = get(&app, "/api/v1/species/1/relationships?min_score=0&limit=10").await;
        let (_, submitted) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        let id = revision_id(&submitted);

        let (status, rejected) = post_json(
            &app,
            &format!("/api/v1/revisions/{id}/reject"),
            &json!({"note": "Please cite a local source."}),
            Some(OWNER_KEY),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(rejected["data"]["revision"]["status"], "rejected");
        assert_eq!(
            rejected["data"]["revision"]["review_note"],
            "Please cite a local source."
        );

        let (_, after) = get(&app, "/api/v1/species/1/relationships?min_score=0&limit=10").await;
        assert_eq!(before["data"], after["data"]);

        let (status, body) = get_owner(&app, "/api/v1/revisions?status=rejected").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["revisions"].as_array().unwrap().len(), 1);

        let _ = std::fs::remove_file(log);
    }

    #[tokio::test]
    async fn approve_on_unavailable_source_is_503() {
        let state = test_state(Err("database unreachable".to_string()));
        {
            let mut store = state.revisions.write().await;
            store.revisions.push(RelationshipRevision {
                id: 1,
                species_id: 1,
                field: RevisionField::Habitat,
                action: RevisionAction::Add,
                value: "mangrove".to_string(),
                reason: "IUCN lists mangrove habitat for this species.".to_string(),
                citation_url: None,
                status: RevisionStatus::Pending,
                submitted_at: Some(1),
                reviewed_at: None,
                review_note: None,
            });
            store.next_id = 2;
        }
        let app = build_router(state);

        let (status, body) = post_json(
            &app,
            "/api/v1/revisions/1/approve",
            &json!({}),
            Some(OWNER_KEY),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "data_unavailable");
    }

    #[tokio::test]
    async fn species_revision_list_is_newest_first() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (_, first) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        let (_, second) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "remove", "wetland"),
            None,
        )
        .await;
        assert!(revision_id(&second) > revision_id(&first));

        let (status, body) = get(&app, "/api/v1/species/1/relationships/revisions").await;
        assert_eq!(status, StatusCode::OK);
        let revisions = body["data"]["revisions"].as_array().unwrap();
        assert_eq!(revisions.len(), 2);
        assert_eq!(revisions[0]["id"], revision_id(&second));

        let _ = std::fs::remove_file(log);
    }

    #[test]
    fn restart_fold_restores_approved_state() {
        let path = std::env::temp_dir().join(format!(
            "kalimantanbio-restart-fold-{}.json",
            std::process::id()
        ));
        let store = RevisionStore {
            next_id: 2,
            revisions: vec![RelationshipRevision {
                id: 1,
                species_id: 1,
                field: RevisionField::Habitat,
                action: RevisionAction::Add,
                value: "mangrove".to_string(),
                reason: "IUCN lists mangrove habitat for this species.".to_string(),
                citation_url: None,
                status: RevisionStatus::Approved,
                submitted_at: Some(1),
                reviewed_at: Some(2),
                review_note: None,
            }],
        };
        std::fs::write(&path, serde_json::to_string_pretty(&store).unwrap()).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        let loaded: RevisionStore = serde_json::from_str(&raw).unwrap();
        let folded =
            species_relationships::apply_approved_revisions(&fixture_species(), &loaded.revisions);

        assert!(folded[0].habitats.contains("mangrove"));
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn submit_rejects_duplicate_pending_revision() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (status, _) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);

        let (status, body) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "  MANGROVE "),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "invalid_revision");

        let _ = std::fs::remove_file(log);
    }

    #[tokio::test]
    async fn reject_accepts_empty_body() {
        let (_guard, log) = log_guard();
        let app = build_router(test_state(Ok(fixture_species())));

        let (_, submitted) = post_json(
            &app,
            "/api/v1/species/1/relationships/revisions",
            &proposal("habitats", "add", "mangrove"),
            None,
        )
        .await;
        let id = revision_id(&submitted);

        let (status, rejected) = send(
            &app,
            Request::post(format!("/api/v1/revisions/{id}/reject"))
                .header("x-owner-key", OWNER_KEY)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(rejected["data"]["revision"]["status"], "rejected");
        assert!(rejected["data"]["revision"]["review_note"].is_null());

        let _ = std::fs::remove_file(log);
    }
}

//! Persistence for interaction assertions and revisions.
//!
//! `Store` is either the PostgreSQL implementation used in production or an
//! in-memory implementation used by route unit tests. Handlers never see a
//! raw `PgPool`, so no route test needs a live database.

use std::sync::Arc;

use kalimantanbio_shared::core::Species;
use knowledge_citations::types::Publication;
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;

use species_relationships::interaction::{RevisionAction, RevisionTarget};
use species_relationships::types::{
    AssertionStatus, Direction, EvidenceBasis, InteractionAssertion, InteractionConfidence,
    InteractionEvidence, InteractionType, RevisionStatus, SpeciesId,
};

/// Current Unix time in seconds (0 before the epoch — dev only).
pub(crate) fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Persistence failure surfaced to the HTTP layer.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database is unreachable or returned an unexpected value.
    #[error("database unavailable: {0}")]
    Unavailable(String),
    /// The requested row does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The requested transition is not allowed from the current state.
    #[error("conflict: {0}")]
    Conflict(String),
}

impl StoreError {
    fn unavailable(error: impl std::fmt::Display) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Owner decision on a pending revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewDecision {
    /// Apply the revision and mark it approved.
    Approve,
    /// Mark the revision rejected without touching assertions.
    Reject,
}

/// Persistence handle used by every revision/relationship handler.
pub enum Store {
    /// PostgreSQL, created once at startup.
    Postgres(PgStore),
    /// In-memory double for route unit tests.
    Memory(MemoryStore),
}

impl Store {
    /// In-memory store with no seeded rows.
    pub fn memory() -> Self {
        Self::Memory(MemoryStore::default())
    }

    /// One catalog species read from the database. The in-memory store keeps no
    /// species, so tests rely on the snapshot alone.
    pub async fn species_by_id(&self, id: u64) -> Result<Option<Species>, StoreError> {
        match self {
            Self::Postgres(store) => kalimantanbio_shared::db::fetch_species_by_id(&store.pool, id)
                .await
                .map_err(StoreError::unavailable),
            Self::Memory(_) => Ok(None),
        }
    }

    /// Publication catalog of Module 5, read fresh so admin edits show up.
    pub async fn publications(&self) -> Result<Vec<Publication>, StoreError> {
        match self {
            Self::Postgres(store) => crate::publications::fetch_publications(&store.pool)
                .await
                .map_err(StoreError::unavailable),
            Self::Memory(store) => Ok(store.state.read().await.publications.clone()),
        }
    }

    /// All interaction types in display order.
    pub async fn interaction_types(&self) -> Result<Vec<InteractionType>, StoreError> {
        match self {
            Self::Postgres(store) => store.interaction_types().await,
            Self::Memory(store) => Ok(store.interaction_types().await),
        }
    }

    /// Assertions where `id` is subject or object, including retracted rows.
    pub async fn assertions_for_species(
        &self,
        id: SpeciesId,
    ) -> Result<Vec<InteractionAssertion>, StoreError> {
        match self {
            Self::Postgres(store) => store.assertions_for_species(id).await,
            Self::Memory(store) => Ok(store.assertions_for_species(id).await),
        }
    }

    /// One assertion by id, including retracted rows.
    pub async fn assertion_by_id(
        &self,
        id: u64,
    ) -> Result<Option<InteractionAssertion>, StoreError> {
        match self {
            Self::Postgres(store) => store.assertion_by_id(id).await,
            Self::Memory(store) => Ok(store.assertion_by_id(id).await),
        }
    }

    /// Assertions for an exact subject → object pair.
    pub async fn assertions_for_pair(
        &self,
        subject: SpeciesId,
        object: SpeciesId,
    ) -> Result<Vec<InteractionAssertion>, StoreError> {
        match self {
            Self::Postgres(store) => store.assertions_for_pair(subject, object).await,
            Self::Memory(store) => Ok(store.assertions_for_pair(subject, object).await),
        }
    }

    /// Insert a pending revision and return the stored row.
    pub async fn submit_revision(
        &self,
        target: RevisionTarget,
        reason: String,
        citation_url: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        match self {
            Self::Postgres(store) => store.submit_revision(target, reason, citation_url).await,
            Self::Memory(store) => store.submit_revision(target, reason, citation_url).await,
        }
    }

    /// Revisions that mention `id` as subject or object, oldest first.
    pub async fn list_species_revisions(
        &self,
        id: SpeciesId,
    ) -> Result<Vec<InteractionRevision>, StoreError> {
        match self {
            Self::Postgres(store) => store.list_species_revisions(id).await,
            Self::Memory(store) => Ok(store.list_species_revisions(id).await),
        }
    }

    /// Owner queue, optionally filtered by status, oldest first.
    pub async fn list_queue(
        &self,
        status: Option<RevisionStatus>,
    ) -> Result<Vec<InteractionRevision>, StoreError> {
        match self {
            Self::Postgres(store) => store.list_queue(status).await,
            Self::Memory(store) => Ok(store.list_queue(status).await),
        }
    }

    /// Apply an owner decision to a pending revision.
    pub async fn review_revision(
        &self,
        id: u64,
        decision: ReviewDecision,
        note: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        match self {
            Self::Postgres(store) => store.review_revision(id, decision, note).await,
            Self::Memory(store) => store.review_revision(id, decision, note).await,
        }
    }
}

/// A stored interaction revision row.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InteractionRevision {
    /// Monotonic revision id.
    pub id: u64,
    /// Resolved revision payload.
    pub target: RevisionTarget,
    /// Public justification.
    pub reason: String,
    /// Optional source URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation_url: Option<String>,
    /// Moderation state.
    pub status: RevisionStatus,
    /// Unix seconds, stamped by the adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_at: Option<u64>,
    /// Unix seconds of the review decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<u64>,
    /// Optional owner note on rejection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_note: Option<String>,
}

/// PostgreSQL store, created once from the required pool.
pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    /// Wrap an existing pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create the Rust-owned tables and verify Django's vocabulary exists.
    ///
    /// Order matters: both tables reference `interaction_types`, so the
    /// Django-owned table is checked first (D30).
    pub async fn ensure_schema(&self) -> Result<(), StoreError> {
        let exists: Option<String> =
            sqlx::query_scalar("SELECT to_regclass('interaction_types')::text")
                .fetch_one(&self.pool)
                .await
                .map_err(StoreError::unavailable)?;
        if exists.is_none() {
            return Err(StoreError::Unavailable(
                "interaction_types table is missing; run Django migrations first".to_string(),
            ));
        }

        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS interaction_assertions (
                id BIGSERIAL PRIMARY KEY,
                subject_species_id BIGINT NOT NULL,
                object_species_id BIGINT NOT NULL,
                interaction_type_id BIGINT NOT NULL REFERENCES interaction_types (id),
                direction TEXT NOT NULL CHECK (direction IN ('directed', 'undirected')),
                evidence_basis TEXT NOT NULL,
                source_url TEXT,
                locality TEXT,
                observed_at TEXT,
                confidence TEXT NOT NULL,
                status TEXT NOT NULL CHECK (status IN ('active', 'retracted', 'disputed')),
                created_at BIGINT NOT NULL,
                updated_at BIGINT NOT NULL,
                CHECK (subject_species_id <> object_species_id)
            )
            "#,
        )
        .execute(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;

        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS relationship_revisions (
                id BIGSERIAL PRIMARY KEY,
                subject_species_id BIGINT NOT NULL,
                object_species_id BIGINT NOT NULL,
                assertion_id BIGINT REFERENCES interaction_assertions (id),
                interaction_type_id BIGINT NOT NULL REFERENCES interaction_types (id),
                direction TEXT NOT NULL CHECK (direction IN ('directed', 'undirected')),
                action TEXT NOT NULL CHECK (action IN ('add', 'update', 'retract')),
                evidence JSONB,
                confidence TEXT,
                reason TEXT NOT NULL,
                citation_url TEXT,
                status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
                submitted_at BIGINT,
                reviewed_at BIGINT,
                review_note TEXT,
                CHECK (subject_species_id <> object_species_id),
                CHECK ((action = 'add') = (assertion_id IS NULL))
            )
            "#,
        )
        .execute(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;

        // `CREATE TABLE IF NOT EXISTS` does not add columns to an existing
        // table; keep the pre-release schema converging.
        sqlx::query("ALTER TABLE relationship_revisions ADD COLUMN IF NOT EXISTS confidence TEXT")
            .execute(&self.pool)
            .await
            .map_err(StoreError::unavailable)?;
        sqlx::query(
            "ALTER TABLE interaction_assertions \
             DROP COLUMN IF EXISTS strength_value, \
             DROP COLUMN IF EXISTS strength_unit",
        )
        .execute(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;

        for statement in [
            "CREATE INDEX IF NOT EXISTS idx_interaction_subject ON interaction_assertions (subject_species_id)",
            "CREATE INDEX IF NOT EXISTS idx_interaction_object ON interaction_assertions (object_species_id)",
            "CREATE INDEX IF NOT EXISTS idx_revision_pair ON relationship_revisions (subject_species_id, object_species_id)",
            "CREATE INDEX IF NOT EXISTS idx_revision_status ON relationship_revisions (status)",
            "CREATE INDEX IF NOT EXISTS idx_revision_assertion ON relationship_revisions (assertion_id)",
        ] {
            sqlx::query(statement)
                .execute(&self.pool)
                .await
                .map_err(StoreError::unavailable)?;
        }

        Ok(())
    }

    pub(crate) async fn interaction_types(&self) -> Result<Vec<InteractionType>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT id, code, label, default_direction, description, is_active, sort_order
            FROM interaction_types
            ORDER BY sort_order, label
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;

        rows.into_iter()
            .map(|row| {
                Ok(InteractionType {
                    id: row.try_get("id").map_err(StoreError::unavailable)?,
                    code: row.try_get("code").map_err(StoreError::unavailable)?,
                    label: row.try_get("label").map_err(StoreError::unavailable)?,
                    default_direction: direction_from_db(
                        row.try_get("default_direction")
                            .map_err(StoreError::unavailable)?,
                    )?,
                    description: row
                        .try_get("description")
                        .map_err(StoreError::unavailable)?,
                    is_active: row.try_get("is_active").map_err(StoreError::unavailable)?,
                    sort_order: row.try_get("sort_order").map_err(StoreError::unavailable)?,
                })
            })
            .collect()
    }

    async fn assertions_for_species(
        &self,
        id: SpeciesId,
    ) -> Result<Vec<InteractionAssertion>, StoreError> {
        let rows = sqlx::query(&format!(
            "{} WHERE subject_species_id = $1 OR object_species_id = $1 ORDER BY id",
            ASSERTION_SELECT
        ))
        .bind(id as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;
        rows.into_iter().map(assertion_from_row).collect()
    }

    async fn assertion_by_id(&self, id: u64) -> Result<Option<InteractionAssertion>, StoreError> {
        let row = sqlx::query(&format!("{} WHERE id = $1", ASSERTION_SELECT))
            .bind(id as i64)
            .fetch_optional(&self.pool)
            .await
            .map_err(StoreError::unavailable)?;
        row.map(assertion_from_row).transpose()
    }

    async fn assertions_for_pair(
        &self,
        subject: SpeciesId,
        object: SpeciesId,
    ) -> Result<Vec<InteractionAssertion>, StoreError> {
        let rows = sqlx::query(&format!(
            "{} WHERE subject_species_id = $1 AND object_species_id = $2 ORDER BY id",
            ASSERTION_SELECT
        ))
        .bind(subject as i64)
        .bind(object as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;
        rows.into_iter().map(assertion_from_row).collect()
    }

    async fn submit_revision(
        &self,
        target: RevisionTarget,
        reason: String,
        citation_url: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        let evidence = evidence_to_json(target.evidence.as_ref())?;
        let submitted_at = now_epoch();
        let id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO relationship_revisions
                (subject_species_id, object_species_id, assertion_id,
                 interaction_type_id, direction, action, evidence, confidence,
                 reason, citation_url, status, submitted_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10, 'pending', $11)
            RETURNING id
            "#,
        )
        .bind(target.subject_species_id as i64)
        .bind(target.object_species_id as i64)
        .bind(target.assertion_id.map(|id| id as i64))
        .bind(target.interaction_type_id)
        .bind(direction_to_db(target.direction))
        .bind(action_to_db(target.action))
        .bind(evidence)
        .bind(target.confidence.map(confidence_to_db))
        .bind(&reason)
        .bind(&citation_url)
        .bind(submitted_at as i64)
        .fetch_one(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;

        Ok(InteractionRevision {
            id: id as u64,
            target,
            reason,
            citation_url,
            status: RevisionStatus::Pending,
            submitted_at: Some(submitted_at),
            reviewed_at: None,
            review_note: None,
        })
    }

    async fn list_species_revisions(
        &self,
        id: SpeciesId,
    ) -> Result<Vec<InteractionRevision>, StoreError> {
        let rows = sqlx::query(&format!(
            "{} WHERE subject_species_id = $1 OR object_species_id = $1 ORDER BY id",
            REVISION_SELECT
        ))
        .bind(id as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(StoreError::unavailable)?;
        rows.into_iter().map(revision_from_row).collect()
    }

    async fn list_queue(
        &self,
        status: Option<RevisionStatus>,
    ) -> Result<Vec<InteractionRevision>, StoreError> {
        let rows = match status {
            Some(status) => {
                sqlx::query(&format!(
                    "{} WHERE status = $1 ORDER BY id",
                    REVISION_SELECT
                ))
                .bind(status_to_db(status))
                .fetch_all(&self.pool)
                .await
            }
            None => {
                sqlx::query(&format!("{} ORDER BY id", REVISION_SELECT))
                    .fetch_all(&self.pool)
                    .await
            }
        }
        .map_err(StoreError::unavailable)?;
        rows.into_iter().map(revision_from_row).collect()
    }

    async fn review_revision(
        &self,
        id: u64,
        decision: ReviewDecision,
        note: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        let mut tx = self.pool.begin().await.map_err(StoreError::unavailable)?;

        let row = sqlx::query(&format!("{} WHERE id = $1 FOR UPDATE", REVISION_SELECT))
            .bind(id as i64)
            .fetch_optional(&mut *tx)
            .await
            .map_err(StoreError::unavailable)?;
        let Some(row) = row else {
            return Err(StoreError::NotFound(format!("revision {id}")));
        };
        let revision = revision_from_row(row)?;
        if revision.status != RevisionStatus::Pending {
            return Err(StoreError::Conflict(
                "only pending revisions can be reviewed".to_string(),
            ));
        }

        let reviewed_at = now_epoch();
        if decision == ReviewDecision::Approve {
            apply_approved_target(&mut tx, &revision.target, reviewed_at).await?;
        }
        let status = match decision {
            ReviewDecision::Approve => RevisionStatus::Approved,
            ReviewDecision::Reject => RevisionStatus::Rejected,
        };
        sqlx::query(
            "UPDATE relationship_revisions SET status = $1, reviewed_at = $2, review_note = $3 WHERE id = $4",
        )
        .bind(status_to_db(status))
        .bind(reviewed_at as i64)
        .bind(&note)
        .bind(id as i64)
        .execute(&mut *tx)
        .await
        .map_err(StoreError::unavailable)?;

        tx.commit().await.map_err(StoreError::unavailable)?;

        Ok(InteractionRevision {
            status,
            reviewed_at: Some(reviewed_at),
            review_note: note,
            ..revision
        })
    }
}

const ASSERTION_SELECT: &str = r#"
    SELECT id, subject_species_id, object_species_id, interaction_type_id,
           direction, evidence_basis, source_url, locality, observed_at,
           confidence, status
    FROM interaction_assertions
"#;

const REVISION_SELECT: &str = r#"
    SELECT id, subject_species_id, object_species_id, assertion_id,
           interaction_type_id, direction, action, evidence::text AS evidence_json,
           confidence, reason, citation_url, status, submitted_at, reviewed_at,
           review_note
    FROM relationship_revisions
"#;

async fn apply_approved_target(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target: &RevisionTarget,
    now: u64,
) -> Result<(), StoreError> {
    match target.action {
        RevisionAction::Add => {
            let evidence = target
                .evidence
                .as_ref()
                .ok_or_else(|| StoreError::Conflict("add revision has no evidence".to_string()))?;
            sqlx::query(
                r#"
                INSERT INTO interaction_assertions
                    (subject_species_id, object_species_id, interaction_type_id,
                     direction, evidence_basis, source_url, locality, observed_at,
                     confidence, status, created_at, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'active', $10, $10)
                "#,
            )
            .bind(target.subject_species_id as i64)
            .bind(target.object_species_id as i64)
            .bind(target.interaction_type_id)
            .bind(direction_to_db(target.direction))
            .bind(basis_to_db(evidence.basis))
            .bind(evidence.source.as_deref())
            .bind(evidence.locality.as_deref())
            .bind(evidence.observed_at.as_deref())
            .bind(confidence_to_db(
                target.confidence.unwrap_or(InteractionConfidence::Medium),
            ))
            .bind(now as i64)
            .execute(&mut **tx)
            .await
            .map_err(StoreError::unavailable)?;
        }
        RevisionAction::Update => {
            let Some(assertion_id) = target.assertion_id else {
                return Err(StoreError::Conflict(
                    "update revision has no assertion_id".to_string(),
                ));
            };
            let Some(evidence) = target.evidence.as_ref() else {
                return Err(StoreError::Conflict(
                    "update revision has no evidence".to_string(),
                ));
            };
            let rows = sqlx::query(
                r#"
                UPDATE interaction_assertions
                SET evidence_basis = $1, source_url = $2, locality = $3,
                    observed_at = $4, confidence = COALESCE($5, confidence),
                    updated_at = $6
                WHERE id = $7 AND status = 'active'
                "#,
            )
            .bind(basis_to_db(evidence.basis))
            .bind(evidence.source.as_deref())
            .bind(evidence.locality.as_deref())
            .bind(evidence.observed_at.as_deref())
            .bind(target.confidence.map(confidence_to_db))
            .bind(now as i64)
            .bind(assertion_id as i64)
            .execute(&mut **tx)
            .await
            .map_err(StoreError::unavailable)?
            .rows_affected();
            if rows == 0 {
                return Err(StoreError::Conflict(format!(
                    "assertion {assertion_id} is not active"
                )));
            }
        }
        RevisionAction::Retract => {
            let Some(assertion_id) = target.assertion_id else {
                return Err(StoreError::Conflict(
                    "retract revision has no assertion_id".to_string(),
                ));
            };
            let rows = sqlx::query(
                "UPDATE interaction_assertions SET status = 'retracted', updated_at = $1 WHERE id = $2 AND status = 'active'",
            )
            .bind(now as i64)
            .bind(assertion_id as i64)
            .execute(&mut **tx)
            .await
            .map_err(StoreError::unavailable)?
            .rows_affected();
            if rows == 0 {
                return Err(StoreError::Conflict(format!(
                    "assertion {assertion_id} is not active"
                )));
            }
        }
    }
    Ok(())
}

fn assertion_from_row(row: sqlx::postgres::PgRow) -> Result<InteractionAssertion, StoreError> {
    Ok(InteractionAssertion {
        id: row
            .try_get::<i64, _>("id")
            .map_err(StoreError::unavailable)? as u64,
        subject_id: row
            .try_get::<i64, _>("subject_species_id")
            .map_err(StoreError::unavailable)? as u64,
        object_id: row
            .try_get::<i64, _>("object_species_id")
            .map_err(StoreError::unavailable)? as u64,
        interaction_type_id: row
            .try_get("interaction_type_id")
            .map_err(StoreError::unavailable)?,
        direction: direction_from_db(row.try_get("direction").map_err(StoreError::unavailable)?)?,
        evidence: evidence_from_columns(&row)?,
        confidence: confidence_from_db(
            row.try_get("confidence").map_err(StoreError::unavailable)?,
        )?,
        status: status_from_db(row.try_get("status").map_err(StoreError::unavailable)?)?,
    })
}

fn revision_from_row(row: sqlx::postgres::PgRow) -> Result<InteractionRevision, StoreError> {
    let evidence_json: Option<String> = row
        .try_get("evidence_json")
        .map_err(StoreError::unavailable)?;
    let evidence = match evidence_json.as_deref() {
        Some(raw) => Some(
            serde_json::from_str::<InteractionEvidence>(raw).map_err(StoreError::unavailable)?,
        ),
        None => None,
    };
    let confidence: Option<String> = row.try_get("confidence").map_err(StoreError::unavailable)?;
    let timestamp = |column: &str| -> Result<Option<u64>, StoreError> {
        let value: Option<i64> = row.try_get(column).map_err(StoreError::unavailable)?;
        Ok(value.and_then(|value| u64::try_from(value).ok()))
    };
    Ok(InteractionRevision {
        id: row
            .try_get::<i64, _>("id")
            .map_err(StoreError::unavailable)? as u64,
        target: RevisionTarget {
            assertion_id: row
                .try_get::<Option<i64>, _>("assertion_id")
                .map_err(StoreError::unavailable)?
                .map(|id| id as u64),
            subject_species_id: row
                .try_get::<i64, _>("subject_species_id")
                .map_err(StoreError::unavailable)? as u64,
            object_species_id: row
                .try_get::<i64, _>("object_species_id")
                .map_err(StoreError::unavailable)? as u64,
            interaction_type_id: row
                .try_get("interaction_type_id")
                .map_err(StoreError::unavailable)?,
            direction: direction_from_db(
                row.try_get("direction").map_err(StoreError::unavailable)?,
            )?,
            action: action_from_db(row.try_get("action").map_err(StoreError::unavailable)?)?,
            evidence,
            confidence: confidence.as_deref().map(confidence_from_db).transpose()?,
        },
        reason: row.try_get("reason").map_err(StoreError::unavailable)?,
        citation_url: row
            .try_get("citation_url")
            .map_err(StoreError::unavailable)?,
        status: revision_status_from_db(row.try_get("status").map_err(StoreError::unavailable)?)?,
        submitted_at: timestamp("submitted_at")?,
        reviewed_at: timestamp("reviewed_at")?,
        review_note: row
            .try_get("review_note")
            .map_err(StoreError::unavailable)?,
    })
}

fn evidence_from_columns(row: &sqlx::postgres::PgRow) -> Result<InteractionEvidence, StoreError> {
    Ok(InteractionEvidence {
        basis: basis_from_db(
            row.try_get("evidence_basis")
                .map_err(StoreError::unavailable)?,
        )?,
        source: row.try_get("source_url").map_err(StoreError::unavailable)?,
        locality: row.try_get("locality").map_err(StoreError::unavailable)?,
        observed_at: row
            .try_get("observed_at")
            .map_err(StoreError::unavailable)?,
    })
}

fn evidence_to_json(evidence: Option<&InteractionEvidence>) -> Result<Option<String>, StoreError> {
    evidence
        .map(|evidence| serde_json::to_string(evidence).map_err(StoreError::unavailable))
        .transpose()
}

fn direction_from_db(raw: &str) -> Result<Direction, StoreError> {
    match raw {
        "directed" => Ok(Direction::Directed),
        "undirected" => Ok(Direction::Undirected),
        other => Err(StoreError::Unavailable(format!(
            "unknown direction '{other}'"
        ))),
    }
}

fn direction_to_db(direction: Direction) -> &'static str {
    match direction {
        Direction::Directed => "directed",
        Direction::Undirected => "undirected",
    }
}

fn confidence_from_db(raw: &str) -> Result<InteractionConfidence, StoreError> {
    match raw {
        "high" => Ok(InteractionConfidence::High),
        "medium" => Ok(InteractionConfidence::Medium),
        "low" => Ok(InteractionConfidence::Low),
        "inferred" => Ok(InteractionConfidence::Inferred),
        other => Err(StoreError::Unavailable(format!(
            "unknown confidence '{other}'"
        ))),
    }
}

fn confidence_to_db(confidence: InteractionConfidence) -> &'static str {
    match confidence {
        InteractionConfidence::High => "high",
        InteractionConfidence::Medium => "medium",
        InteractionConfidence::Low => "low",
        InteractionConfidence::Inferred => "inferred",
    }
}

fn status_from_db(raw: &str) -> Result<AssertionStatus, StoreError> {
    match raw {
        "active" => Ok(AssertionStatus::Active),
        "retracted" => Ok(AssertionStatus::Retracted),
        "disputed" => Ok(AssertionStatus::Disputed),
        other => Err(StoreError::Unavailable(format!("unknown status '{other}'"))),
    }
}

fn status_to_db(status: RevisionStatus) -> &'static str {
    match status {
        RevisionStatus::Pending => "pending",
        RevisionStatus::Approved => "approved",
        RevisionStatus::Rejected => "rejected",
    }
}

fn revision_status_from_db(raw: &str) -> Result<RevisionStatus, StoreError> {
    match raw {
        "pending" => Ok(RevisionStatus::Pending),
        "approved" => Ok(RevisionStatus::Approved),
        "rejected" => Ok(RevisionStatus::Rejected),
        other => Err(StoreError::Unavailable(format!(
            "unknown revision status '{other}'"
        ))),
    }
}

fn action_from_db(raw: &str) -> Result<RevisionAction, StoreError> {
    match raw {
        "add" => Ok(RevisionAction::Add),
        "update" => Ok(RevisionAction::Update),
        "retract" => Ok(RevisionAction::Retract),
        other => Err(StoreError::Unavailable(format!("unknown action '{other}'"))),
    }
}

fn action_to_db(action: RevisionAction) -> &'static str {
    match action {
        RevisionAction::Add => "add",
        RevisionAction::Update => "update",
        RevisionAction::Retract => "retract",
    }
}

fn basis_from_db(raw: &str) -> Result<EvidenceBasis, StoreError> {
    match raw {
        "preserved_specimen" => Ok(EvidenceBasis::PreservedSpecimen),
        "human_observation" => Ok(EvidenceBasis::HumanObservation),
        "machine_observation" => Ok(EvidenceBasis::MachineObservation),
        "literature" => Ok(EvidenceBasis::Literature),
        "local_knowledge" => Ok(EvidenceBasis::LocalKnowledge),
        "inferred" => Ok(EvidenceBasis::Inferred),
        other => Err(StoreError::Unavailable(format!(
            "unknown evidence basis '{other}'"
        ))),
    }
}

fn basis_to_db(basis: EvidenceBasis) -> &'static str {
    match basis {
        EvidenceBasis::PreservedSpecimen => "preserved_specimen",
        EvidenceBasis::HumanObservation => "human_observation",
        EvidenceBasis::MachineObservation => "machine_observation",
        EvidenceBasis::Literature => "literature",
        EvidenceBasis::LocalKnowledge => "local_knowledge",
        EvidenceBasis::Inferred => "inferred",
    }
}

/// In-memory store used by route unit tests.
#[derive(Default)]
pub struct MemoryStore {
    state: RwLock<MemoryState>,
}

#[derive(Default)]
struct MemoryState {
    types: Vec<InteractionType>,
    assertions: Vec<InteractionAssertion>,
    revisions: Vec<InteractionRevision>,
    publications: Vec<Publication>,
    next_assertion_id: u64,
    next_revision_id: u64,
}

impl MemoryStore {
    /// Create a store holding only a publication catalog.
    #[cfg(test)]
    pub(crate) fn with_publications(publications: Vec<Publication>) -> Self {
        Self {
            state: RwLock::new(MemoryState {
                publications,
                ..MemoryState::default()
            }),
        }
    }

    /// Create a store seeded with vocabulary and assertions.
    pub fn seeded(types: Vec<InteractionType>, assertions: Vec<InteractionAssertion>) -> Self {
        let next_assertion_id = assertions
            .iter()
            .map(|assertion| assertion.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Self {
            state: RwLock::new(MemoryState {
                types,
                assertions,
                revisions: Vec::new(),
                publications: Vec::new(),
                next_assertion_id,
                next_revision_id: 1,
            }),
        }
    }

    pub(crate) async fn interaction_types(&self) -> Vec<InteractionType> {
        let state = self.state.read().await;
        let mut types = state.types.clone();
        types.sort_by(|left, right| {
            left.sort_order
                .cmp(&right.sort_order)
                .then_with(|| left.label.cmp(&right.label))
        });
        types
    }

    async fn assertions_for_species(&self, id: SpeciesId) -> Vec<InteractionAssertion> {
        let state = self.state.read().await;
        let mut assertions: Vec<InteractionAssertion> = state
            .assertions
            .iter()
            .filter(|assertion| assertion.subject_id == id || assertion.object_id == id)
            .cloned()
            .collect();
        assertions.sort_by_key(|assertion| assertion.id);
        assertions
    }

    async fn assertion_by_id(&self, id: u64) -> Option<InteractionAssertion> {
        let state = self.state.read().await;
        state
            .assertions
            .iter()
            .find(|assertion| assertion.id == id)
            .cloned()
    }

    async fn assertions_for_pair(
        &self,
        subject: SpeciesId,
        object: SpeciesId,
    ) -> Vec<InteractionAssertion> {
        let state = self.state.read().await;
        state
            .assertions
            .iter()
            .filter(|assertion| assertion.subject_id == subject && assertion.object_id == object)
            .cloned()
            .collect()
    }

    async fn submit_revision(
        &self,
        target: RevisionTarget,
        reason: String,
        citation_url: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        let mut state = self.state.write().await;
        let id = state.next_revision_id;
        state.next_revision_id = id.saturating_add(1);
        let revision = InteractionRevision {
            id,
            target,
            reason,
            citation_url,
            status: RevisionStatus::Pending,
            submitted_at: Some(now_epoch()),
            reviewed_at: None,
            review_note: None,
        };
        state.revisions.push(revision.clone());
        Ok(revision)
    }

    async fn list_species_revisions(&self, id: SpeciesId) -> Vec<InteractionRevision> {
        let state = self.state.read().await;
        state
            .revisions
            .iter()
            .filter(|revision| {
                revision.target.subject_species_id == id || revision.target.object_species_id == id
            })
            .cloned()
            .collect()
    }

    async fn list_queue(&self, status: Option<RevisionStatus>) -> Vec<InteractionRevision> {
        let state = self.state.read().await;
        state
            .revisions
            .iter()
            .filter(|revision| status.is_none_or(|status| revision.status == status))
            .cloned()
            .collect()
    }

    async fn review_revision(
        &self,
        id: u64,
        decision: ReviewDecision,
        note: Option<String>,
    ) -> Result<InteractionRevision, StoreError> {
        let mut state = self.state.write().await;
        let index = state
            .revisions
            .iter()
            .position(|revision| revision.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("revision {id}")))?;
        if state.revisions[index].status != RevisionStatus::Pending {
            return Err(StoreError::Conflict(
                "only pending revisions can be reviewed".to_string(),
            ));
        }

        if decision == ReviewDecision::Approve {
            let target = state.revisions[index].target.clone();
            match target.action {
                RevisionAction::Add => {
                    let evidence = target.evidence.clone().ok_or_else(|| {
                        StoreError::Conflict("add revision has no evidence".to_string())
                    })?;
                    let assertion_id = state.next_assertion_id;
                    state.next_assertion_id = assertion_id.saturating_add(1);
                    state.assertions.push(InteractionAssertion {
                        id: assertion_id,
                        subject_id: target.subject_species_id,
                        object_id: target.object_species_id,
                        interaction_type_id: target.interaction_type_id,
                        direction: target.direction,
                        confidence: target.confidence.unwrap_or(InteractionConfidence::Medium),
                        evidence,
                        status: AssertionStatus::Active,
                    });
                }
                RevisionAction::Update => {
                    let assertion_id = target.assertion_id.ok_or_else(|| {
                        StoreError::Conflict("update revision has no assertion_id".to_string())
                    })?;
                    let assertion = state
                        .assertions
                        .iter_mut()
                        .find(|assertion| assertion.id == assertion_id)
                        .ok_or_else(|| StoreError::NotFound(format!("assertion {assertion_id}")))?;
                    if assertion.status != AssertionStatus::Active {
                        return Err(StoreError::Conflict(format!(
                            "assertion {assertion_id} is not active"
                        )));
                    }
                    if let Some(evidence) = target.evidence {
                        assertion.evidence = evidence;
                    }
                    if let Some(confidence) = target.confidence {
                        assertion.confidence = confidence;
                    }
                }
                RevisionAction::Retract => {
                    let assertion_id = target.assertion_id.ok_or_else(|| {
                        StoreError::Conflict("retract revision has no assertion_id".to_string())
                    })?;
                    let assertion = state
                        .assertions
                        .iter_mut()
                        .find(|assertion| assertion.id == assertion_id)
                        .ok_or_else(|| StoreError::NotFound(format!("assertion {assertion_id}")))?;
                    if assertion.status != AssertionStatus::Active {
                        return Err(StoreError::Conflict(format!(
                            "assertion {assertion_id} is not active"
                        )));
                    }
                    assertion.status = AssertionStatus::Retracted;
                }
            }
        }

        let revision = &mut state.revisions[index];
        revision.status = match decision {
            ReviewDecision::Approve => RevisionStatus::Approved,
            ReviewDecision::Reject => RevisionStatus::Rejected,
        };
        revision.reviewed_at = Some(now_epoch());
        revision.review_note = note;
        Ok(revision.clone())
    }
}

/// Parse a revision status filter from the query string.
pub fn parse_revision_status(raw: &str) -> Option<RevisionStatus> {
    match raw {
        "pending" => Some(RevisionStatus::Pending),
        "approved" => Some(RevisionStatus::Approved),
        "rejected" => Some(RevisionStatus::Rejected),
        _ => None,
    }
}

/// Shared store handle type used by [`crate::AppState`].
pub type SharedStore = Arc<Store>;

#[cfg(test)]
mod postgres_tests {
    use super::*;

    fn target(subject: SpeciesId, object: SpeciesId) -> RevisionTarget {
        RevisionTarget {
            assertion_id: None,
            subject_species_id: subject,
            object_species_id: object,
            interaction_type_id: 1,
            direction: Direction::Directed,
            action: RevisionAction::Add,
            evidence: Some(InteractionEvidence {
                basis: EvidenceBasis::Literature,
                source: Some("https://example.org/record".to_string()),
                locality: Some("Gunung Palung".to_string()),
                observed_at: None,
            }),
            confidence: Some(InteractionConfidence::High),
        }
    }

    #[tokio::test]
    async fn postgres_roundtrip_survives_restart() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("skipping postgres test: TEST_DATABASE_URL is not set");
            return;
        };
        let schema = format!("kb_relationship_test_{}", std::process::id());
        let bootstrap = PgPool::connect(&url).await.expect("bootstrap connection");
        sqlx::query(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"))
            .execute(&bootstrap)
            .await
            .expect("drop stale schema");
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&bootstrap)
            .await
            .expect("create schema");

        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped = format!("{url}{separator}options=-c%20search_path%3D{schema}");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect(&scoped)
            .await
            .expect("schema-scoped connection");

        let store = PgStore::new(pool.clone());
        assert!(matches!(
            store.ensure_schema().await,
            Err(StoreError::Unavailable(message)) if message.contains("run Django migrations first")
        ));

        sqlx::query(
            "CREATE TABLE interaction_types (
                id BIGSERIAL PRIMARY KEY,
                code TEXT NOT NULL UNIQUE,
                label TEXT NOT NULL,
                default_direction TEXT NOT NULL,
                description TEXT,
                is_active BOOLEAN NOT NULL DEFAULT TRUE,
                sort_order INTEGER NOT NULL DEFAULT 0
            )",
        )
        .execute(&pool)
        .await
        .expect("django-owned table");
        sqlx::query(
            "INSERT INTO interaction_types (id, code, label, default_direction, is_active, sort_order)
             VALUES (1, 'eats', 'Eats', 'directed', TRUE, 10)",
        )
        .execute(&pool)
        .await
        .expect("seed type");

        store.ensure_schema().await.expect("schema");
        // Idempotent second run.
        store.ensure_schema().await.expect("schema rerun");

        let pending = store
            .submit_revision(
                target(1, 2),
                "A long enough revision reason.".to_string(),
                None,
            )
            .await
            .expect("submit");
        assert_eq!(pending.status, RevisionStatus::Pending);
        assert!(store
            .list_species_revisions(2)
            .await
            .expect("list")
            .iter()
            .any(|revision| revision.id == pending.id));

        let approved = store
            .review_revision(pending.id, ReviewDecision::Approve, None)
            .await
            .expect("approve");
        assert_eq!(approved.status, RevisionStatus::Approved);

        let assertions = store.assertions_for_species(1).await.expect("assertions");
        assert_eq!(assertions.len(), 1);
        assert_eq!(assertions[0].confidence, InteractionConfidence::High);
        assert_eq!(assertions[0].status, AssertionStatus::Active);

        // Simulated restart: a new store over the same pool still sees the row.
        let restarted = PgStore::new(pool.clone());
        assert_eq!(
            restarted
                .assertions_for_species(1)
                .await
                .expect("restart assertions")
                .len(),
            1
        );

        let retract = RevisionTarget {
            assertion_id: Some(assertions[0].id),
            action: RevisionAction::Retract,
            evidence: None,
            confidence: None,
            ..target(1, 2)
        };
        let retract_revision = store
            .submit_revision(retract, "A long enough retract reason.".to_string(), None)
            .await
            .expect("submit retract");
        store
            .review_revision(retract_revision.id, ReviewDecision::Approve, None)
            .await
            .expect("approve retract");
        assert_eq!(
            store.assertions_for_species(1).await.expect("retracted")[0].status,
            AssertionStatus::Retracted
        );

        sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
            .execute(&bootstrap)
            .await
            .expect("cleanup schema");
    }
}

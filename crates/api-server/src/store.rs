//! Persistence for interaction vocabulary, assertions, and live species reads.
//!
//! Django owns the schema and Admin CRUD for `repository_species`,
//! `interaction_types`, and `interaction_assertions`. The Rust `api-server`
//! reads these PostgreSQL tables live so Admin edits appear in the network
//! immediately without a service restart. Route unit tests use `MemoryStore`
//! so no route test needs a live database.

use std::sync::Arc;

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::db::fetch_all_species;
use sqlx::{PgPool, Row};
#[cfg(test)]
use tokio::sync::RwLock;

use species_relationships::types::{
    AssertionStatus, Direction, EvidenceBasis, InteractionAssertion, InteractionConfidence,
    InteractionEvidence, InteractionType, SpeciesId,
};

/// Persistence failure surfaced to the HTTP layer.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database is unreachable or returned an unexpected value.
    #[error("database unavailable: {0}")]
    Unavailable(String),
}

impl StoreError {
    fn unavailable(error: impl std::fmt::Display) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Persistence handle used by Module 2 relationship handlers.
pub enum Store {
    /// PostgreSQL, created once from the required pool.
    Postgres(PgStore),
    /// In-memory double for route unit tests.
    #[cfg(test)]
    Memory(MemoryStore),
}

impl Store {
    /// In-memory store with no seeded rows (unit tests only).
    #[cfg(test)]
    pub fn memory() -> Self {
        Self::Memory(MemoryStore::default())
    }

    /// Load the current species catalog live from PostgreSQL, or return the
    /// configured snapshot in unit tests.
    pub async fn load_species(
        &self,
        _fallback: &Result<Vec<Species>, String>,
    ) -> Result<Vec<Species>, StoreError> {
        match self {
            Self::Postgres(store) => fetch_all_species(&store.pool)
                .await
                .map_err(StoreError::unavailable),
            #[cfg(test)]
            Self::Memory(_) => _fallback.clone().map_err(StoreError::Unavailable),
        }
    }

    /// All interaction types in display order.
    pub async fn interaction_types(&self) -> Result<Vec<InteractionType>, StoreError> {
        match self {
            Self::Postgres(store) => store.interaction_types().await,
            #[cfg(test)]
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
            #[cfg(test)]
            Self::Memory(store) => Ok(store.assertions_for_species(id).await),
        }
    }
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

    /// Verify that the Django-owned interaction tables exist in PostgreSQL.
    ///
    /// Django migrations (`0024_interactiontype` and `0025_interactionassertion`)
    /// own both tables; `api-server` never runs DDL at startup.
    pub async fn ensure_schema(&self) -> Result<(), StoreError> {
        for table in ["interaction_types", "interaction_assertions"] {
            let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
                .bind(table)
                .fetch_one(&self.pool)
                .await
                .map_err(StoreError::unavailable)?;
            if exists.is_none() {
                return Err(StoreError::Unavailable(format!(
                    "{table} table is missing; run Django migrations first"
                )));
            }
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
}

const ASSERTION_SELECT: &str = r#"
    SELECT id, subject_species_id, object_species_id, interaction_type_id,
           direction, evidence_basis, source_url, locality, observed_at,
           confidence, status
    FROM interaction_assertions
"#;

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

fn direction_from_db(raw: &str) -> Result<Direction, StoreError> {
    match raw {
        "directed" => Ok(Direction::Directed),
        "undirected" => Ok(Direction::Undirected),
        other => Err(StoreError::Unavailable(format!(
            "unknown direction '{other}'"
        ))),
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

fn status_from_db(raw: &str) -> Result<AssertionStatus, StoreError> {
    match raw {
        "active" => Ok(AssertionStatus::Active),
        "retracted" => Ok(AssertionStatus::Retracted),
        "disputed" => Ok(AssertionStatus::Disputed),
        other => Err(StoreError::Unavailable(format!("unknown status '{other}'"))),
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

/// In-memory store used by route unit tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryStore {
    state: RwLock<MemoryState>,
}

#[cfg(test)]
#[derive(Default)]
struct MemoryState {
    types: Vec<InteractionType>,
    assertions: Vec<InteractionAssertion>,
}

#[cfg(test)]
impl MemoryStore {
    /// Create a store seeded with vocabulary and assertions.
    pub fn seeded(types: Vec<InteractionType>, assertions: Vec<InteractionAssertion>) -> Self {
        Self {
            state: RwLock::new(MemoryState { types, assertions }),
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
}

/// Shared store handle type used by [`crate::AppState`].
pub type SharedStore = Arc<Store>;

#[cfg(test)]
mod postgres_tests {
    use super::*;

    #[tokio::test]
    async fn postgres_reads_django_owned_interaction_tables() {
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
            Err(StoreError::Unavailable(message)) if message.contains("interaction_types")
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
        .expect("django-owned interaction_types");

        assert!(matches!(
            store.ensure_schema().await,
            Err(StoreError::Unavailable(message)) if message.contains("interaction_assertions")
        ));

        sqlx::query(
            "CREATE TABLE interaction_assertions (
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
                created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                CHECK (subject_species_id <> object_species_id)
            )",
        )
        .execute(&pool)
        .await
        .expect("django-owned interaction_assertions");

        sqlx::query(
            "INSERT INTO interaction_types (id, code, label, default_direction, is_active, sort_order)
             VALUES (1, 'eats', 'Eats', 'directed', TRUE, 10)",
        )
        .execute(&pool)
        .await
        .expect("seed type");

        store.ensure_schema().await.expect("schema");
        store.ensure_schema().await.expect("schema rerun");

        sqlx::query(
            "INSERT INTO interaction_assertions
                (subject_species_id, object_species_id, interaction_type_id,
                 direction, evidence_basis, source_url, locality, observed_at,
                 confidence, status)
             VALUES (1, 2, 1, 'directed', 'literature', 'https://example.org/record',
                     'Gunung Palung', '2024-03-01', 'high', 'active')",
        )
        .execute(&pool)
        .await
        .expect("insert assertion");

        let types = store.interaction_types().await.expect("types");
        assert_eq!(types.len(), 1);
        assert_eq!(types[0].code, "eats");

        let assertions = store.assertions_for_species(1).await.expect("assertions");
        assert_eq!(assertions.len(), 1);
        assert_eq!(assertions[0].confidence, InteractionConfidence::High);
        assert_eq!(assertions[0].status, AssertionStatus::Active);
        assert_eq!(
            assertions[0].evidence.locality.as_deref(),
            Some("Gunung Palung")
        );

        // Live update simulating Django Admin retracting the edge.
        sqlx::query("UPDATE interaction_assertions SET status = 'retracted' WHERE id = $1")
            .bind(assertions[0].id as i64)
            .execute(&pool)
            .await
            .expect("retract assertion");
        assert_eq!(
            store.assertions_for_species(2).await.expect("retracted")[0].status,
            AssertionStatus::Retracted
        );

        sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
            .execute(&bootstrap)
            .await
            .expect("cleanup schema");
    }
}

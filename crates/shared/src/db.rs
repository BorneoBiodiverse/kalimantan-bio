//! Database access layer: connection pooling and PostgreSQL species queries.

use std::collections::HashSet;

use sqlx::postgres::{PgPoolOptions, PgRow};
use sqlx::{Pool, Postgres, Row};

use crate::core::{Observation, Species, Taxonomy};

/// Base SQL selecting all [`Species`] fields joined with the full taxonomy
/// hierarchy and aggregated observation statistics from PostgreSQL.
const SELECT_SPECIES_SQL: &str = r#"
SELECT
    s.id,
    s.scientific_name,
    s.common_name,
    s.description,
    s.type AS species_type,
    s.iucn,
    s.cites,
    s.p106,
    s.is_verified,
    NULLIF(s.image, '') AS image_url,
    k.id AS kingdom_id,
    k.name AS kingdom,
    p.id AS phylum_division_id,
    p.name AS phylum_division,
    c.id AS class_id,
    c.name AS class,
    o.id AS order_id,
    o.name AS "order",
    f.id AS family_id,
    f.name AS family,
    g.id AS genus_id,
    g.name AS genus,
    COALESCE(obs.observation_count, 0)::integer AS observation_count,
    COALESCE(obs.recorded_individuals_total, 0)::integer AS recorded_individuals_total,
    obs.latest_observation_year::integer AS latest_observation_year,
    to_char(s.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') AS created_at,
    to_char(s.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') AS updated_at
FROM repository_species s
INNER JOIN repository_genus g ON g.id = s.genus_id
INNER JOIN repository_family f ON f.id = g.family_id
INNER JOIN repository_order o ON o.id = f.order_id
INNER JOIN repository_class c ON c.id = o.class_field_id
INNER JOIN repository_phylumdivision p ON p.id = c.phylum_division_id
INNER JOIN repository_kingdom k ON k.id = p.kingdom_id
LEFT JOIN (
    SELECT
        species_id,
        COUNT(*)::integer AS observation_count,
        COALESCE(SUM(count), 0)::integer AS recorded_individuals_total,
        MAX(EXTRACT(YEAR FROM date))::integer AS latest_observation_year
    FROM borneo_gis_observation
    GROUP BY species_id
) obs ON obs.species_id = s.id
"#;

/// Safely converts a non-negative PostgreSQL `BIGINT` (`i64`) into `u64`.
fn pg_id(row: &PgRow, column: &str) -> Result<u64, sqlx::Error> {
    let raw: i64 = row.try_get(column)?;
    u64::try_from(raw).map_err(|err| sqlx::Error::ColumnDecode {
        index: column.to_string(),
        source: Box::new(err),
    })
}

/// Maps a PostgreSQL query row into a domain [`Species`] record.
fn row_to_species(row: &PgRow) -> Result<Species, sqlx::Error> {
    let obs_count: i32 = row.try_get("observation_count")?;
    let total_ind: i32 = row.try_get("recorded_individuals_total")?;
    let latest_year: Option<i32> = row.try_get("latest_observation_year")?;

    Ok(Species {
        id: pg_id(row, "id")?,
        scientific_name: row.try_get("scientific_name")?,
        common_name: row.try_get("common_name")?,
        description: row.try_get("description")?,
        species_type: row.try_get("species_type")?,
        iucn: row.try_get("iucn")?,
        cites: row.try_get("cites")?,
        p106: row.try_get("p106")?,
        is_verified: row.try_get("is_verified")?,
        image_url: row.try_get("image_url")?,
        taxonomy: Taxonomy {
            kingdom: row.try_get("kingdom")?,
            kingdom_id: pg_id(row, "kingdom_id")?,
            phylum_division: row.try_get("phylum_division")?,
            phylum_division_id: pg_id(row, "phylum_division_id")?,
            class: row.try_get("class")?,
            class_id: pg_id(row, "class_id")?,
            order: row.try_get("order")?,
            order_id: pg_id(row, "order_id")?,
            family: row.try_get("family")?,
            family_id: pg_id(row, "family_id")?,
            genus: row.try_get("genus")?,
            genus_id: pg_id(row, "genus_id")?,
        },
        habitats: HashSet::new(),
        characteristics: HashSet::new(),
        observation_count: u32::try_from(obs_count).unwrap_or(0),
        recorded_individuals_total: u32::try_from(total_ind).unwrap_or(0),
        latest_observation_year: latest_year.and_then(|y| u32::try_from(y).ok()),
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Maps a PostgreSQL observation row into a domain [`Observation`] record.
fn row_to_observation(row: &PgRow) -> Result<Observation, sqlx::Error> {
    let kab_id: Option<i64> = row.try_get("kabupaten_id")?;

    Ok(Observation {
        id: pg_id(row, "id")?,
        species_id: pg_id(row, "species_id")?,
        latitude: row.try_get("latitude")?,
        longitude: row.try_get("longitude")?,
        date: row.try_get("date")?,
        count: row.try_get("count")?,
        is_verified: row.try_get("is_verified")?,
        source_method: row.try_get("source_method")?,
        kabupaten_id: kab_id.and_then(|v| u64::try_from(v).ok()).unwrap_or(0),
        kabupaten_name: row
            .try_get::<Option<String>, _>("kabupaten_name")?
            .unwrap_or_default(),
        province_name: row
            .try_get::<Option<String>, _>("province_name")?
            .unwrap_or_default(),
    })
}

/// Create a database connection pool.
///
/// # Arguments
///
/// * `database_url` - PostgreSQL connection string (e.g. from `DATABASE_URL`).
///
/// # Returns
///
/// A ready [`Pool<Postgres>`], or a [`sqlx::Error`].
///
/// # Used By
///
/// - **API Server**: Single shared connection pool for all routes (called once at startup)
///
/// # Example
///
/// ```rust,ignore
/// let pool = create_pool("postgresql://user:pass@host/db").await?;
/// ```
pub async fn create_pool(database_url: &str) -> Result<Pool<Postgres>, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(5)
        .connect(database_url)
        .await
}

/// Fetch all species from the database.
///
/// # Arguments
///
/// * `pool` - The shared connection pool.
///
/// # Returns
///
/// The full list of species ordered by `id`, or a [`sqlx::Error`].
///
/// # Used By
///
/// - **API Server**: All route handlers fetch data to pass to module functions
///   - Search route: Fetches all species, passes to `search()`
///   - Relationship route: Fetches dataset for relationship exploration
///   - Taxonomy route: Fetches species for diversity analysis
///   - Comparison route: Fetches species for comparison
///
/// # Example
///
/// ```rust,ignore
/// let all = fetch_all_species(&pool).await?;
/// ```
pub async fn fetch_all_species(pool: &Pool<Postgres>) -> Result<Vec<Species>, sqlx::Error> {
    let sql = format!("{SELECT_SPECIES_SQL} ORDER BY s.id ASC");
    let rows = sqlx::query(&sql).fetch_all(pool).await?;
    rows.iter().map(row_to_species).collect()
}

/// Fetch a single species by identifier.
///
/// # Arguments
///
/// * `pool` - The shared connection pool.
/// * `id` - The species identifier.
///
/// # Returns
///
/// The species when found, `None` otherwise, or a [`sqlx::Error`].
///
/// # Used By
///
/// - **API Server**: Route handlers for specific species operations
///   - Module 2 routes: Fetch center species for relationship exploration
///   - Module 4 routes: Fetch specific species for comparison
///   - Detail routes: Individual species pages
///
/// # Example
///
/// ```rust,ignore
/// let species = fetch_species_by_id(&pool, 42).await?;
/// ```
pub async fn fetch_species_by_id(
    pool: &Pool<Postgres>,
    id: u64,
) -> Result<Option<Species>, sqlx::Error> {
    let Ok(pg_species_id) = i64::try_from(id) else {
        return Ok(None);
    };
    let sql = format!("{SELECT_SPECIES_SQL} WHERE s.id = $1");
    let row = sqlx::query(&sql)
        .bind(pg_species_id)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(row_to_species).transpose()
}

/// Fetch observations for a species.
///
/// # Arguments
///
/// * `pool` - The shared connection pool.
/// * `species_id` - The species identifier.
///
/// # Returns
///
/// The list of observations, or a [`sqlx::Error`].
///
/// # Used By
///
/// - **API Server**: Route handlers needing observation data
///   - Module 4 routes: Get observations for distribution comparison
///   - Observation detail routes: Show species observation history
///
/// # Example
///
/// ```rust,ignore
/// let observations = fetch_observations_for_species(&pool, 42).await?;
/// ```
pub async fn fetch_observations_for_species(
    pool: &Pool<Postgres>,
    species_id: u64,
) -> Result<Vec<Observation>, sqlx::Error> {
    let Ok(pg_species_id) = i64::try_from(species_id) else {
        return Ok(Vec::new());
    };
    let rows = sqlx::query(
        r#"
        SELECT
            o.id,
            o.species_id,
            ST_Y(o.point::geometry)::double precision AS latitude,
            ST_X(o.point::geometry)::double precision AS longitude,
            to_char(o.date, 'YYYY-MM-DD') AS date,
            o.count,
            o.is_verified,
            o.source_method,
            o.kabupaten_id,
            k.name AS kabupaten_name,
            pr.name AS province_name
        FROM borneo_gis_observation o
        LEFT JOIN borneo_gis_kabupaten k ON k.id = o.kabupaten_id
        LEFT JOIN borneo_gis_provinsi pr ON pr.id = k.provinsi_id
        WHERE o.species_id = $1
        ORDER BY o.date DESC, o.id DESC
        "#,
    )
    .bind(pg_species_id)
    .fetch_all(pool)
    .await?;

    rows.iter().map(row_to_observation).collect()
}

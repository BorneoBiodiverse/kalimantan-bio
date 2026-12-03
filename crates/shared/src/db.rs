//! Database access layer: connection pooling and species queries.

use std::collections::HashSet;

use sqlx::{postgres::PgPoolOptions, Pool, Postgres, Row};

use crate::core::{Observation, Species, Taxonomy};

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
        .max_connections(10)
        .connect(database_url)
        .await
}

/// Convert a PostgreSQL BIGINT into a non-negative u64.
fn to_u64(value: i64, field: &str) -> Result<u64, sqlx::Error> {
    u64::try_from(value)
        .map_err(|_| sqlx::Error::Protocol(
            format!("Invalid negative value for {field}: {value}")
        ))
}

/// Convert a PostgreSQL BIGINT into a non-negative u32.
fn to_u32(value: i64, field: &str) -> Result<u32, sqlx::Error> {
    u32::try_from(value)
        .map_err(|_| sqlx::Error::Protocol(
            format!("Value out of range for {field}: {value}")
        ))
}

/// Fetch all species from the database.
///
/// # Arguments
///
/// * `pool` - The shared connection pool.
///
/// # Returns
///
/// The full list of species, or a [`sqlx::Error`].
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
    let rows = sqlx::query(
        r#"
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
            s.image AS image_url,
            s.created_at::text AS created_at,
            s.updated_at::text AS updated_at,

            g.id AS genus_id,
            g.name AS genus_name,

            f.id AS family_id,
            f.name AS family_name,

            ord.id AS order_id,
            ord.name AS order_name,

            c.id AS class_id,
            c.name AS class_name,

            pd.id AS phylum_division_id,
            pd.name AS phylum_division_name,

            k.id AS kingdom_id,
            k.name AS kingdom_name,

            (
                SELECT COUNT(*)
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            )::bigint AS observation_count,

            (
                SELECT COALESCE(SUM(o.count), 0)
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            )::bigint AS recorded_individuals_total,

            (
                SELECT EXTRACT(YEAR FROM MAX(o.date))::integer
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            ) AS latest_observation_year

        FROM repository_species s
        INNER JOIN repository_genus g
            ON s.genus_id = g.id
        INNER JOIN repository_family f
            ON g.family_id = f.id
        INNER JOIN repository_order ord
            ON f.order_id = ord.id
        INNER JOIN repository_class c
            ON ord.class_field_id = c.id
        INNER JOIN repository_phylumdivision pd
            ON c.phylum_division_id = pd.id
        INNER JOIN repository_kingdom k
            ON pd.kingdom_id = k.id

        ORDER BY s.id
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut species_list = Vec::with_capacity(rows.len());

    for row in rows {
        let id = to_u64(row.try_get("id")?, "species.id")?;

        let taxonomy = Taxonomy {
            kingdom: row.try_get("kingdom_name")?,
            kingdom_id: to_u64(row.try_get("kingdom_id")?, "kingdom.id")?,

            phylum_division: row.try_get("phylum_division_name")?,
            phylum_division_id: to_u64(
                row.try_get("phylum_division_id")?,
                "phylum_division.id",
            )?,

            class: row.try_get("class_name")?,
            class_id: to_u64(row.try_get("class_id")?, "class.id")?,

            order: row.try_get("order_name")?,
            order_id: to_u64(row.try_get("order_id")?, "order.id")?,

            family: row.try_get("family_name")?,
            family_id: to_u64(row.try_get("family_id")?, "family.id")?,

            genus: row.try_get("genus_name")?,
            genus_id: to_u64(row.try_get("genus_id")?, "genus.id")?,
        };

        let latest_year: Option<i32> =
            row.try_get("latest_observation_year")?;

        let latest_observation_year = latest_year
            .map(|year| {
                u32::try_from(year).map_err(|_| {
                    sqlx::Error::Protocol(
                        format!("Invalid observation year: {year}")
                    )
                })
            })
            .transpose()?;

        species_list.push(Species {
            id,
            scientific_name: row.try_get("scientific_name")?,
            common_name: row.try_get("common_name")?,
            description: row.try_get("description")?,
            species_type: row.try_get("species_type")?,
            iucn: row.try_get("iucn")?,
            cites: row.try_get("cites")?,
            p106: row.try_get("p106")?,
            is_verified: row.try_get("is_verified")?,
            image_url: row.try_get("image_url")?,
            taxonomy,
            habitats: HashSet::new(),
            characteristics: HashSet::new(),
            observation_count: to_u32(
                row.try_get("observation_count")?,
                "observation_count",
            )?,
            recorded_individuals_total: to_u32(
                row.try_get("recorded_individuals_total")?,
                "recorded_individuals_total",
            )?,
            latest_observation_year,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        });
    }

    Ok(species_list)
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
    let id = i64::try_from(id).map_err(|_| {
        sqlx::Error::Protocol(
            format!("Invalid species ID: {id}")
        )
    })?;

    let row = sqlx::query(
        r#"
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
            s.image AS image_url,
            s.created_at::text AS created_at,
            s.updated_at::text AS updated_at,

            g.id AS genus_id,
            g.name AS genus_name,

            f.id AS family_id,
            f.name AS family_name,

            ord.id AS order_id,
            ord.name AS order_name,

            c.id AS class_id,
            c.name AS class_name,

            pd.id AS phylum_division_id,
            pd.name AS phylum_division_name,

            k.id AS kingdom_id,
            k.name AS kingdom_name,

            (
                SELECT COUNT(*)
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            )::bigint AS observation_count,

            (
                SELECT COALESCE(SUM(o.count), 0)
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            )::bigint AS recorded_individuals_total,

            (
                SELECT EXTRACT(YEAR FROM MAX(o.date))::integer
                FROM borneo_gis_observation o
                WHERE o.species_id = s.id
            ) AS latest_observation_year

        FROM repository_species s
        INNER JOIN repository_genus g
            ON s.genus_id = g.id
        INNER JOIN repository_family f
            ON g.family_id = f.id
        INNER JOIN repository_order ord
            ON f.order_id = ord.id
        INNER JOIN repository_class c
            ON ord.class_field_id = c.id
        INNER JOIN repository_phylumdivision pd
            ON c.phylum_division_id = pd.id
        INNER JOIN repository_kingdom k
            ON pd.kingdom_id = k.id

        WHERE s.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let latest_year: Option<i32> =
        row.try_get("latest_observation_year")?;

    let latest_observation_year = latest_year
        .map(|year| {
            u32::try_from(year).map_err(|_| {
                sqlx::Error::Protocol(
                    format!("Invalid observation year: {year}")
                )
            })
        })
        .transpose()?;

    let taxonomy = Taxonomy {
        kingdom: row.try_get("kingdom_name")?,
        kingdom_id: to_u64(row.try_get("kingdom_id")?, "kingdom.id")?,

        phylum_division: row.try_get("phylum_division_name")?,
        phylum_division_id: to_u64(
            row.try_get("phylum_division_id")?,
            "phylum_division.id",
        )?,

        class: row.try_get("class_name")?,
        class_id: to_u64(row.try_get("class_id")?, "class.id")?,

        order: row.try_get("order_name")?,
        order_id: to_u64(row.try_get("order_id")?, "order.id")?,

        family: row.try_get("family_name")?,
        family_id: to_u64(row.try_get("family_id")?, "family.id")?,

        genus: row.try_get("genus_name")?,
        genus_id: to_u64(row.try_get("genus_id")?, "genus.id")?,
    };

    let species = Species {
        id: to_u64(row.try_get("id")?, "species.id")?,
        scientific_name: row.try_get("scientific_name")?,
        common_name: row.try_get("common_name")?,
        description: row.try_get("description")?,
        species_type: row.try_get("species_type")?,
        iucn: row.try_get("iucn")?,
        cites: row.try_get("cites")?,
        p106: row.try_get("p106")?,
        is_verified: row.try_get("is_verified")?,
        image_url: row.try_get("image_url")?,
        taxonomy,
        habitats: HashSet::new(),
        characteristics: HashSet::new(),
        observation_count: to_u32(
            row.try_get("observation_count")?,
            "observation_count",
        )?,
        recorded_individuals_total: to_u32(
            row.try_get("recorded_individuals_total")?,
            "recorded_individuals_total",
        )?,
        latest_observation_year,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    };

    Ok(Some(species))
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
    let species_id = i64::try_from(species_id).map_err(|_| {
        sqlx::Error::Protocol(
            format!("Invalid species_id: {species_id}")
        )
    })?;

    let rows = sqlx::query(
        r#"
        SELECT
            o.id,
            o.species_id,
            ST_Y(o.point)::double precision AS latitude,
            ST_X(o.point)::double precision AS longitude,
            o.date::text AS observation_date,
            o.count,
            o.is_verified,
            o.source_method,
            k.id AS kabupaten_id,
            k.name AS kabupaten_name,
            p.name AS province_name
        FROM borneo_gis_observation o
        INNER JOIN borneo_gis_kabupaten k
            ON o.kabupaten_id = k.id
        INNER JOIN borneo_gis_provinsi p
            ON k.provinsi_id = p.id
        WHERE o.species_id = $1
        ORDER BY o.date DESC, o.id DESC
        "#
    )
    .bind(species_id)
    .fetch_all(pool)
    .await?;

    let mut observations = Vec::with_capacity(rows.len());

    for row in rows {
        observations.push(Observation {
            id: to_u64(row.try_get("id")?, "observation.id")?,
            species_id: to_u64(
                row.try_get("species_id")?,
                "observation.species_id",
            )?,
            latitude: row.try_get("latitude")?,
            longitude: row.try_get("longitude")?,
            date: row.try_get("observation_date")?,
            count: row.try_get("count")?,
            is_verified: row.try_get("is_verified")?,
            source_method: row.try_get("source_method")?,
            kabupaten_id: to_u64(
                row.try_get("kabupaten_id")?,
                "observation.kabupaten_id",
            )?,
            kabupaten_name: row.try_get("kabupaten_name")?,
            province_name: row.try_get("province_name")?,
        });
    }

    Ok(observations)
}

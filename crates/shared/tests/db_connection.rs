use kalimantanbio_shared::db::{create_pool, fetch_observations_for_species, fetch_species_by_id};

#[tokio::test]
#[ignore = "requires DATABASE_URL"]
async fn test_database_connection() {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be configured");

    let pool = create_pool(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM repository_species")
        .fetch_one(&pool)
        .await
        .expect("Failed to query repository_species");

    assert_eq!(row.0, 10);

    println!("Database connected. Species count: {}", row.0);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL"]
async fn test_fetch_observations_for_species() {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be configured");

    let pool = create_pool(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    let row: (i64,) = sqlx::query_as("SELECT id FROM repository_species ORDER BY id LIMIT 1")
        .fetch_one(&pool)
        .await
        .expect("No species found");

    let species_id = u64::try_from(row.0).expect("Invalid species ID");

    let observations = fetch_observations_for_species(&pool, species_id)
        .await
        .expect("Failed to fetch observations");

    assert!(
        observations.is_empty(),
        "Expected no observations because the observation table is currently empty"
    );

    println!(
        "Observation query successful for species ID: {}",
        species_id
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL"]
async fn test_fetch_species_by_id_found() {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be configured");

    let pool = create_pool(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    let row: (i64,) = sqlx::query_as("SELECT id FROM repository_species ORDER BY id LIMIT 1")
        .fetch_one(&pool)
        .await
        .expect("No species found");

    let species_id = u64::try_from(row.0).expect("Invalid species ID");

    let species = fetch_species_by_id(&pool, species_id)
        .await
        .expect("Failed to fetch species");

    assert!(species.is_some());

    let species = species.unwrap();

    assert_eq!(species.id, species_id);

    println!(
        "Species found: {} (ID: {})",
        species.scientific_name, species.id
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL"]
async fn test_fetch_species_by_id_not_found() {
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be configured");

    let pool = create_pool(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    let species = fetch_species_by_id(&pool, i64::MAX as u64)
        .await
        .expect("Query should not fail");

    assert!(species.is_none());

    println!("Non-existent species correctly returned None");
}

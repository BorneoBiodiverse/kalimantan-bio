use super::*;

fn fixture_species() -> Vec<Species> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../shared/fixtures/species.json"
    );
    let raw = std::fs::read_to_string(path).expect("species fixture must be readable");
    serde_json::from_str(&raw).expect("species fixture must deserialize")
}

fn fixture_observations() -> Vec<Observation> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../shared/fixtures/observations.json"
    );
    let raw = std::fs::read_to_string(path).expect("observations fixture must be readable");
    serde_json::from_str(&raw).expect("observations fixture must deserialize")
}

#[test]
fn matrix_length_equals_species_count() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[1, 2, 3], &species).expect("ids exist");

    let matrix = build_attribute_matrix(&selected, &observations);

    assert_eq!(matrix.len(), 3);
    assert_eq!(matrix[0].species_id, 1);
    assert_eq!(matrix[1].species_id, 2);
    assert_eq!(matrix[2].species_id, 3);
}

#[test]
fn matrix_preserves_arbitrary_query_order() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[3, 1], &species).expect("ids exist");

    let matrix = build_attribute_matrix(&selected, &observations);

    assert_eq!(
        matrix.iter().map(|r| r.species_id).collect::<Vec<_>>(),
        vec![3, 1]
    );
}

#[test]
fn matrix_populates_row_fields_accurately() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[1], &species).expect("id 1 exists");

    let matrix = build_attribute_matrix(&selected, &observations);
    assert_eq!(matrix.len(), 1);

    let row = &matrix[0];
    assert_eq!(row.species_id, 1);
    assert_eq!(row.scientific_name, "Pongo pygmaeus");
    assert_eq!(row.common_name, "Orangutan Kalimantan");
    assert_eq!(row.species_type, "Endemic");
    assert_eq!(row.iucn, "CR");
    assert_eq!(row.cites, "Appendix I");
    assert_eq!(row.p106, "Dilindungi");
    assert!(row.is_verified);
    assert_eq!(row.kabupaten_list, vec!["Kotawaringin Barat", "Seruyan"]);
}

#[test]
fn matrix_species_with_zero_observations_has_empty_kabupaten_list() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[5], &species).expect("id 5 exists");

    let matrix = build_attribute_matrix(&selected, &observations);
    assert_eq!(matrix.len(), 1);
    assert!(matrix[0].kabupaten_list.is_empty());
}

#[test]
fn extract_attribute_values_known_columns() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[1, 2, 3], &species).expect("ids exist");
    let matrix = build_attribute_matrix(&selected, &observations);

    let iucn_col = extract_attribute_values(&matrix, "iucn");
    assert_eq!(iucn_col, vec!["CR", "EN", "CR"]);

    let type_col = extract_attribute_values(&matrix, "species_type");
    assert_eq!(type_col, vec!["Endemic", "Native", "Native"]);

    let names = extract_attribute_values(&matrix, "scientific_name");
    assert_eq!(
        names,
        vec!["Pongo pygmaeus", "Panthera tigris", "Pongo abelii"]
    );
}

#[test]
fn extract_attribute_values_case_insensitive_key() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[1], &species).expect("id 1 exists");
    let matrix = build_attribute_matrix(&selected, &observations);

    assert_eq!(extract_attribute_values(&matrix, "IUCN"), vec!["CR"]);
    assert_eq!(
        extract_attribute_values(&matrix, "Species_Type"),
        vec!["Endemic"]
    );
}

#[test]
fn extract_attribute_values_taxonomy_ranks() {
    let species = fixture_species();
    let observations = fixture_observations();
    // Species 1 (Pongo pygmaeus): Animalia > Chordata > Mammalia > Primates > Hominidae > Pongo
    // Species 2 (Panthera tigris): Animalia > Chordata > Mammalia > Carnivora > Felidae > Panthera
    // Species 3 (Pongo abelii): Animalia > Chordata > Mammalia > Primates > Hominidae > Pongo
    let selected = crate::fetch_species_by_ids(&[1, 2, 3], &species).expect("ids exist");
    let matrix = build_attribute_matrix(&selected, &observations);

    assert_eq!(
        extract_attribute_values(&matrix, "kingdom"),
        vec!["Animalia", "Animalia", "Animalia"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "phylum"),
        vec!["Chordata", "Chordata", "Chordata"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "phylum_division"),
        vec!["Chordata", "Chordata", "Chordata"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "class"),
        vec!["Mammalia", "Mammalia", "Mammalia"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "order"),
        vec!["Primates", "Carnivora", "Primates"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "family"),
        vec!["Hominidae", "Felidae", "Hominidae"]
    );
    assert_eq!(
        extract_attribute_values(&matrix, "genus"),
        vec!["Pongo", "Panthera", "Pongo"]
    );
}

#[test]
fn extract_attribute_values_unknown_key_returns_empty_without_panic() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(&[1, 2], &species).expect("ids exist");
    let matrix = build_attribute_matrix(&selected, &observations);

    let result = extract_attribute_values(&matrix, "unknown_field");
    assert!(result.is_empty());
}

#[test]
fn extract_attribute_values_on_empty_matrix() {
    let empty_matrix: Vec<SpeciesAttributeRow> = Vec::new();
    let result = extract_attribute_values(&empty_matrix, "iucn");
    assert!(result.is_empty());
}

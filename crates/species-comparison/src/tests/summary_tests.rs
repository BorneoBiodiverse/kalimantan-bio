use super::*;
use crate::attributes::{
    find_distinguishing_characteristics, find_shared_attributes, find_unique_attributes,
};
use crate::matrix::build_attribute_matrix;
use crate::scoring::calculate_all_pairs;
use crate::types::{ComparisonQuery, ScoringWeights};
use crate::validation::{build_observations_map, fetch_species_by_ids};
use kalimantanbio_shared::core::{Observation, Species};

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
fn summary_names_similarities_differences_and_top_score_in_order() {
    let row_a = SpeciesAttributeRow {
        species_id: 1,
        scientific_name: "Pongo pygmaeus".to_string(),
        common_name: "Bornean Orangutan".to_string(),
        taxonomy_path: "Animalia > Chordata > Mammalia > Primates > Hominidae > Pongo".to_string(),
        species_type: "Endemic".to_string(),
        iucn: "CR".to_string(),
        cites: "Appendix I".to_string(),
        p106: "Dilindungi".to_string(),
        observation_count: 5,
        kabupaten_list: vec!["Kotawaringin Barat".to_string()],
        is_verified: true,
    };
    let row_b = SpeciesAttributeRow {
        species_id: 3,
        scientific_name: "Pongo abelii".to_string(),
        common_name: "Sumatran Orangutan".to_string(),
        taxonomy_path: "Animalia > Chordata > Mammalia > Primates > Hominidae > Pongo".to_string(),
        species_type: "Native".to_string(),
        iucn: "CR".to_string(),
        cites: "Appendix I".to_string(),
        p106: "Dilindungi".to_string(),
        observation_count: 2,
        kabupaten_list: vec!["Kotawaringin Barat".to_string()],
        is_verified: true,
    };

    let matrix = vec![row_a, row_b];
    let shared = vec![
        "kingdom=Animalia".to_string(),
        "genus=Pongo".to_string(),
        "iucn=CR".to_string(),
    ];
    let unique = vec![
        "1:species_type=Endemic".to_string(),
        "3:species_type=Native".to_string(),
    ];
    let distinguishing = vec!["species_type: Endemic vs Native".to_string()];
    let scores = vec![SimilarityScore {
        species_a_id: 1,
        species_b_id: 3,
        taxonomy_score: 1.0,
        conservation_score: 1.0,
        type_score: 0.0,
        distribution_score: 1.0,
        total_score: 0.85,
    }];

    let summary = build_summary(&matrix, &shared, &unique, &distinguishing, &scores);

    // 1. Must start with similarities
    assert!(summary.starts_with("Persamaan utama: kingdom=Animalia, genus=Pongo, iucn=CR."));
    // 2. Must contain differences
    assert!(summary.contains("Perbedaan utama: species_type: Endemic vs Native."));
    // 3. Must end with top score
    assert!(summary.ends_with(
        "Pasangan paling mirip adalah Pongo pygmaeus (ID 1) dan Pongo abelii (ID 3) dengan skor kemiripan 0.85."
    ));
}

#[test]
fn summary_handles_empty_fields_gracefully() {
    let summary = build_summary(&[], &[], &[], &[], &[]);

    assert_eq!(
        summary,
        "Tidak ada atribut bersama yang identik antar spesies yang dibandingkan. Tidak ditemukan perbedaan atribut yang signifikan. Tidak ada skor pasangan yang dihitung."
    );
}

#[test]
fn summary_snapshot_on_fixture_species() {
    let species = fixture_species();
    let observations = fixture_observations();

    let ids = [1, 3];
    let selected = fetch_species_by_ids(&ids, &species).expect("both ids exist");
    let obs_map = build_observations_map(&selected, &observations);
    let matrix = build_attribute_matrix(&selected, &observations);
    let shared = find_shared_attributes(&matrix);
    let unique = find_unique_attributes(&matrix);
    let distinguishing = find_distinguishing_characteristics(&matrix);
    let weights = ScoringWeights::default();
    let scores = calculate_all_pairs(&selected, &obs_map, &weights);

    let result = ComparisonResult {
        query: ComparisonQuery {
            species_ids: ids.to_vec(),
        },
        attribute_matrix: matrix,
        shared_attributes: shared,
        unique_attributes: unique,
        distinguishing_characteristics: distinguishing,
        similarity_scores: scores,
        summary: String::new(),
    };

    let summary = generate_summary(&result);

    // Byte-stable snapshot assertion for species [1, 3] (Pongo pygmaeus & Pongo abelii)
    let expected_snapshot = "Persamaan utama: kingdom=Animalia, phylum=Chordata, class=Mammalia, order=Primates, family=Hominidae, genus=Pongo, iucn=CR, cites=Appendix I, p106=Dilindungi. Perbedaan utama: species_type: Endemic vs Native. Pasangan paling mirip adalah Pongo pygmaeus (ID 1) dan Pongo abelii (ID 3) dengan skor kemiripan 0.75.";

    assert_eq!(summary, expected_snapshot);
}

#[test]
fn summary_names_each_remaining_species_closest_match() {
    let row = |id: u64, name: &str| SpeciesAttributeRow {
        species_id: id,
        scientific_name: name.to_string(),
        common_name: String::new(),
        taxonomy_path: "Animalia > Chordata".to_string(),
        species_type: "Endemic".to_string(),
        iucn: "CR".to_string(),
        cites: "Appendix I".to_string(),
        p106: "Dilindungi".to_string(),
        observation_count: 1,
        kabupaten_list: Vec::new(),
        is_verified: true,
    };
    let matrix = vec![row(1, "Alpha"), row(2, "Beta"), row(3, "Gamma")];

    let pair = |a: u64, b: u64, total: f64| SimilarityScore {
        species_a_id: a,
        species_b_id: b,
        taxonomy_score: total,
        conservation_score: total,
        type_score: total,
        distribution_score: total,
        total_score: total,
    };
    let scores = vec![pair(1, 2, 0.40), pair(1, 3, 0.90), pair(2, 3, 0.60)];

    let summary = build_summary(&matrix, &[], &[], &[], &scores);

    assert!(summary.contains(
        "Pasangan paling mirip adalah Alpha (ID 1) dan Gamma (ID 3) dengan skor kemiripan 0.90."
    ));
    assert!(summary.ends_with(
        "Spesies 2 paling mirip dengan Beta (ID 2) dan Gamma (ID 3) dengan skor kemiripan 0.60."
    ));
}

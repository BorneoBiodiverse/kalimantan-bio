use super::*;
use crate::matrix::build_attribute_row;
use crate::validation::fetch_observations_for_species;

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
fn calculate_pair_similarity_delegates_to_scoring() {
    let species = fixture_species();
    let a = &species[0];
    let b = &species[1];
    let weights = ScoringWeights::default();
    let kab_a = HashSet::from([6201, 6202]);
    let kab_b = HashSet::from([6201]);

    let score = calculate_pair_similarity(a, b, &kab_a, &kab_b, &weights);
    assert_eq!(score.species_a_id, a.id);
    assert_eq!(score.species_b_id, b.id);
    assert!(score.total_score >= 0.0 && score.total_score <= 1.0);
}

#[test]
fn the_pongo_pair_shares_exactly_one_regency() {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = fetch_species_by_ids(&[1, 3], &species).expect("both ids exist");

    let map = build_observations_map(&selected, &observations);
    let overlap: HashSet<u64> = map[&1].intersection(&map[&3]).copied().collect();

    assert_eq!(
        overlap,
        HashSet::from([6201]),
        "the Jaccard dimension needs a partial overlap, not an identical set"
    );
}

#[test]
fn attribute_row_uses_shared_taxonomy_path_for_pongo() {
    let species = fixture_species();
    let observations = fixture_observations();

    let pongo = species
        .iter()
        .find(|s| s.id == 1)
        .expect("species 1 (Pongo pygmaeus) must exist");

    let pongo_observations = fetch_observations_for_species(pongo.id, &observations);
    let row = build_attribute_row(pongo, &pongo_observations);

    assert_eq!(
        row.taxonomy_path,
        "Animalia > Chordata > Mammalia > Primates > Hominidae > Pongo"
    );
}

#[test]
fn compare_species_full_pipeline_on_fixture_pair() {
    let species = fixture_species();
    let observations = fixture_observations();

    let query = ComparisonQuery {
        species_ids: vec![1, 3],
    };
    let result = compare_species(&query, &species, &observations).expect("comparison succeeds");

    assert_eq!(result.query.species_ids, vec![1, 3]);
    assert_eq!(result.attribute_matrix.len(), 2);
    assert_eq!(result.attribute_matrix[0].species_id, 1);
    assert_eq!(result.attribute_matrix[1].species_id, 3);
    assert_eq!(result.similarity_scores.len(), 1);
    assert!(result.similarity_scores[0].total_score >= 0.0);
    assert!(result.similarity_scores[0].total_score <= 1.0);
    assert!(!result.summary.is_empty());
}

#[test]
fn compare_species_rejects_unknown_species_id() {
    let species = fixture_species();
    let observations = fixture_observations();

    let query = ComparisonQuery {
        species_ids: vec![1, 999],
    };
    let err = compare_species(&query, &species, &observations).unwrap_err();
    assert!(matches!(err, ModuleError::SpeciesNotFound(999)));
}

#[test]
fn compare_species_rejects_too_few_species() {
    let species = fixture_species();
    let observations = fixture_observations();

    let query = ComparisonQuery {
        species_ids: vec![1],
    };
    let err = compare_species(&query, &species, &observations).unwrap_err();
    assert!(matches!(err, ModuleError::InvalidQuery(_)));
}

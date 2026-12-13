use super::*;
use crate::types::ModuleError;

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

fn observation_for(species_id: u64, kabupaten_id: u64) -> Observation {
    Observation {
        id: 0,
        species_id,
        latitude: 0.0,
        longitude: 0.0,
        date: String::from("2025-01-01"),
        count: 1,
        is_verified: true,
        source_method: String::from("test"),
        kabupaten_id,
        kabupaten_name: String::from("test regency"),
        province_name: String::from("test province"),
    }
}

#[test]
fn fewer_than_two_ids_is_too_few() {
    let one = ComparisonQuery {
        species_ids: vec![1],
    };
    assert_eq!(validate_query(&one), Err(QueryError::TooFewSpecies));
}

#[test]
fn duplicate_ids_are_rejected() {
    let dup = ComparisonQuery {
        species_ids: vec![1, 1],
    };
    assert_eq!(validate_query(&dup), Err(QueryError::DuplicateId));
}

#[test]
fn more_than_ten_ids_is_too_many() {
    let eleven = ComparisonQuery {
        species_ids: (1..=11).collect(),
    };
    assert_eq!(validate_query(&eleven), Err(QueryError::TooManySpecies));
}

#[test]
fn a_valid_query_passes() {
    let valid = ComparisonQuery {
        species_ids: vec![1, 2, 3],
    };
    assert_eq!(validate_query(&valid), Ok(()));
}

#[test]
fn query_errors_map_to_the_public_module_error() {
    let invalid = ComparisonQuery {
        species_ids: vec![1],
    };
    let err: ModuleError = validate_query(&invalid).unwrap_err().into();
    assert!(matches!(err, ModuleError::InvalidQuery(_)));
}

#[test]
fn all_requested_ids_are_resolved_in_query_order() {
    let species = fixture_species();
    let ids = vec![3, 1, 2];
    let found = fetch_species_by_ids(&ids, &species).expect("known ids must be found");
    let resolved_ids: Vec<u64> = found.iter().map(|s| s.id).collect();
    assert_eq!(resolved_ids, ids);
}

#[test]
fn a_missing_id_reports_the_exact_id() {
    let species = fixture_species();
    let ids = vec![1, 999_999];
    assert_eq!(
        fetch_species_by_ids(&ids, &species),
        Err(DataError::SpeciesNotFound(999_999))
    );
}

#[test]
fn a_species_without_observations_yields_an_empty_vec() {
    let observations = fixture_observations();
    let matched = fetch_observations_for_species(999_999, &observations);
    assert!(matched.is_empty());
}

#[test]
fn observations_are_filtered_to_the_requested_species() {
    let observations = vec![
        observation_for(1, 6201),
        observation_for(2, 6202),
        observation_for(1, 6203),
    ];
    let matched = fetch_observations_for_species(1, &observations);
    let regencies: Vec<u64> = matched.iter().map(|obs| obs.kabupaten_id).collect();
    assert_eq!(regencies, vec![6201, 6203]);
}

#[test]
fn data_errors_map_to_the_public_module_error() {
    let err: ModuleError = DataError::SpeciesNotFound(42).into();
    assert!(matches!(err, ModuleError::SpeciesNotFound(42)));
}

#[test]
fn repeated_regencies_collapse_into_one_entry() {
    let observations = [
        observation_for(1, 6201),
        observation_for(1, 6201),
        observation_for(1, 6202),
    ];
    let refs: Vec<&Observation> = observations.iter().collect();
    let regencies = build_kabupaten_set(&refs);
    assert_eq!(regencies, HashSet::from([6201, 6202]));
}

#[test]
fn no_observations_yields_an_empty_set() {
    let regencies = build_kabupaten_set(&[]);
    assert!(regencies.is_empty());
}

#[test]
fn fixture_species_map_to_their_regency_sets() {
    let species = fixture_species();
    let observations = fixture_observations();

    let query = ComparisonQuery {
        species_ids: vec![1, 2],
    };
    let selected = fetch_species_by_ids(&query.species_ids, &species).expect("ids 1 and 2 exist");

    let map = build_observations_map(&selected, &observations);

    assert_eq!(map.len(), 2);
    assert!(map.contains_key(&1));
    assert!(map.contains_key(&2));
    assert!(!map.get(&1).unwrap().is_empty());
    assert!(!map.get(&2).unwrap().is_empty());
}

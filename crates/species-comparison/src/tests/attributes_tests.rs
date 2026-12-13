use super::*;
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

fn test_matrix_for_ids(ids: &[u64]) -> Vec<SpeciesAttributeRow> {
    let species = fixture_species();
    let observations = fixture_observations();
    let selected = crate::fetch_species_by_ids(ids, &species).expect("test ids exist");
    crate::matrix::build_attribute_matrix(&selected, &observations)
}

#[test]
fn is_attribute_shared_empty_slice_returns_false() {
    let empty: Vec<String> = Vec::new();
    assert!(!is_attribute_shared(&empty));
}

#[test]
fn is_attribute_shared_empty_string_returns_false() {
    let values = vec![String::new(), String::new()];
    assert!(!is_attribute_shared(&values));
}

#[test]
fn is_attribute_shared_single_element_returns_true() {
    let values = vec!["Animalia".to_string()];
    assert!(is_attribute_shared(&values));
}

#[test]
fn is_attribute_shared_identical_values_returns_true() {
    let values = vec![
        "Chordata".to_string(),
        "Chordata".to_string(),
        "Chordata".to_string(),
    ];
    assert!(is_attribute_shared(&values));
}

#[test]
fn is_attribute_shared_differing_values_returns_false() {
    let values = vec!["Endemic".to_string(), "Native".to_string()];
    assert!(!is_attribute_shared(&values));
}

#[test]
fn find_shared_attributes_orangutan_pair() {
    // Species 1 (Pongo pygmaeus) & Species 3 (Pongo abelii) share:
    // kingdom=Animalia, phylum=Chordata, class=Mammalia, order=Primates,
    // family=Hominidae, genus=Pongo, iucn=CR, cites=Appendix I, p106=Dilindungi
    let matrix = test_matrix_for_ids(&[1, 3]);
    let shared = find_shared_attributes(&matrix);

    assert!(shared.contains(&"kingdom=Animalia".to_string()));
    assert!(shared.contains(&"phylum=Chordata".to_string()));
    assert!(shared.contains(&"class=Mammalia".to_string()));
    assert!(shared.contains(&"order=Primates".to_string()));
    assert!(shared.contains(&"family=Hominidae".to_string()));
    assert!(shared.contains(&"genus=Pongo".to_string()));
    assert!(shared.contains(&"iucn=CR".to_string()));
    assert!(shared.contains(&"cites=Appendix I".to_string()));
    assert!(shared.contains(&"p106=Dilindungi".to_string()));
    // Species type differs (Endemic vs Native), so it must NOT be shared
    assert!(!shared.iter().any(|s| s.starts_with("species_type=")));
}

#[test]
fn find_shared_attributes_empty_matrix() {
    let empty_matrix: Vec<SpeciesAttributeRow> = Vec::new();
    assert!(find_shared_attributes(&empty_matrix).is_empty());
}

#[test]
fn find_unique_attributes_identifies_singleton_values() {
    // Species 1 (Endemic) and Species 3 (Native): both have unique species_type values in this pair
    let matrix = test_matrix_for_ids(&[1, 3]);
    let unique = find_unique_attributes(&matrix);

    assert!(unique.contains(&"1:species_type=Endemic".to_string()));
    assert!(unique.contains(&"3:species_type=Native".to_string()));
    // Shared taxonomy (e.g. genus Pongo) must not appear in unique attributes
    assert!(!unique.iter().any(|u| u.contains("genus=")));
}

#[test]
fn find_unique_attributes_three_species_with_duplicate_and_unique() {
    // Species 1: Endemic, iucn CR
    // Species 2: Native, iucn EN
    // Species 3: Native, iucn CR
    // Here, Native is shared by 2 and 3 (frequency 2), while Endemic is unique to Species 1 (frequency 1)
    // For IUCN: CR is shared by 1 and 3 (frequency 2), while EN is unique to Species 2 (frequency 1)
    let matrix = test_matrix_for_ids(&[1, 2, 3]);
    let unique = find_unique_attributes(&matrix);

    assert!(unique.contains(&"1:species_type=Endemic".to_string()));
    assert!(!unique.contains(&"2:species_type=Native".to_string()));
    assert!(!unique.contains(&"3:species_type=Native".to_string()));
    assert!(unique.contains(&"2:iucn=EN".to_string()));
}

#[test]
fn find_unique_attributes_ignores_unknown_dash() {
    let mut row1 = test_matrix_for_ids(&[1]).remove(0);
    let mut row2 = test_matrix_for_ids(&[2]).remove(0);
    row1.cites = "-".to_string();
    row2.cites = "Appendix II".to_string();

    let matrix = vec![row1, row2];
    let unique = find_unique_attributes(&matrix);

    // "-" must not be reported as a unique attribute
    assert!(!unique.iter().any(|u| u.ends_with("=-")));
    assert!(unique.contains(&"2:cites=Appendix II".to_string()));
}

#[test]
fn find_distinguishing_characteristics_prioritizes_iucn_and_species_type() {
    // Species 1 (Pongo pygmaeus: CR, Endemic, Carnivora/Primates differ from Panthera tigris)
    // Species 2 (Panthera tigris: EN, Native)
    let matrix = test_matrix_for_ids(&[1, 2]);
    let diffs = find_distinguishing_characteristics(&matrix);

    assert!(!diffs.is_empty());
    // iucn must be first (priority 10)
    assert_eq!(diffs[0], "iucn: CR vs EN");
    // species_type must be second (priority 9)
    assert_eq!(diffs[1], "species_type: Endemic vs Native");
    // Order differences follow
    assert!(diffs.contains(&"order: Primates vs Carnivora".to_string()));
    assert!(diffs.contains(&"family: Hominidae vs Felidae".to_string()));
    assert!(diffs.contains(&"genus: Pongo vs Panthera".to_string()));
    // Shared kingdom (Animalia) must NOT appear in distinguishing characteristics
    assert!(!diffs.iter().any(|d| d.starts_with("kingdom:")));
}

#[test]
fn find_distinguishing_characteristics_single_or_empty_row_returns_empty() {
    let matrix = test_matrix_for_ids(&[1]);
    assert!(find_distinguishing_characteristics(&matrix).is_empty());

    let empty: Vec<SpeciesAttributeRow> = Vec::new();
    assert!(find_distinguishing_characteristics(&empty).is_empty());
}

//! Integration tests for Module 1 (Intelligent Species Search).
//!
//! Uses pure in-memory [`common::SpeciesBuilder`] fixtures with no JSON
//! database files and zero imperative loops or mutable bindings.

mod common;

use common::{sample_dataset, SpeciesBuilder};

#[test]
fn test_structured_queries_return_positive_scores() {
    let all_species = sample_dataset();

    [
        "mamalia",
        "tumbuhan",
        "endemik",
        "terverifikasi",
        "cites:appendix-i",
        "mamalia kritis dilindungi",
    ]
    .into_iter()
    .for_each(|query| {
        let results = species_search::search(query, &all_species);
        assert!(!results.is_empty(), "query '{query}' harus menghasilkan");
        results.iter().for_each(|(species, score)| {
            assert!(
                *score > 0.0 && *score <= 1.0,
                "query '{query}': skor {} tidak valid untuk {}",
                score,
                species.scientific_name
            );
        });
    });
}

#[test]
fn test_scores_are_sorted_descending() {
    let all_species = sample_dataset();

    ["orangutan", "ape", "borneo", "mamalia kritis"]
        .into_iter()
        .for_each(|query| {
            let results = species_search::search(query, &all_species);
            assert!(
                results.windows(2).all(|pair| pair[0].1 >= pair[1].1),
                "query '{query}' harus terurut menurun"
            );
        });
}

#[test]
fn test_punctuation_does_not_change_results() {
    let all_species = sample_dataset();

    let plain: Vec<_> = species_search::search("mamalia kritis", &all_species)
        .into_iter()
        .map(|(s, _)| s.scientific_name.clone())
        .collect();
    let punctuated: Vec<_> = species_search::search("mamalia, kritis!", &all_species)
        .into_iter()
        .map(|(s, _)| s.scientific_name.clone())
        .collect();

    assert_eq!(plain, punctuated);
    assert_eq!(plain.len(), 2, "hanya mamalia berstatus CR");
}

#[test]
fn test_filter_by_kingdom_and_species_type() {
    let all_species = sample_dataset();

    let plants = species_search::search("tumbuhan", &all_species);
    assert_eq!(plants.len(), 1);
    assert_eq!(plants[0].0.scientific_name, "Rafflesia arnoldii");

    let endemic = species_search::search("endemik", &all_species);
    assert_eq!(endemic.len(), 2);
    assert!(endemic.iter().all(|(s, _)| s.species_type == "Endemic"));
}

#[test]
fn test_filter_by_cites_and_protection() {
    let all_species = sample_dataset();

    let cites_i = species_search::search("cites:appendix-i", &all_species);
    assert_eq!(cites_i.len(), 4);
    assert!(cites_i.iter().all(|(s, _)| s.cites == "Appendix I"));

    let protected = species_search::search("p106:dilindungi", &all_species);
    assert_eq!(protected.len(), 5);

    let unprotected = species_search::search("tidak dilindungi", &all_species);
    assert!(unprotected.is_empty());
}

#[test]
fn test_db_synced_bebas_not_listed_and_invasive_values() {
    let dataset: Vec<_> = sample_dataset()
        .into_iter()
        .chain(std::iter::once(
            SpeciesBuilder::new(99, "Acacia mangium")
                .common_name("Akasia")
                .description("Fast-growing invasive tree.")
                .species_type("Invasive")
                .iucn("LC")
                .cites("Not Listed")
                .p106("Bebas")
                .verified(true)
                .taxonomy(
                    2,
                    "Plantae",
                    11,
                    "Magnoliophyta",
                    12,
                    "Magnoliopsida",
                    20,
                    "Fabales",
                    21,
                    "Fabaceae",
                    22,
                    "Acacia",
                )
                .build(),
        ))
        .collect();

    let bebas = species_search::search("tidak dilindungi", &dataset);
    assert_eq!(bebas.len(), 1);
    assert_eq!(bebas[0].0.scientific_name, "Acacia mangium");

    let not_listed = species_search::search("cites:not-listed", &dataset);
    assert_eq!(not_listed.len(), 1);
    assert_eq!(not_listed[0].0.scientific_name, "Acacia mangium");

    let invasive = species_search::search("type:invasif", &dataset);
    assert_eq!(invasive.len(), 1);
    assert_eq!(invasive[0].0.scientific_name, "Acacia mangium");
}

#[test]
fn test_filter_by_verification_flag() {
    let all_species = sample_dataset();

    assert_eq!(
        species_search::search("terverifikasi", &all_species).len(),
        5
    );
    assert!(species_search::search("verified:false", &all_species).is_empty());
}

#[test]
fn test_search_by_common_name_orangutan() {
    let all_species = sample_dataset();
    let results = species_search::search("orangutan", &all_species);

    assert!(
        !results.is_empty(),
        "Pencarian 'orangutan' harus mengembalikan hasil"
    );

    let (top_species, score) = &results[0];
    assert_eq!(top_species.common_name, "Orangutan Kalimantan");
    assert!(*score > 0.0, "Skor relevansi harus lebih besar dari 0");
}

#[test]
fn test_search_by_iucn_conservation_status() {
    let all_species = sample_dataset();
    let results = species_search::search("iucn:CR", &all_species);

    assert!(!results.is_empty(), "Harus ada spesies dengan status CR");
    results.into_iter().for_each(|(species, _)| {
        assert_eq!(species.iucn, "CR", "Semua hasil harus berstatus CR");
    });
}

#[test]
fn test_search_unknown_keyword_returns_empty() {
    let all_species = sample_dataset();
    let results = species_search::search("hewan_tidak_ada_xyz_123", &all_species);

    assert!(
        results.is_empty(),
        "Kata kunci tidak dikenal harus mengembalikan hasil kosong"
    );
}

#[test]
fn test_recommend_related_queries() {
    let all_species = sample_dataset();
    let suggestions = species_search::recommend_related_queries("orangutan", &all_species);

    assert!(
        !suggestions.is_empty(),
        "Harus menghasilkan minimal satu saran query"
    );
}

#[test]
fn test_normal_matching_query_completes_without_panic() {
    let all_species = sample_dataset();

    let results = species_search::search("orangutan kalimantan", &all_species);

    assert!(
        !results.is_empty(),
        "Pencarian query normal harus berhasil menemukan spesies"
    );

    results.iter().for_each(|(species, score)| {
        assert!(
            *score > 0.0 && *score <= 1.0,
            "Skor relevansi untuk {} harus valid, didapat: {}",
            species.common_name,
            score
        );
    });

    assert!(
        results.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "Hasil harus terurut descending berdasarkan skor relevansi"
    );
}

#[test]
fn test_typo_query_matches_close_scientific_name() {
    let all_species = sample_dataset();

    let results = species_search::search("orangutn", &all_species);

    assert!(
        !results.is_empty(),
        "Typo 'orangutn' harus tetap menemukan Orangutan"
    );
    assert_eq!(
        results[0].0.scientific_name, "Pongo pygmaeus",
        "Hasil teratas untuk typo 'orangutn' harus Pongo pygmaeus"
    );
    assert!(
        results.iter().all(|(_, score)| *score > 0.0),
        "Setiap hasil typo harus punya skor positif"
    );
}

#[test]
fn test_typo_query_matches_common_name() {
    let all_species = sample_dataset();

    let results = species_search::search("tigr", &all_species);

    assert_eq!(
        results.first().map(|(species, _)| species.scientific_name.as_str()),
        Some("Panthera tigris"),
        "Typo 'tigr' harus menemukan Panthera tigris via nama umum 'Tiger'"
    );
}

#[test]
fn test_exact_match_ranks_above_typo_match() {
    let all_species = sample_dataset();

    let exact = species_search::search("orangutan", &all_species);
    let typo = species_search::search("orangutn", &all_species);

    assert!(
        exact[0].1 > typo[0].1,
        "Exact match ({}) harus lebih tinggi dari typo match ({})",
        exact[0].1,
        typo[0].1
    );
}

#[test]
fn test_short_tokens_are_not_fuzzy_matched() {
    let all_species = sample_dataset();

    let results = species_search::search("tgr", &all_species);

    assert!(
        results.is_empty(),
        "Token < 4 huruf tidak boleh ikut toleransi typo"
    );
}

//! Fixture sintetis untuk unit test Modul 2 (data fiktif, §15).
//!
//! Semua nama dan atribut pada modul ini sengaja dibuat-buat dan hanya
//! dipakai untuk memverifikasi aturan scoring, bukan data biologis nyata.

#![allow(dead_code)]

use std::collections::HashSet;

use kalimantanbio_shared::core::{Species, Taxonomy};

use crate::types::{
    AssertionStatus, Direction, EvidenceBasis, InteractionAssertion, InteractionConfidence,
    InteractionEvidence, InteractionSnapshot, InteractionStrength, InteractionType, ScoreWeights,
};

/// Mengubah daftar label menjadi himpunan label yang telah dinormalisasi.
pub(crate) fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// Membuat taksonomi sintetis dengan label orde, famili, dan genus.
pub(crate) fn taxonomy(order: &str, family: &str, genus: &str) -> Taxonomy {
    Taxonomy {
        kingdom: "kingdom-a".to_string(),
        kingdom_id: 1,
        phylum_division: "phylum-a".to_string(),
        phylum_division_id: 2,
        class: "class-a".to_string(),
        class_id: 3,
        order: order.to_string(),
        order_id: 4,
        family: family.to_string(),
        family_id: 5,
        genus: genus.to_string(),
        genus_id: 6,
    }
}

/// Membuat record [`Species`] sintetis dengan atribut bukti yang diberikan.
pub(crate) fn species(
    id: u64,
    scientific_name: &str,
    order: &str,
    family: &str,
    genus: &str,
    habitats: &[&str],
    characteristics: &[&str],
) -> Species {
    Species {
        id,
        scientific_name: scientific_name.to_string(),
        common_name: format!("common {id}"),
        description: String::new(),
        species_type: "native".to_string(),
        iucn: "-".to_string(),
        cites: "-".to_string(),
        p106: "-".to_string(),
        is_verified: true,
        image_url: None,
        taxonomy: taxonomy(order, family, genus),
        habitats: set(habitats),
        characteristics: set(characteristics),
        observation_count: 0,
        recorded_individuals_total: 0,
        latest_observation_year: None,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
    }
}

/// Bobot scoring default §5: taksonomi `0.50`, habitat `0.30`, karakteristik `0.20`.
pub(crate) fn default_weights() -> ScoreWeights {
    ScoreWeights::default()
}

/// Skenario 1 §15: empat spesies dengan data lengkap pada semua dimensi.
///
/// Urutan: `sp-a` (pusat), `sp-b`, `sp-c`, `sp-d`.
pub(crate) fn scenario_one() -> Vec<Species> {
    vec![
        species(
            1,
            "Species Alpha",
            "order-a",
            "family-a",
            "genus-a",
            &["wetland", "lowland"],
            &["woody", "evergreen"],
        ),
        species(
            2,
            "Species Beta",
            "order-a",
            "family-a",
            "genus-a",
            &["wetland"],
            &["woody", "evergreen"],
        ),
        species(
            3,
            "Species Gamma",
            "order-a",
            "family-a",
            "genus-b",
            &["lowland"],
            &["woody"],
        ),
        species(
            4,
            "Species Delta",
            "order-b",
            "family-b",
            "genus-c",
            &["montane"],
            &["herbaceous"],
        ),
    ]
}

/// Skenario 2 §15: taksonomi lengkap tetapi habitat/karakteristik kosong.
///
/// Urutan: `sp-a` (pusat), `sp-e`, `sp-f` (semua taksonomi kosong).
pub(crate) fn scenario_two() -> Vec<Species> {
    vec![
        species(
            1,
            "Species Alpha",
            "order-a",
            "family-a",
            "genus-a",
            &["wetland"],
            &["woody"],
        ),
        species(
            5,
            "Species Epsilon",
            "order-a",
            "family-a",
            "genus-a",
            &[],
            &[],
        ),
        species(6, "Species Zeta", "", "", "", &[], &[]),
    ]
}

/// Interaction vocabulary used by the synthetic interaction scenario.
pub(crate) fn interaction_types() -> Vec<InteractionType> {
    vec![
        InteractionType {
            id: 1,
            code: "eats".to_string(),
            label: "Eats".to_string(),
            default_direction: Direction::Directed,
            description: None,
            is_active: true,
            sort_order: 1,
        },
        InteractionType {
            id: 2,
            code: "mutualist".to_string(),
            label: "Mutualist".to_string(),
            default_direction: Direction::Undirected,
            description: None,
            is_active: true,
            sort_order: 2,
        },
        InteractionType {
            id: 3,
            code: "competes_with".to_string(),
            label: "Competes with".to_string(),
            default_direction: Direction::Undirected,
            description: None,
            is_active: true,
            sort_order: 3,
        },
        InteractionType {
            id: 4,
            code: "pollinates".to_string(),
            label: "Pollinates".to_string(),
            default_direction: Direction::Directed,
            description: None,
            is_active: false,
            sort_order: 4,
        },
    ]
}

fn interaction_evidence(
    basis: EvidenceBasis,
    locality: &str,
    strength: Option<f64>,
) -> InteractionEvidence {
    InteractionEvidence {
        basis,
        source: Some(format!("synthetic:record:{locality}")),
        locality: Some(locality.to_string()),
        observed_at: None,
        strength: strength.map(|value| InteractionStrength {
            value: Some(value),
            unit: Some("count".to_string()),
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn interaction_assertion(
    id: u64,
    subject: u64,
    object: u64,
    type_id: i64,
    direction: Direction,
    basis: EvidenceBasis,
    confidence: InteractionConfidence,
    locality: &str,
    strength: Option<f64>,
    status: AssertionStatus,
) -> InteractionAssertion {
    InteractionAssertion {
        id,
        subject_id: subject,
        object_id: object,
        interaction_type_id: type_id,
        direction,
        evidence: interaction_evidence(basis, locality, strength),
        confidence,
        status,
    }
}

/// Synthetic interaction scenario: three species, one retracted assertion,
/// one disputed assertion, and center 1 appearing as both subject and object.
pub(crate) fn interaction_scenario() -> InteractionSnapshot {
    InteractionSnapshot {
        species: vec![
            species(
                1,
                "Species Alpha",
                "order-a",
                "family-a",
                "genus-a",
                &["wetland"],
                &["woody"],
            ),
            species(
                2,
                "Species Beta",
                "order-a",
                "family-a",
                "genus-a",
                &["wetland"],
                &["woody"],
            ),
            species(
                3,
                "Species Gamma",
                "order-b",
                "family-b",
                "genus-b",
                &["montane"],
                &["herbaceous"],
            ),
        ],
        assertions: vec![
            interaction_assertion(
                10,
                1,
                2,
                1,
                Direction::Directed,
                EvidenceBasis::Literature,
                InteractionConfidence::High,
                "Gunung Palung",
                Some(5.0),
                AssertionStatus::Active,
            ),
            interaction_assertion(
                11,
                3,
                1,
                1,
                Direction::Directed,
                EvidenceBasis::PreservedSpecimen,
                InteractionConfidence::Medium,
                "Danum Valley",
                None,
                AssertionStatus::Active,
            ),
            interaction_assertion(
                12,
                1,
                3,
                2,
                Direction::Undirected,
                EvidenceBasis::HumanObservation,
                InteractionConfidence::Low,
                "Danum Valley",
                None,
                AssertionStatus::Active,
            ),
            interaction_assertion(
                13,
                2,
                1,
                1,
                Direction::Directed,
                EvidenceBasis::Literature,
                InteractionConfidence::High,
                "Gunung Palung",
                None,
                AssertionStatus::Retracted,
            ),
            interaction_assertion(
                14,
                1,
                2,
                3,
                Direction::Undirected,
                EvidenceBasis::MachineObservation,
                InteractionConfidence::Medium,
                "Gunung Palung",
                Some(2.0),
                AssertionStatus::Disputed,
            ),
        ],
        interaction_types: interaction_types(),
    }
}

//! Discovery, ranking, and explanation of related species.
//!
//! Provides pure functions to:
//! - Filter candidate species from the dataset (`candidate_species`).
//! - Generate deterministic templated explanations for relationship evidence (`explain_relationship`).
//! - Score and explain all candidate peers against the center species (`score_candidates`).
//! - Filter, sort, and truncate related species recommendations (`rank_related`).

use kalimantanbio_shared::core::Species;

use crate::evidence::collect_evidence;
use crate::scoring::score_evidence;
use crate::types::{
    AttributeEvidence, AttributeKind, RelatedSpecies, RelationshipQuery, RelationshipScore,
    ScoreWeights, SpeciesId,
};

/// Floating-point comparison tolerance for score thresholds and equality.
const FLOAT_TOLERANCE: f64 = 1e-9;

/// Mengambil semua kandidat spesies dari dataset selain spesies pusat.
///
/// Mengevaluasi seluruh kandidat untuk mempermudah verifikasi dan determinisme.
pub(crate) fn candidate_species(all: &[Species], center_id: SpeciesId) -> Vec<&Species> {
    all.iter().filter(|s| s.id != center_id).collect()
}

/// Menghasilkan penjelasan berbasis template untuk setiap dimensi bukti.
///
/// Penjelasan menggambarkan kesamaan pada tingkat taksonomi/nilai bersama,
/// kontribusi berbobot, dan keterbatasan data atribut.
///
/// Penjelasan dihasilkan deterministik dalam urutan kanonik:
/// taksonomi, habitat, lalu karakteristik.
pub(crate) fn explain_relationship(
    score: &RelationshipScore,
    weights: &ScoreWeights,
) -> Vec<String> {
    score
        .evidence
        .iter()
        .map(|ev| format_dimension_explanation(ev, weights))
        .collect()
}

/// Memformat string penjelasan untuk satu dimensi bukti.
fn format_dimension_explanation(evidence: &AttributeEvidence, weights: &ScoreWeights) -> String {
    match evidence.attribute {
        AttributeKind::Taxonomy => {
            let weight = weights.taxonomy;
            match evidence.similarity {
                Some(sim) if sim > FLOAT_TOLERANCE => {
                    let contrib = sim * weight;

                    let match_desc = if let Some(genus) = find_prefix_value(&evidence.shared_values, "genus:") {
                        format!("Memiliki genus yang sama: {genus}")
                    } else if let Some(family) = find_prefix_value(&evidence.shared_values, "family:") {
                        format!("Memiliki famili yang sama: {family}")
                    } else if let Some(order) = find_prefix_value(&evidence.shared_values, "order:") {
                        format!("Memiliki ordo yang sama: {order}")
                    } else {
                        "Memiliki kesamaan taksonomi".to_string()
                    };

                    format!("{match_desc}. Kontribusi taksonomi {contrib:.2}.")
                }
                Some(_) => {
                    "Taksonomi berbeda pada tingkat yang dapat dibandingkan; kontribusi taksonomi 0.00.".to_string()
                }
                None => {
                    "Data taksonomi belum tersedia pada salah satu atau kedua spesies; dimensi taksonomi tidak menambah skor.".to_string()
                }
            }
        }
        AttributeKind::Habitat => {
            format_set_explanation("habitat", evidence, weights.habitat)
        }
        AttributeKind::Characteristic => {
            format_set_explanation("karakteristik", evidence, weights.characteristic)
        }
    }
}

/// Memformat penjelasan untuk dimensi bukti yang dibandingkan sebagai himpunan nilai.
fn format_set_explanation(label: &str, evidence: &AttributeEvidence, weight: f64) -> String {
    match evidence.similarity {
        Some(sim) if sim > FLOAT_TOLERANCE => {
            let contrib = sim * weight;
            let list = evidence.shared_values.join(", ");

            format!("Memiliki {label} yang sama: {list}. Kontribusi {label} {contrib:.2}.")
        }
        Some(_) => format!("Tidak ada {label} bersama; kontribusi {label} 0.00."),
        None => format!(
            "Data {label} belum tersedia pada salah satu atau kedua spesies; dimensi {label} tidak menambah skor."
        ),
    }
}

/// Mencari nilai atribut dari shared values taksonomi dengan prefix tertentu (misal `"genus:"`).
fn find_prefix_value<'a>(values: &'a [String], prefix: &str) -> Option<&'a str> {
    values
        .iter()
        .find(|v| v.starts_with(prefix))
        .map(|v| &v[prefix.len()..])
}

/// Menghitung tingkat afinitas taksonomi ("genus", "family", "order", atau None).
pub(crate) fn compute_taxonomic_affinity(evidence: &[AttributeEvidence]) -> Option<String> {
    let tax_ev = evidence
        .iter()
        .find(|ev| ev.attribute == AttributeKind::Taxonomy)?;

    let sim = tax_ev.similarity?;
    if sim >= 1.0 - FLOAT_TOLERANCE {
        Some("genus".to_string())
    } else if sim >= 0.6 - FLOAT_TOLERANCE {
        Some("family".to_string())
    } else if sim >= 0.3 - FLOAT_TOLERANCE {
        Some("order".to_string())
    } else {
        None
    }
}

/// Menentukan apakah kandidat berbagi kingdom dengan spesies pusat
/// (mis. Animalia tidak dapat berhubungan dengan Plantae).
///
/// Kedua label dianggap cocok bila salah satu kosong, sehingga data kingdom
/// yang tidak tersedia tidak menyaring kandidat apa pun.
fn shares_kingdom(center: &Species, candidate: &Species) -> bool {
    let center_k = center.taxonomy.kingdom.trim();
    let candidate_k = candidate.taxonomy.kingdom.trim();
    center_k.is_empty()
        || candidate_k.is_empty()
        || center_k.eq_ignore_ascii_case(candidate_k)
}

/// Mengomposisikan ekstraksi bukti, perhitungan skor, dan pembentukan penjelasan
/// untuk setiap kandidat spesies terhadap spesies pusat.
pub(crate) fn score_candidates(
    center: &Species,
    candidates: &[&Species],
    weights: &ScoreWeights,
) -> Vec<RelatedSpecies> {
    candidates
        .iter()
        .filter(|candidate| shares_kingdom(center, candidate))
        .map(|candidate| {
            let evidence = collect_evidence(center, candidate);
            let score = score_evidence(&evidence, weights);
            let explanations = explain_relationship(&score, weights);
            let taxonomic_affinity = compute_taxonomic_affinity(&evidence);

            RelatedSpecies {
                species: (*candidate).clone(),
                score,
                explanations,
                taxonomic_affinity,
            }
        })
        .collect()
}

/// Menyaring, mengurutkan, dan membatasi rekomendasi spesies terkait sesuai kueri.
///
/// Urutan aturan (§6):
/// 1. Simpan kandidat dengan `total > 0.0` dan `total >= min_score`.
/// 2. Jika `required_basis` terisi, simpan hanya kandidat dengan similarity `Some(value)` dan `value > 0.0` pada dimensi tersebut.
/// 3. Untuk kueri umum atau `required_basis=taxonomy`, urutkan berdasarkan tier afinitas taksonomi terlebih dahulu
///    (`genus` -> `family` -> `order` -> lainnya), kemudian skor total menurun, lalu ID spesies menaik.
///    Untuk `required_basis=habitat` atau `characteristic`, urutkan langsung berdasarkan skor total menurun lalu ID spesies menaik.
/// 4. Ambil maksimal `limit` kandidat setelah seluruh filter diterapkan.
///
/// Seluruh tahap memakai pipeline iterator dan pengurutan fungsional murni
/// tanpa variabel mutable maupun loop imperatif.
pub(crate) fn rank_related(
    items: Vec<RelatedSpecies>,
    query: &RelationshipQuery,
) -> Vec<RelatedSpecies> {
    let filtered: Vec<RelatedSpecies> = items
        .into_iter()
        .filter(|item| meets_score_threshold(item, query.min_score))
        .filter(|item| matches_required_basis(item, query.required_basis))
        .collect();

    let prioritize_taxonomy = matches!(query.required_basis, None | Some(AttributeKind::Taxonomy));

    sort_related(&filtered, prioritize_taxonomy)
        .into_iter()
        .take(query.limit)
        .collect()
}

/// Memeriksa aturan 1: skor total di atas nol dan memenuhi ambang minimal,
/// dengan toleransi [`FLOAT_TOLERANCE`] pada batas bawah.
fn meets_score_threshold(item: &RelatedSpecies, min_score: f64) -> bool {
    item.score.total > FLOAT_TOLERANCE
        && item.score.total >= (min_score - FLOAT_TOLERANCE)
}

/// Memeriksa aturan 2: dimensi wajib harus memiliki similarity yang tersedia
/// dan lebih besar dari [`FLOAT_TOLERANCE`].
///
/// Tanpa `required_basis`, seluruh kandidat lolos.
fn matches_required_basis(item: &RelatedSpecies, required_basis: Option<AttributeKind>) -> bool {
    match required_basis {
        None => true,
        Some(required) => item
            .score
            .evidence
            .iter()
            .find(|evidence| evidence.attribute == required)
            .and_then(|evidence| evidence.similarity)
            .is_some_and(|similarity| similarity > FLOAT_TOLERANCE),
    }
}

/// Menentukan tier afinitas taksonomi untuk aturan pengurutan:
/// `1` genus, `2` famili, `3` orde, `4` untuk afinitas lain atau tidak ada.
fn taxonomic_tier(item: &RelatedSpecies) -> u8 {
    match item.taxonomic_affinity.as_deref() {
        Some("genus") => 1,
        Some("family") => 2,
        Some("order") => 3,
        _ => 4,
    }
}

/// Membandingkan dua kandidat dengan aturan §6: tier taksonomi (bila
/// diprioritaskan), lalu skor total menurun dengan toleransi
/// [`FLOAT_TOLERANCE`], lalu ID spesies menaik.
fn compare_related(
    a: &RelatedSpecies,
    b: &RelatedSpecies,
    prioritize_taxonomy: bool,
) -> std::cmp::Ordering {
    if prioritize_taxonomy {
        let tier_cmp = taxonomic_tier(a).cmp(&taxonomic_tier(b));
        if tier_cmp != std::cmp::Ordering::Equal {
            return tier_cmp;
        }
    }

    if (b.score.total - a.score.total).abs() < FLOAT_TOLERANCE {
        a.species.id.cmp(&b.species.id)
    } else {
        b.score.total.total_cmp(&a.score.total)
    }
}

/// Mengurutkan kandidat yang lolos filter secara fungsional murni dengan
/// partisi rekursif berpusat pada pivot tengah.
///
/// Pengurutan dijalankan sebelum pemotongan `query.limit`, dan pivot tengah
/// menjaga pembagian tetap seimbang pada input terurut maupun terbalik sehingga
/// kedalaman rekursi tetap wajar untuk skala dataset biodiversitas.
///
/// Karena [`compare_related`] membandingkan skor dengan tie-break `species.id`
/// yang unik, urutan hasilnya deterministik dan identik dengan pengurutan
/// berbasis aturan yang sama.
fn sort_related(items: &[RelatedSpecies], prioritize_taxonomy: bool) -> Vec<RelatedSpecies> {
    if items.len() <= 1 {
        return items.to_vec();
    }

    let pivot_index = items.len() / 2;
    let pivot = &items[pivot_index];
    let (before, after): (Vec<RelatedSpecies>, Vec<RelatedSpecies>) = items
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != pivot_index)
        .map(|(_, item)| item.clone())
        .partition(|item| {
            compare_related(item, pivot, prioritize_taxonomy) == std::cmp::Ordering::Less
        });

    sort_related(&before, prioritize_taxonomy)
        .into_iter()
        .chain(std::iter::once(pivot.clone()))
        .chain(sort_related(&after, prioritize_taxonomy))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{default_weights, scenario_one, scenario_two};

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < FLOAT_TOLERANCE,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn candidate_species_excludes_center() {
        let species = scenario_one();
        let center_id = species[0].id;

        let candidates = candidate_species(&species, center_id);

        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().all(|c| c.id != center_id));
        assert_eq!(candidates[0].id, 2);
        assert_eq!(candidates[1].id, 3);
        assert_eq!(candidates[2].id, 4);
    }

    #[test]
    fn candidate_species_empty_when_only_center() {
        let species = scenario_one();
        let single = &species[0..1];
        let center_id = single[0].id;

        let candidates = candidate_species(single, center_id);

        assert!(candidates.is_empty());
    }

    #[test]
    fn score_candidates_scenario_one() {
        let species = scenario_one();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();

        let scored = score_candidates(center, &candidates, &weights);

        assert_eq!(scored.len(), 3);

        // sp-b: genus 1.0 (0.50), habitat wetland 0.5 (0.15), char woody+evergreen 1.0 (0.20) -> total 0.85
        assert_eq!(scored[0].species.id, 2);
        assert_close(scored[0].score.total, 0.85);
        assert_eq!(scored[0].explanations.len(), 3);
        assert!(scored[0].explanations[0].contains("Memiliki genus yang sama: genus-a"));
        assert!(scored[0].explanations[0].contains("0.50"));
        assert!(scored[0].explanations[1].contains("Memiliki habitat yang sama: wetland"));
        assert!(scored[0].explanations[1].contains("0.15"));
        assert!(scored[0].explanations[2]
            .contains("Memiliki karakteristik yang sama: evergreen, woody"));
        assert!(scored[0].explanations[2].contains("0.20"));

        // sp-c: family 0.6 (0.30), habitat lowland 0.5 (0.15), char woody 0.5 (0.10) -> total 0.55
        assert_eq!(scored[1].species.id, 3);
        assert_close(scored[1].score.total, 0.55);
        assert!(scored[1].explanations[0].contains("Memiliki famili yang sama: family-a"));
        assert!(scored[1].explanations[0].contains("0.30"));

        // sp-d: no matches -> total 0.0
        assert_eq!(scored[2].species.id, 4);
        assert_close(scored[2].score.total, 0.0);
        assert!(scored[2].explanations[0].contains("Taksonomi berbeda"));
        assert!(scored[2].explanations[1].contains("Tidak ada habitat bersama"));
        assert!(scored[2].explanations[2].contains("Tidak ada karakteristik bersama"));
    }

    #[test]
    fn score_candidates_scenario_two_missing_data_explanations() {
        let species = scenario_two();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();

        let scored = score_candidates(center, &candidates, &weights);

        assert_eq!(scored.len(), 2);

        // sp-e: genus sama (0.50), habitat dan char kosong (None)
        assert_eq!(scored[0].species.id, 5);
        assert_close(scored[0].score.total, 0.50);
        assert_close(scored[0].score.coverage, 0.50);
        assert!(scored[0].explanations[0].contains("Memiliki genus yang sama: genus-a"));
        assert!(scored[0].explanations[1].contains("Data habitat belum tersedia"));
        assert!(scored[0].explanations[2].contains("Data karakteristik belum tersedia"));

        // sp-f: semua data taksonomi dan atribut kosong
        assert_eq!(scored[1].species.id, 6);
        assert_close(scored[1].score.total, 0.0);
        assert_close(scored[1].score.coverage, 0.0);
        assert!(scored[1].explanations[0].contains("Data taksonomi belum tersedia"));
    }

    #[test]
    fn rank_related_scenario_one_ranking() {
        let species = scenario_one();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();
        let scored = score_candidates(center, &candidates, &weights);

        let query = RelationshipQuery {
            species_id: center.id,
            min_score: 0.20,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);

        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].species.id, 2);
        assert_close(ranked[0].score.total, 0.85);
        assert_eq!(ranked[1].species.id, 3);
        assert_close(ranked[1].score.total, 0.55);
    }

    #[test]
    fn rank_related_min_score_cutoff() {
        let species = scenario_one();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();
        let scored = score_candidates(center, &candidates, &weights);

        let query = RelationshipQuery {
            species_id: center.id,
            min_score: 0.60,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);

        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].species.id, 2);
    }

    #[test]
    fn rank_related_zero_score_excluded_even_with_zero_min_score() {
        let species = scenario_one();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();
        let scored = score_candidates(center, &candidates, &weights);

        let query = RelationshipQuery {
            species_id: center.id,
            min_score: 0.0,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);

        assert_eq!(ranked.len(), 2);
        assert!(!ranked.iter().any(|r| r.species.id == 4));
    }

    #[test]
    fn rank_related_required_basis_filter() {
        let species = scenario_two();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();
        let scored = score_candidates(center, &candidates, &weights);

        // Kueri dengan basis Habitat: sp-e punya total 0.50 tapi dari taksonomi saja
        let query_habitat = RelationshipQuery {
            species_id: center.id,
            min_score: 0.20,
            limit: 10,
            required_basis: Some(AttributeKind::Habitat),
        };
        let ranked_habitat = rank_related(scored.clone(), &query_habitat);
        assert!(ranked_habitat.is_empty());

        // Kueri dengan basis Taksonomi: sp-e lolos
        let query_tax = RelationshipQuery {
            species_id: center.id,
            min_score: 0.20,
            limit: 10,
            required_basis: Some(AttributeKind::Taxonomy),
        };
        let ranked_tax = rank_related(scored, &query_tax);
        assert_eq!(ranked_tax.len(), 1);
        assert_eq!(ranked_tax[0].species.id, 5);
    }

    #[test]
    fn rank_related_respects_limit() {
        let species = scenario_one();
        let center = &species[0];
        let candidates = candidate_species(&species, center.id);
        let weights = default_weights();
        let scored = score_candidates(center, &candidates, &weights);

        let query = RelationshipQuery {
            species_id: center.id,
            min_score: 0.0,
            limit: 1,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);

        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].species.id, 2);
    }

    #[test]
    fn rank_related_tie_break_by_id_ascending() {
        let item_high_id = RelatedSpecies {
            species: scenario_one()[1].clone(), // id 2
            score: RelationshipScore {
                total: 0.70,
                coverage: 1.0,
                evidence: Vec::new(),
            },
            explanations: Vec::new(),
            taxonomic_affinity: Some("genus".to_string()),
        };

        let mut low_id_species = scenario_one()[1].clone();
        low_id_species.id = 1;
        let item_low_id = RelatedSpecies {
            species: low_id_species, // id 1
            score: RelationshipScore {
                total: 0.70,
                coverage: 1.0,
                evidence: Vec::new(),
            },
            explanations: Vec::new(),
            taxonomic_affinity: Some("genus".to_string()),
        };

        // Berikan item dengan id lebih besar terlebih dahulu
        let scored = vec![item_high_id, item_low_id];

        let query = RelationshipQuery {
            species_id: 99,
            min_score: 0.0,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);

        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].species.id, 1);
        assert_eq!(ranked[1].species.id, 2);
    }

    #[test]
    fn score_candidates_isolates_different_kingdoms() {
        let center = crate::test_fixtures::species(
            1,
            "Pongo pygmaeus",
            "Primates",
            "Hominidae",
            "Pongo",
            &["rainforest", "lowland"],
            &["arboreal", "frugivore"],
        );
        let mut plant = crate::test_fixtures::species(
            2,
            "Durio zibethinus",
            "Malvales",
            "Malvaceae",
            "Durio",
            &["rainforest", "lowland"],
            &["tree", "autotroph"],
        );

        plant.taxonomy.kingdom = "Plantae".to_string();

        let candidates = vec![&plant];
        let weights = default_weights();
        let scored = score_candidates(&center, &candidates, &weights);

        // Animal cannot relate to Plant despite identical habitats
        assert!(
            scored.is_empty(),
            "Plant must be excluded from Animal candidates"
        );
    }

    #[test]
    fn rank_related_prioritizes_genus_first() {
        let mut genus_peer = scenario_one()[1].clone();

        genus_peer.id = 10;
        let genus_item = RelatedSpecies {
            species: genus_peer,
            score: RelationshipScore {
                total: 0.50, // lower score
                coverage: 0.50,
                evidence: Vec::new(),
            },
            explanations: Vec::new(),
            taxonomic_affinity: Some("genus".to_string()),
        };

        let mut family_peer = scenario_one()[2].clone();
        family_peer.id = 20;

        let family_item = RelatedSpecies {
            species: family_peer,
            score: RelationshipScore {
                total: 0.85, // higher score due to habitat/char
                coverage: 1.0,
                evidence: Vec::new(),
            },
            explanations: Vec::new(),
            taxonomic_affinity: Some("family".to_string()),
        };

        // Family item has higher total score (0.85 vs 0.50), but Genus item must be ranked first
        let scored = vec![family_item, genus_item];
        let query = RelationshipQuery {
            species_id: 1,
            min_score: 0.0,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].species.id, 10, "Genus match must rank #1");
        assert_eq!(ranked[1].species.id, 20, "Family match must rank #2");
    }

    #[test]
    fn rank_related_keeps_same_kingdom_ecological_match_without_order() {
        let mut center = crate::test_fixtures::species(
            10,
            "Pinus merkusii",
            "Pinales",
            "Pinaceae",
            "Pinus",
            &["pegunungan"],
            &["pohon"],
        );
        center.taxonomy.kingdom = "Plantae".to_string();

        let mut tree_peer = crate::test_fixtures::species(
            11,
            "Shorea leprosula",
            "Malvales",
            "Dipterocarpaceae",
            "Shorea",
            &["dataran rendah"],
            &["pohon"],
        );
        tree_peer.taxonomy.kingdom = "Plantae".to_string();

        let mut order_peer = crate::test_fixtures::species(
            12,
            "Abies balsamea",
            "Pinales",
            "Pinaceae",
            "Abies",
            &["boreal"],
            &["pohon"],
        );
        order_peer.taxonomy.kingdom = "Plantae".to_string();

        let candidates = vec![&tree_peer, &order_peer];
        let scored = score_candidates(&center, &candidates, &default_weights());
        let query = RelationshipQuery {
            species_id: 10,
            min_score: 0.0,
            limit: 10,
            required_basis: None,
        };

        let ranked = rank_related(scored, &query);
        assert_eq!(ranked.len(), 2);
        // Taxonomic peer stays ahead in Tier 2, ecological peer surfaces in Tier 4
        assert_eq!(ranked[0].species.id, 12);
        assert_eq!(ranked[0].taxonomic_affinity.as_deref(), Some("family"));
        assert_eq!(ranked[1].species.id, 11);
        assert_eq!(ranked[1].taxonomic_affinity, None);
    }

    #[test]
    fn rank_related_sorts_by_total_score_for_habitat_basis() {
        let mut genus_peer = scenario_one()[1].clone();
        genus_peer.id = 10;
        let genus_item = RelatedSpecies {
            species: genus_peer,
            score: RelationshipScore {
                total: 0.55,
                coverage: 1.0,
                evidence: vec![AttributeEvidence {
                    attribute: AttributeKind::Habitat,
                    similarity: Some(0.1),
                    shared_values: vec!["wetland".to_string()],
                }],
            },
            explanations: Vec::new(),
            taxonomic_affinity: Some("genus".to_string()),
        };

        let mut other_peer = scenario_one()[2].clone();
        other_peer.id = 20;
        let ecological_item = RelatedSpecies {
            species: other_peer,
            score: RelationshipScore {
                total: 0.80,
                coverage: 1.0,
                evidence: vec![AttributeEvidence {
                    attribute: AttributeKind::Habitat,
                    similarity: Some(1.0),
                    shared_values: vec!["wetland".to_string(), "rainforest".to_string()],
                }],
            },
            explanations: Vec::new(),
            taxonomic_affinity: None,
        };

        let query = RelationshipQuery {
            species_id: 1,
            min_score: 0.0,
            limit: 10,
            required_basis: Some(AttributeKind::Habitat),
        };

        let ranked = rank_related(vec![genus_item, ecological_item], &query);
        assert_eq!(ranked.len(), 2);
        assert_eq!(
            ranked[0].species.id, 20,
            "Higher total score ranks #1 when filtering by habitat"
        );
        assert_eq!(ranked[1].species.id, 10);
    }

    #[test]
    fn rank_related_sorts_multi_tier_and_tie_breaks_recursively() {
        let make_item = |id: SpeciesId, total: f64, affinity: Option<&str>| {
            let mut species = scenario_one()[1].clone();
            species.id = id;
            RelatedSpecies {
                species,
                score: RelationshipScore {
                    total,
                    coverage: 1.0,
                    evidence: Vec::new(),
                },
                explanations: Vec::new(),
                taxonomic_affinity: affinity.map(str::to_string),
            }
        };

        let items = vec![
            make_item(30, 0.90, Some("order")),
            make_item(15, 0.95, None),
            make_item(50, 0.50, Some("genus")),
            make_item(20, 0.60, Some("family")),
            make_item(10, 0.50 + 1e-10, Some("genus")),
            make_item(40, 0.85, Some("family")),
        ];

        let query_all = RelationshipQuery {
            species_id: 1,
            min_score: 0.0,
            limit: 10,
            required_basis: None,
        };
        let ranked_ids: Vec<SpeciesId> = rank_related(items.clone(), &query_all)
            .into_iter()
            .map(|item| item.species.id)
            .collect();
        assert_eq!(ranked_ids, vec![10, 50, 40, 20, 30, 15]);

        let query_limited = RelationshipQuery {
            species_id: 1,
            min_score: 0.0,
            limit: 4,
            required_basis: None,
        };
        let limited_ids: Vec<SpeciesId> = rank_related(items, &query_limited)
            .into_iter()
            .map(|item| item.species.id)
            .collect();
        assert_eq!(limited_ids, vec![10, 50, 40, 20]);
    }
}

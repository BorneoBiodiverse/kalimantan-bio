//! Tahap 5 — Comparative Summary Generation.
//!
//! Provides deterministic, human-readable summary generation from comparison
//! outputs: shared attributes, unique/distinguishing characteristics, and
//! similarity scores.

use std::collections::HashSet;

use crate::scoring::find_most_similar;
use crate::types::{ComparisonResult, SimilarityScore, SpeciesAttributeRow};

/// Orders a species pair so both directions map to one key.
fn pair_key(a: u64, b: u64) -> (u64, u64) {
    (a.min(b), a.max(b))
}

/// Renders one similarity score as a sentence, using scientific names when known.
fn describe_pair(matrix: &[SpeciesAttributeRow], score: &SimilarityScore) -> String {
    let name_of = |id: u64| -> Option<&str> {
        matrix
            .iter()
            .find(|row| row.species_id == id)
            .map(|row| row.scientific_name.as_str())
            .filter(|name| !name.is_empty())
    };

    match (name_of(score.species_a_id), name_of(score.species_b_id)) {
        (Some(name_a), Some(name_b)) => format!(
            "{name_a} (ID {}) dan {name_b} (ID {}) dengan skor kemiripan {:.2}",
            score.species_a_id, score.species_b_id, score.total_score
        ),
        _ => format!(
            "Spesies {} dan Spesies {} dengan skor kemiripan {:.2}",
            score.species_a_id, score.species_b_id, score.total_score
        ),
    }
}

/// Builds a deterministic, human-readable summary paragraph.
///
/// Output names similarities first, then differences, then the best matching
/// pair, then the closest match of every remaining species.
///
/// # Arguments
///
/// * `matrix` - Attribute rows for looking up species scientific names.
/// * `shared` - Shared attributes in `"key=value"` format.
/// * `unique` - Unique attributes in `"species_id:key=value"` format.
/// * `distinguishing` - Distinguishing characteristics in `"{key}: {v1} vs {v2}"` format.
/// * `scores` - Pairwise similarity scores.
///
/// # Returns
///
/// A formatted paragraph string.
pub(crate) fn build_summary(
    matrix: &[SpeciesAttributeRow],
    shared: &[String],
    unique: &[String],
    distinguishing: &[String],
    scores: &[SimilarityScore],
) -> String {
    // 1. Similarities first.
    let similarities = if shared.is_empty() {
        "Tidak ada atribut bersama yang identik antar spesies yang dibandingkan.".to_string()
    } else {
        format!("Persamaan utama: {}.", shared.join(", "))
    };

    // 2. Differences second (prioritize distinguishing characteristics, fallback to unique).
    let differences = if !distinguishing.is_empty() {
        format!("Perbedaan utama: {}.", distinguishing.join("; "))
    } else if !unique.is_empty() {
        format!("Karakteristik unik: {}.", unique.join(", "))
    } else {
        "Tidak ditemukan perbedaan atribut yang signifikan.".to_string()
    };

    // 3. Best matching pair, then each remaining species' closest match.
    let best = scores.iter().max_by(|a, b| {
        a.total_score
            .total_cmp(&b.total_score)
            .then_with(|| b.species_a_id.cmp(&a.species_a_id))
            .then_with(|| b.species_b_id.cmp(&a.species_b_id))
    });

    let best_match = match best {
        Some(best) => format!(
            "Pasangan paling mirip adalah {}.",
            describe_pair(matrix, best)
        ),
        None => "Tidak ada skor pasangan yang dihitung.".to_string(),
    };

    let mut per_species: Vec<String> = Vec::new();
    if let Some(best) = best {
        let mut covered: HashSet<(u64, u64)> = HashSet::new();
        covered.insert(pair_key(best.species_a_id, best.species_b_id));

        for row in matrix {
            let Some(closest) = find_most_similar(row.species_id, scores) else {
                continue;
            };
            if !covered.insert(pair_key(closest.species_a_id, closest.species_b_id)) {
                continue;
            }
            per_species.push(format!(
                "Spesies {} paling mirip dengan {}.",
                row.species_id,
                describe_pair(matrix, &closest)
            ));
        }
    }

    let mut parts = vec![similarities, differences, best_match];
    parts.extend(per_species);
    parts.join(" ")
}

/// Generate a human-readable comparison summary from a [`ComparisonResult`].
///
/// Stage 5 entry point (planning §8): the pipeline builds a result and asks
/// this wrapper to fill in its `summary` field.
///
/// # Arguments
///
/// * `result` - The populated comparison result.
///
/// # Returns
///
/// The formatted summary paragraph string.
pub(crate) fn generate_summary(result: &ComparisonResult) -> String {
    build_summary(
        &result.attribute_matrix,
        &result.shared_attributes,
        &result.unique_attributes,
        &result.distinguishing_characteristics,
        &result.similarity_scores,
    )
}

#[cfg(test)]
#[path = "tests/summary_tests.rs"]
mod tests;

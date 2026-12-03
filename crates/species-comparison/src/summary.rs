//! Tahap 5 — Comparative Summary Generation.
//!
//! Provides deterministic, human-readable summary generation from comparison
//! outputs: shared attributes, unique/distinguishing characteristics, and
//! similarity scores.

use crate::types::{ComparisonResult, SimilarityScore, SpeciesAttributeRow};

/// Builds a deterministic, human-readable summary paragraph.
///
/// Output names similarities first, then differences, then the best matching pair.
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

    // 3. Best matching pair last.
    let best_match = match scores.iter().max_by(|a, b| {
        a.total_score
            .total_cmp(&b.total_score)
            .then_with(|| b.species_a_id.cmp(&a.species_a_id))
            .then_with(|| b.species_b_id.cmp(&a.species_b_id))
    }) {
        Some(best) => {
            let name_of = |id: u64| -> Option<&str> {
                matrix
                    .iter()
                    .find(|row| row.species_id == id)
                    .map(|row| row.scientific_name.as_str())
                    .filter(|name| !name.is_empty())
            };

            match (name_of(best.species_a_id), name_of(best.species_b_id)) {
                (Some(name_a), Some(name_b)) => format!(
                    "Pasangan paling mirip adalah {name_a} (ID {}) dan {name_b} (ID {}) dengan skor kemiripan {:.2}.",
                    best.species_a_id, best.species_b_id, best.total_score
                ),
                _ => format!(
                    "Pasangan paling mirip adalah Spesies {} dan Spesies {} dengan skor kemiripan {:.2}.",
                    best.species_a_id, best.species_b_id, best.total_score
                ),
            }
        }
        None => "Tidak ada skor pasangan yang dihitung.".to_string(),
    };

    [similarities, differences, best_match].join(" ")
}

/// Generate a human-readable comparison summary from a [`ComparisonResult`].
///
/// Planned Stage 5 entry point (planning §8). The pipeline currently calls
/// [`build_summary`] directly; the `dead_code` allowance marks this wrapper as
/// intentionally retained until the pipeline is switched over to it.
///
/// # Arguments
///
/// * `result` - The populated comparison result.
///
/// # Returns
///
/// The formatted summary paragraph string.
#[allow(dead_code)]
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

#![warn(missing_docs)]
//! Module 4 — Comparative Species Explorer.
//!
//! Enables multi-species comparison: shared/unique attribute analysis,
//! similarity scoring, distinguishing-characteristic identification, and
//! comparative summaries.
//!
//! Public API: `compare_species` and `calculate_pair_similarity`. Internal
//! helpers stay private.

pub(crate) mod attributes;
pub(crate) mod matrix;
pub(crate) mod scoring;
pub(crate) mod summary;
pub mod types;
pub use crate::types::{
    ComparisonQuery, ComparisonResult, ModuleError, ScoringWeights, SimilarityScore,
    SpeciesAttributeRow,
};
pub(crate) mod validation;

use std::collections::HashSet;

use kalimantanbio_shared::core::{Observation, Species};

pub(crate) use crate::validation::{
    build_observations_map, fetch_species_by_ids, validate_query, MAX_SPECIES, MIN_SPECIES,
};

/// Compute the similarity between two species across all dimensions.
///
/// Combines taxonomy, conservation status, species type, and distribution
/// scores according to the supplied weights.
///
/// # Arguments
///
/// * `a` - First species.
/// * `b` - Second species.
/// * `kabupaten_a` - Regent regions where the first species is recorded.
/// * `kabupaten_b` - Regent regions where the second species is recorded.
/// * `weights` - Scoring weights per dimension.
///
/// # Returns
///
/// The per-dimension and combined similarity scores.
///
/// # Example
///
/// ```rust,ignore
/// let score = calculate_pair_similarity(&a, &b, &reg_a, &reg_b, &weights);
/// ```
pub fn calculate_pair_similarity(
    a: &Species,
    b: &Species,
    kabupaten_a: &HashSet<u64>,
    kabupaten_b: &HashSet<u64>,
    weights: &ScoringWeights,
) -> SimilarityScore {
    crate::scoring::calculate_similarity_score(a, b, kabupaten_a, kabupaten_b, weights)
}

/// Run a multi-species comparison query.
///
/// Validates the query, builds the attribute matrix, determines shared and
/// unique attributes, computes pairwise similarities, and produces a summary.
///
/// # Arguments
///
/// * `query` - The comparison query containing 2 to 10 species IDs.
/// * `species` - The full species dataset.
/// * `observations` - The observation dataset.
///
/// # Returns
///
/// A complete [`ComparisonResult`] or a [`ModuleError`] on validation failure.
///
/// # Example
///
/// ```rust,ignore
/// let result = compare_species(&query, &species, &observations)?;
/// ```
pub fn compare_species(
    query: &ComparisonQuery,
    species: &[Species],
    observations: &[Observation],
) -> Result<ComparisonResult, ModuleError> {
    // 1. Validate the query (2-10 distinct species IDs).
    validate_query(query)?;

    // 2. Resolve the requested species IDs against the dataset, preserving order.
    let selected = fetch_species_by_ids(&query.species_ids, species)?;

    // 3. Build the regency-set map keyed by species ID.
    let obs_map = build_observations_map(&selected, observations);

    // 4. Build the attribute matrix in query order.
    let matrix = crate::matrix::build_attribute_matrix(&selected, observations);

    // 5. Shared / unique / distinguishing attributes.
    let shared = crate::attributes::find_shared_attributes(&matrix);
    let unique = crate::attributes::find_unique_attributes(&matrix);
    let distinguishing = crate::attributes::find_distinguishing_characteristics(&matrix);

    // 6. Pairwise similarity scores.
    let weights = ScoringWeights::default();
    let scores = crate::scoring::calculate_all_pairs(&selected, &obs_map, &weights);

    // 7. Human-readable summary.
    let summary =
        crate::summary::build_summary(&matrix, &shared, &unique, &distinguishing, &scores);

    Ok(ComparisonResult {
        query: query.clone(),
        attribute_matrix: matrix,
        shared_attributes: shared,
        unique_attributes: unique,
        distinguishing_characteristics: distinguishing,
        similarity_scores: scores,
        summary,
    })
}

#[cfg(test)]
#[path = "tests/lib_tests.rs"]
mod tests;

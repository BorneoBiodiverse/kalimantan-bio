//! Stage 4: Similarity scoring and dimensional calculation.
//!
//! Provides pairwise similarity calculations across four dimensions:
//! - Taxonomy (shared helper `calculate_taxonomy_similarity`)
//! - Conservation status (IUCN, CITES, P106 equality & missing-data averaging)
//! - Species type (normalized text equality)
//! - Distribution (geographic Jaccard similarity across regency sets)

use std::collections::{HashMap, HashSet};

use kalimantanbio_shared::core::Species;

use kalimantanbio_shared::scoring::combine_weighted_scores;

use crate::types::{ScoringWeights, SimilarityScore};

/// Score taxonomic similarity using the shared taxonomy helper.
///
/// This wrapper introduces no local scoring scale and does not compare
/// the display-only taxonomy breadcrumb.
///
/// # Arguments
///
/// * `a` - First species.
/// * `b` - Second species.
///
/// # Returns
///
/// The similarity score returned by the shared taxonomy helper.
///
/// # Example
///
/// ```rust,ignore
/// let score = score_taxonomy(&species_a, &species_b);
/// ```
pub(crate) fn score_taxonomy(a: &Species, b: &Species) -> f64 {
    kalimantanbio_shared::taxonomy::calculate_taxonomy_similarity(&a.taxonomy, &b.taxonomy)
}

/// Score geographic overlap using the shared Jaccard helper.
///
/// Delegates to [`kalimantanbio_shared::collections::jaccard_similarity`];
/// this module owns no separate set-similarity formula.
///
/// # Arguments
///
/// * `kabupaten_a` - Distinct regency ids for the first species.
/// * `kabupaten_b` - Distinct regency ids for the second species.
///
/// # Returns
///
/// A score in `0.0..=1.0`. If either set is empty, returns `0.0`.
///
/// # Example
///
/// ```rust,ignore
/// let a = HashSet::from([6201, 6202]);
/// let b = HashSet::from([6201]);
/// assert_eq!(score_distribution(&a, &b), 0.5);
/// ```
pub(crate) fn score_distribution(kabupaten_a: &HashSet<u64>, kabupaten_b: &HashSet<u64>) -> f64 {
    kalimantanbio_shared::collections::jaccard_similarity(kabupaten_a, kabupaten_b)
}

/// Average conservation-status similarity across IUCN, CITES, and P106.
///
/// Each field follows the agreed order: identical values score `1.0`,
/// otherwise a `"-"` on either side scores `0.5`, otherwise `0.0`.
/// Equality is checked first, so `"-"` compared with `"-"` scores `1.0`.
/// Values are compared exactly, without text normalization.
///
/// # Arguments
///
/// * `a` - First species.
/// * `b` - Second species.
///
/// # Returns
///
/// The arithmetic mean of the three field scores, in `0.0..=1.0`.
///
/// # Example
///
/// ```rust,ignore
/// // Identical conservation fields yield a full match.
/// assert_eq!(score_conservation(&species, &species), 1.0);
/// ```
pub(crate) fn score_conservation(a: &Species, b: &Species) -> f64 {
    [
        (a.iucn.as_str(), b.iucn.as_str()),
        (a.cites.as_str(), b.cites.as_str()),
        (a.p106.as_str(), b.p106.as_str()),
    ]
    .into_iter()
    .map(|(left, right)| {
        if left == right {
            1.0
        } else if left == "-" || right == "-" {
            0.5
        } else {
            0.0
        }
    })
    .sum::<f64>()
        / 3.0
}

/// Score equality of species types after shared text normalization.
///
/// Uses [`kalimantanbio_shared::text::normalize_text`] on both values so
/// case and extra whitespace do not affect equality. No local normalizer
/// or special missing-value rule is applied: two normalized empty strings
/// are equal, while an empty string and a nonempty string are not.
///
/// # Arguments
///
/// * `a` - First species.
/// * `b` - Second species.
///
/// # Returns
///
/// `1.0` when the normalized types are equal, otherwise `0.0`.
///
/// # Example
///
/// ```rust,ignore
/// // a.species_type = " Endemic ", b.species_type = "endemic"
/// assert_eq!(score_species_type(&a, &b), 1.0);
/// ```
pub(crate) fn score_species_type(a: &Species, b: &Species) -> f64 {
    if kalimantanbio_shared::text::normalize_text(&a.species_type)
        == kalimantanbio_shared::text::normalize_text(&b.species_type)
    {
        1.0
    } else {
        0.0
    }
}

/// Combine all four similarity dimensions for one species pair.
///
/// # Arguments
///
/// * `a`, `b` - Species to compare.
/// * `obs_a`, `obs_b` - Regency IDs for each species.
/// * `weights` - Finite, non-negative weights summing to one.
///   Pass `ScoringWeights::default()` for standard Module 4 scoring.
///
/// # Returns
///
/// Pair identifiers, individual dimension scores, and their weighted total.
///
/// # Example
///
/// ```rust,ignore
/// let weights = ScoringWeights::default();
/// let score = calculate_similarity_score(&a, &b, &obs_a, &obs_b, &weights);
/// ```
pub(crate) fn calculate_similarity_score(
    a: &Species,
    b: &Species,
    obs_a: &HashSet<u64>,
    obs_b: &HashSet<u64>,
    weights: &ScoringWeights,
) -> SimilarityScore {
    let taxonomy_score = score_taxonomy(a, b);
    let conservation_score = score_conservation(a, b);
    let type_score = score_species_type(a, b);
    let distribution_score = score_distribution(obs_a, obs_b);

    let total_score = combine_weighted_scores(&[
        (taxonomy_score, weights.taxonomy),
        (conservation_score, weights.conservation),
        (type_score, weights.species_type),
        (distribution_score, weights.distribution),
    ]);

    SimilarityScore {
        species_a_id: a.id,
        species_b_id: b.id,
        taxonomy_score,
        conservation_score,
        type_score,
        distribution_score,
        total_score,
    }
}

/// Calculate scores for every unique pair in a validated species selection.
///
/// # Arguments
///
/// * `species_list` - Selected species with distinct IDs, in query order.
/// * `observations_map` - Regency sets keyed by species ID.
///   Missing entries are treated as empty sets.
/// * `weights` - Validated scoring weights.
///
/// # Returns
///
/// One score for each pair of positions, without self-pairs or reversed pairs.
/// Empty and singleton selections produce no pairs.
///
/// # Example
///
/// ```rust,ignore
/// let scores = calculate_all_pairs(&selected, &map, &ScoringWeights::default());
/// ```
pub(crate) fn calculate_all_pairs(
    species_list: &[&Species],
    observations_map: &HashMap<u64, HashSet<u64>>,
    weights: &ScoringWeights,
) -> Vec<SimilarityScore> {
    species_list
        .iter()
        .enumerate()
        .flat_map(|(index, a)| {
            species_list.iter().skip(index + 1).map(move |b| {
                let empty = HashSet::new();
                let obs_a = observations_map.get(&a.id).unwrap_or(&empty);
                let obs_b = observations_map.get(&b.id).unwrap_or(&empty);
                calculate_similarity_score(a, b, obs_a, obs_b, weights)
            })
        })
        .collect()
}

/// Find the highest-scoring pair involving a target species.
///
/// Planned Stage 4 helper (planning §7). It is not yet wired into
/// `compare_species`; the `dead_code` allowance marks it as intentionally
/// retained until the similar-species API is exposed.
///
/// # Arguments
///
/// * `target_id` - Species ID to look up on either side of each pair.
/// * `scores` - Pair scores with finite totals.
///
/// # Returns
///
/// The highest-scoring matching pair, or `None` when none exists.
/// Equal totals select the last matching pair in input order.
///
/// # Example
///
/// ```rust,ignore
/// let best = find_most_similar(target_id, &scores);
/// ```
#[allow(dead_code)]
pub(crate) fn find_most_similar(
    target_id: u64,
    scores: &[SimilarityScore],
) -> Option<SimilarityScore> {
    scores
        .iter()
        .filter(|score| score.species_a_id == target_id || score.species_b_id == target_id)
        .max_by(|left, right| left.total_score.total_cmp(&right.total_score))
        .cloned()
}

#[cfg(test)]
#[path = "tests/scoring_tests.rs"]
mod tests;

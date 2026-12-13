//! Stage 3 — Relevance Scoring.
//!
//! Evaluates candidate species matching filter criteria and calculates a composite
//! relevance score using weighted attribute matching.
//!
//! Every function in this stage is **pure**: the output depends only on the
//! arguments, nothing is mutated, and no I/O is performed. Taxonomy and
//! conservation checks are shared with Stage 2 (`filter`), and inactive scoring
//! components are evaluated lazily so unused scorers never run.

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::scoring::combine_weighted_scores;
use kalimantanbio_shared::text::normalize_text;

use crate::filter::{conservation_checks, is_near_match, taxonomy_checks};
use crate::types::{QueryFilters, ScoringWeights};

/// Score when a keyword appears as a whole word within a scientific/common name.
const NAME_WORD_SCORE: f64 = 1.0;
/// Score when a keyword appears as a fragment within a name (e.g. "orang" inside "orangutan").
const NAME_SUBSTRING_SCORE: f64 = 0.8;
/// Score when a keyword is a plausible misspelling of a name word (e.g. "orangutn").
const NAME_TYPO_SCORE: f64 = 0.6;
/// Score when a keyword appears only within the free-text description.
const DESCRIPTION_SCORE: f64 = 0.4;
/// Score when a keyword is a plausible misspelling of a description word.
const DESCRIPTION_TYPO_SCORE: f64 = 0.2;

/// Returns `true` when `word` is one of the alphanumeric words of `text_lower`.
///
/// # Arguments
///
/// * `text_lower` - Normalized lowercase text to inspect.
/// * `word` - Normalized lowercase keyword to look up as a whole word.
///
/// # Returns
///
/// `true` if `word` matches a whole alphanumeric token in `text_lower`.
///
/// # Example
///
/// ```rust,ignore
/// assert!(contains_word("pongo pygmaeus", "pongo"));
/// assert!(!contains_word("orangutan", "orang"));
/// ```
fn contains_word(text_lower: &str, word: &str) -> bool {
    text_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == word)
}

/// Returns `true` when `word` is a plausible misspelling of a word in `text_lower`.
///
/// # Arguments
///
/// * `text_lower` - Normalized lowercase text to inspect.
/// * `word` - Normalized lowercase keyword.
///
/// # Returns
///
/// `true` if any alphanumeric token is within the typo edit limit of `word`.
///
/// # Example
///
/// ```rust,ignore
/// assert!(contains_near_word("orangutan kalimantan", "orangutn"));
/// assert!(!contains_near_word("orangutan kalimantan", "tgr"));
/// ```
fn contains_near_word(text_lower: &str, word: &str) -> bool {
    text_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|candidate| is_near_match(word, candidate))
}

/// Scores a single keyword against a species (0.0, 0.2, 0.4, 0.6, 0.8, or 1.0).
///
/// Names are weighted above the description, whole-word matches beat substring
/// matches, and exact/substring matches always outrank typo-tolerant matches.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `keyword` - Raw free-text search keyword.
///
/// # Returns
///
/// A score in `{0.0, 0.2, 0.4, 0.6, 0.8, 1.0}`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(score_keyword(&orangutan, "orangutan"), 1.0);
/// ```
fn score_keyword(species: &Species, keyword: &str) -> f64 {
    let keyword = normalize_text(keyword);
    let names = [
        normalize_text(&species.scientific_name),
        normalize_text(&species.common_name),
    ];
    let description = normalize_text(&species.description);

    if names.iter().any(|name| contains_word(name, &keyword)) {
        NAME_WORD_SCORE
    } else if names.iter().any(|name| name.contains(&keyword)) {
        NAME_SUBSTRING_SCORE
    } else if names.iter().any(|name| contains_near_word(name, &keyword)) {
        NAME_TYPO_SCORE
    } else if description.contains(&keyword) {
        DESCRIPTION_SCORE
    } else if contains_near_word(&description, &keyword) {
        DESCRIPTION_TYPO_SCORE
    } else {
        0.0
    }
}

/// Computes the mean of satisfied `Some` checks (`Some(true)` = 1.0, `Some(false)` = 0.0).
///
/// # Arguments
///
/// * `checks` - Slice of optional boolean constraint results.
///
/// # Returns
///
/// Mean satisfaction ratio in `0.0..=1.0`, or `0.0` when all entries are `None`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(fraction_satisfied(&[Some(true), Some(false), None]), 0.5);
/// ```
fn fraction_satisfied(checks: &[Option<bool>]) -> f64 {
    let (satisfied, total) = checks
        .iter()
        .flatten()
        .fold((0u32, 0u32), |(ok, n), &passed| {
            (ok + u32::from(passed), n + 1)
        });

    if total == 0 {
        0.0
    } else {
        f64::from(satisfied) / f64::from(total)
    }
}

/// Scores the text relevance of a species against query keywords.
///
/// Gives higher priority to matches found in scientific or common names
/// compared to matches occurring only within free-text descriptions.
///
/// # Arguments
///
/// * `species` - The candidate species record.
/// * `filters` - The active query filters containing keywords.
///
/// # Returns
///
/// A normalized text match score between 0.0 and 1.0. Returns 0.0 when the
/// query has no free-text keywords.
///
/// # Example
///
/// ```rust,ignore
/// let score = score_text_match(&orangutan, &filters);
/// ```
pub(crate) fn score_text_match(species: &Species, filters: &QueryFilters) -> f64 {
    if filters.free_text.is_empty() {
        return 0.0;
    }

    let total: f64 = filters
        .free_text
        .iter()
        .map(|keyword| score_keyword(species, keyword))
        .sum();

    total / filters.free_text.len() as f64
}

/// Scores the taxonomic relevance of a species using shared [`taxonomy_checks`].
///
/// # Arguments
///
/// * `species` - The candidate species record.
/// * `filters` - The active query filters containing taxonomic constraints.
///
/// # Returns
///
/// A normalized taxonomy score between 0.0 and 1.0. Returns 0.0 when the query
/// has no taxonomic constraints.
///
/// # Example
///
/// ```rust,ignore
/// let score = score_taxonomy_match(&orangutan, &filters);
/// ```
pub(crate) fn score_taxonomy_match(species: &Species, filters: &QueryFilters) -> f64 {
    fraction_satisfied(&taxonomy_checks(species, filters))
}

/// Scores conservation status alignment using shared [`conservation_checks`].
///
/// # Arguments
///
/// * `species` - The candidate species record.
/// * `filters` - The active query filters containing conservation constraints.
///
/// # Returns
///
/// A normalized conservation status score between 0.0 and 1.0. Returns 0.0 when
/// the query has no conservation constraints.
///
/// # Example
///
/// ```rust,ignore
/// let score = score_conservation_match(&orangutan, &filters);
/// ```
pub(crate) fn score_conservation_match(species: &Species, filters: &QueryFilters) -> f64 {
    fraction_satisfied(&conservation_checks(species, filters))
}

/// Computes the overall composite relevance score for a species.
///
/// Evaluates only the scoring components active in `filters` lazily, re-normalizes
/// their weights to sum to `1.0`, and delegates combination to
/// [`kalimantanbio_shared::scoring::combine_weighted_scores`].
///
/// # Arguments
///
/// * `species` - The candidate species record to score.
/// * `filters` - Active query filters.
/// * `weights` - Configuration determining the relative importance of each score component.
///
/// # Returns
///
/// A composite relevance score between 0.0 and 1.0. Returns 0.0 when the query
/// has no criteria at all, and 1.0 when the query only uses filter-guaranteed
/// criteria (`species_type`, `is_verified`).
///
/// # Example
///
/// ```rust,ignore
/// let score = score_species(&orangutan, &filters, &ScoringWeights::default());
/// ```
pub(crate) fn score_species(
    species: &Species,
    filters: &QueryFilters,
    weights: &ScoringWeights,
) -> f64 {
    let has_text = !filters.free_text.is_empty();
    let has_taxonomy = taxonomy_checks(species, filters)
        .iter()
        .any(Option::is_some);
    let has_conservation = conservation_checks(species, filters)
        .iter()
        .any(Option::is_some);
    let has_filter_only_criteria = filters.species_type.is_some() || filters.is_verified.is_some();

    let active: Vec<(f64, f64)> = [
        has_text.then(|| (score_text_match(species, filters), weights.text_weight)),
        has_taxonomy.then(|| {
            (
                score_taxonomy_match(species, filters),
                weights.taxonomy_weight,
            )
        }),
        has_conservation.then(|| {
            (
                score_conservation_match(species, filters),
                weights.conservation_weight,
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();

    if active.is_empty() {
        return if has_filter_only_criteria { 1.0 } else { 0.0 };
    }

    let weight_sum: f64 = active.iter().map(|&(_, weight)| weight).sum();
    if weight_sum <= 0.0 {
        return 0.0;
    }

    let normalized: Vec<(f64, f64)> = active
        .iter()
        .map(|&(score, weight)| (score, weight / weight_sum))
        .collect();

    combine_weighted_scores(&normalized).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::orangutan;
    use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

    fn with_text(words: &[&str]) -> QueryFilters {
        QueryFilters {
            free_text: words.iter().map(|w| w.to_string()).collect(),
            ..QueryFilters::default()
        }
    }

    #[test]
    fn text_whole_word_in_name_scores_highest() {
        assert_eq!(
            score_text_match(&orangutan(), &with_text(&["orangutan"])),
            1.0
        );
    }

    #[test]
    fn text_partial_name_beats_description_only() {
        let partial = score_text_match(&orangutan(), &with_text(&["orang"]));
        let description = score_text_match(&orangutan(), &with_text(&["borneo"]));
        assert_eq!(partial, 0.8);
        assert_eq!(description, 0.4);
        assert!(partial > description);
    }

    #[test]
    fn text_is_mean_over_keywords() {
        let score = score_text_match(&orangutan(), &with_text(&["orangutan", "borneo", "xyz"]));
        assert!((score - (1.0 + 0.4 + 0.0) / 3.0).abs() < 1e-12);
    }

    #[test]
    fn text_is_case_insensitive_and_zero_without_keywords() {
        assert_eq!(score_text_match(&orangutan(), &with_text(&["PONGO"])), 1.0);
        assert_eq!(
            score_text_match(&orangutan(), &QueryFilters::default()),
            0.0
        );
        assert_eq!(score_text_match(&orangutan(), &with_text(&["xyz123"])), 0.0);
    }

    #[test]
    fn taxonomy_is_fraction_of_satisfied_constraints() {
        let sp = orangutan();
        let both = QueryFilters {
            kingdom_id: Some(1),
            class_id: Some(3),
            ..Default::default()
        };
        let half = QueryFilters {
            kingdom_id: Some(1),
            class_id: Some(99),
            ..Default::default()
        };
        let none = QueryFilters {
            kingdom_id: Some(2),
            class_id: Some(99),
            ..Default::default()
        };
        assert_eq!(score_taxonomy_match(&sp, &both), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &half), 0.5);
        assert_eq!(score_taxonomy_match(&sp, &none), 0.0);
        assert_eq!(score_taxonomy_match(&sp, &QueryFilters::default()), 0.0);
    }

    #[test]
    fn conservation_is_fraction_with_typed_enums() {
        let sp = orangutan();
        let all = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            cites: Some(CitesAppendix::AppendixI),
            p106: Some(ProtectionStatus::Dilindungi),
            ..Default::default()
        };
        let mixed = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            p106: Some(ProtectionStatus::TidakDilindungi),
            ..Default::default()
        };
        assert_eq!(score_conservation_match(&sp, &all), 1.0);
        assert_eq!(score_conservation_match(&sp, &mixed), 0.5);
        assert_eq!(score_conservation_match(&sp, &QueryFilters::default()), 0.0);
    }

    #[test]
    fn taxonomy_name_constraints_are_scored() {
        let sp = orangutan();
        let by_class = QueryFilters {
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let by_class_lower = QueryFilters {
            class: Some("mammalia".into()),
            ..Default::default()
        };
        let wrong_class = QueryFilters {
            class: Some("Aves".into()),
            ..Default::default()
        };
        let full_chain = QueryFilters {
            kingdom: Some(Kingdom::Animalia),
            class: Some("Mammalia".into()),
            order: Some("Primates".into()),
            family: Some("Hominidae".into()),
            genus: Some("Pongo".into()),
            ..Default::default()
        };
        let half_chain = QueryFilters {
            kingdom: Some(Kingdom::Animalia),
            genus: Some("Panthera".into()),
            ..Default::default()
        };

        assert_eq!(score_taxonomy_match(&sp, &by_class), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &by_class_lower), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &wrong_class), 0.0);
        assert_eq!(score_taxonomy_match(&sp, &full_chain), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &half_chain), 0.5);
    }

    #[test]
    fn taxonomy_only_query_scores_one_instead_of_zero() {
        let sp = orangutan();
        let filters = QueryFilters {
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let score = score_species(&sp, &filters, &ScoringWeights::default());
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn filter_only_query_scores_one_and_empty_query_stays_zero() {
        let sp = orangutan();
        let by_type = QueryFilters {
            species_type: Some(SpeciesOrigin::Endemic),
            ..Default::default()
        };
        let by_verification = QueryFilters {
            is_verified: Some(true),
            ..Default::default()
        };

        assert_eq!(
            score_species(&sp, &by_type, &ScoringWeights::default()),
            1.0
        );
        assert_eq!(
            score_species(&sp, &by_verification, &ScoringWeights::default()),
            1.0
        );
        assert_eq!(
            score_species(&sp, &QueryFilters::default(), &ScoringWeights::default()),
            0.0
        );
    }

    #[test]
    fn text_and_taxonomy_name_are_combined_with_renormalized_weights() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let score = score_species(&orangutan(), &filters, &ScoringWeights::default());
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn species_perfect_match_scores_one_even_with_few_criteria() {
        let score = score_species(
            &orangutan(),
            &with_text(&["orangutan"]),
            &ScoringWeights::default(),
        );
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn species_combines_components_with_renormalized_weights() {
        let filters = QueryFilters {
            free_text: vec!["borneo".into()],
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };
        let expected = 0.4 * (0.5 / 0.7) + 1.0 * (0.2 / 0.7);
        let score = score_species(&orangutan(), &filters, &ScoringWeights::default());
        assert!((score - expected).abs() < 1e-12);
    }

    #[test]
    fn species_empty_query_scores_zero_and_stays_in_range() {
        assert_eq!(
            score_species(
                &orangutan(),
                &QueryFilters::default(),
                &ScoringWeights::default()
            ),
            0.0
        );
        let full = QueryFilters {
            free_text: vec!["pongo".into()],
            kingdom_id: Some(1),
            class_id: Some(3),
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };
        let score = score_species(&orangutan(), &full, &ScoringWeights::default());
        assert!((0.0..=1.0).contains(&score));
    }
}

//! Stage 2 — Multi-Attribute Filtering.
//!
//! Evaluates candidate species against parsed [`QueryFilters`] using composable
//! pure predicates and shared check arrays.

use std::convert::identity;
use std::iter::once;
use std::str::FromStr;

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::text::normalize_text;

use crate::types::QueryFilters;

/// Unicode-safe case- and whitespace-normalized equality helper.
///
/// Uses [`kalimantanbio_shared::text::normalize_text`] on both sides so non-ASCII
/// characters are lowercased consistently (unlike `eq_ignore_ascii_case`).
///
/// # Arguments
///
/// * `a` - First text slice.
/// * `b` - Second text slice.
///
/// # Returns
///
/// `true` when both strings normalize to the same text.
///
/// # Example
///
/// ```rust,ignore
/// assert!(eq_text("  Mammalia ", "mammalia"));
/// assert!(eq_text("Café", "café"));
/// ```
pub(crate) fn eq_text(a: &str, b: &str) -> bool {
    normalize_text(a) == normalize_text(b)
}

/// Evaluates an optional typed enum filter against a raw string column on [`Species`].
///
/// # Arguments
///
/// * `filter` - Optional domain enum constraint from [`QueryFilters`].
/// * `raw` - Raw string field from a [`Species`] record.
///
/// # Returns
///
/// `None` when `filter` is `None`, `Some(true)` when `raw` parses to the same
/// variant, or `Some(false)` otherwise.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(eq_enum(Some(IucnStatus::Cr), "CR"), Some(true));
/// assert_eq!(eq_enum(Some(ProtectionStatus::TidakDilindungi), "Bebas"), Some(true));
/// ```
fn eq_enum<T: FromStr + PartialEq>(filter: Option<T>, raw: &str) -> Option<bool> {
    filter.map(|wanted| {
        raw.trim()
            .parse::<T>()
            .ok()
            .is_some_and(|actual| actual == wanted)
    })
}

/// Evaluates an optional open-set string filter against a [`Species`] field.
///
/// # Arguments
///
/// * `filter` - Optional filter text slice.
/// * `raw` - Raw field text from [`Species`].
///
/// # Returns
///
/// `None` when `filter` is `None`, otherwise `Some(eq_text(wanted, raw))`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(eq_opt_text(Some("primates"), "Primates"), Some(true));
/// ```
fn eq_opt_text(filter: Option<&str>, raw: &str) -> Option<bool> {
    filter.map(|wanted| eq_text(wanted, raw))
}

/// Evaluates every taxonomic constraint in [`QueryFilters`] against `species`.
///
/// Shared between Stage 2 filtering and Stage 3 scoring so taxonomic matching
/// rules live in one place.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// Seven optional match outcomes covering `kingdom_id`, `class_id`, `kingdom`,
/// `class`, `order`, `family`, and `genus`.
///
/// # Example
///
/// ```rust,ignore
/// let checks = taxonomy_checks(&species, &filters);
/// assert!(checks.into_iter().flatten().all(std::convert::identity));
/// ```
pub(crate) fn taxonomy_checks(species: &Species, filters: &QueryFilters) -> [Option<bool>; 7] {
    [
        filters
            .kingdom_id
            .map(|id| species.taxonomy.kingdom_id == id),
        filters.class_id.map(|id| species.taxonomy.class_id == id),
        eq_enum(filters.kingdom, &species.taxonomy.kingdom),
        eq_opt_text(filters.class.as_deref(), &species.taxonomy.class),
        eq_opt_text(filters.order.as_deref(), &species.taxonomy.order),
        eq_opt_text(filters.family.as_deref(), &species.taxonomy.family),
        eq_opt_text(filters.genus.as_deref(), &species.taxonomy.genus),
    ]
}

/// Evaluates IUCN, CITES, and P.106 constraints in [`QueryFilters`] against `species`.
///
/// Shared between Stage 2 filtering and Stage 3 scoring.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// Three optional match outcomes for `iucn`, `cites`, and `p106`.
///
/// # Example
///
/// ```rust,ignore
/// let checks = conservation_checks(&species, &filters);
/// assert_eq!(checks[0], Some(true));
/// ```
pub(crate) fn conservation_checks(species: &Species, filters: &QueryFilters) -> [Option<bool>; 3] {
    [
        eq_enum(filters.iucn, &species.iucn),
        eq_enum(filters.cites, &species.cites),
        eq_enum(filters.p106, &species.p106),
    ]
}

/// Checks whether a species matches the free-text search keywords.
///
/// Returns `true` if all keywords appear in the scientific name, common name,
/// or description of the species (or if no free-text keywords were specified).
/// A keyword also matches when it is a plausible misspelling (edit distance
/// within the limit from [`max_edits`]) of one word in that text.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` if every free-text keyword matches (exactly or within typo
/// tolerance), `false` otherwise.
///
/// # Example
///
/// ```rust,ignore
/// assert!(matches_free_text(&orangutan, &filters));
/// ```
pub(crate) fn matches_free_text(species: &Species, filters: &QueryFilters) -> bool {
    let haystack = normalize_text(&format!(
        "{} {} {}",
        species.scientific_name, species.common_name, species.description
    ));
    filters.free_text.iter().all(|kw| {
        let keyword = normalize_text(kw);
        haystack.contains(&keyword)
            || haystack
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| is_near_match(&keyword, word))
    })
}

/// Checks whether a species satisfies all specified taxonomic classification filters.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` when every specified taxonomic check passes.
///
/// # Example
///
/// ```rust,ignore
/// assert!(matches_taxonomy(&orangutan, &filters));
/// ```
pub(crate) fn matches_taxonomy(species: &Species, filters: &QueryFilters) -> bool {
    taxonomy_checks(species, filters)
        .into_iter()
        .flatten()
        .all(identity)
}

/// Checks whether a species satisfies all specified conservation status criteria.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` when every specified conservation check passes.
///
/// # Example
///
/// ```rust,ignore
/// assert!(matches_conservation(&orangutan, &filters));
/// ```
pub(crate) fn matches_conservation(species: &Species, filters: &QueryFilters) -> bool {
    conservation_checks(species, filters)
        .into_iter()
        .flatten()
        .all(identity)
}

/// Checks whether a species matches origin/type requirements (e.g. `SpeciesOrigin::Endemic`).
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` if no origin filter is active or if `species.species_type` matches.
///
/// # Example
///
/// ```rust,ignore
/// assert!(matches_species_type(&orangutan, &filters));
/// ```
pub(crate) fn matches_species_type(species: &Species, filters: &QueryFilters) -> bool {
    eq_enum(filters.species_type, &species.species_type).unwrap_or(true)
}

/// Checks whether a species matches the verification flag constraint.
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` if `is_verified` is `None` or matches `species.is_verified`.
///
/// # Example
///
/// ```rust,ignore
/// assert!(matches_verified(&orangutan, &filters));
/// ```
pub(crate) fn matches_verified(species: &Species, filters: &QueryFilters) -> bool {
    filters
        .is_verified
        .is_none_or(|expected| species.is_verified == expected)
}

/// Ordered list of pure predicates composed into a single filter pass.
const PREDICATES: [fn(&Species, &QueryFilters) -> bool; 5] = [
    matches_free_text,
    matches_taxonomy,
    matches_conservation,
    matches_species_type,
    matches_verified,
];

/// Filters a slice of species records in a single pass using composed predicates.
///
/// # Arguments
///
/// * `species_list` - Full species slice to filter.
/// * `filters` - Parsed query criteria.
///
/// # Returns
///
/// Vector of references to species satisfying every predicate in [`PREDICATES`].
///
/// # Example
///
/// ```rust,ignore
/// let matched = filter_species(&dataset, &filters);
/// ```
pub(crate) fn filter_species<'a>(
    species_list: &'a [Species],
    filters: &QueryFilters,
) -> Vec<&'a Species> {
    species_list
        .iter()
        .filter(|species| {
            PREDICATES
                .iter()
                .all(|predicate| predicate(species, filters))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Typo tolerance (Stage 2 fallback)
//
// Used by [`matches_free_text`] here and by Stage 3 scoring in `scoring.rs`.
// The tolerance is deliberately conservative:
//
// | Panjang kata | Jarak edit maksimum |
// |---|---|
// | < 4 | 0 (tanpa toleransi) |
// | 4–6 | 1 |
// | > 6 | 2 |
//
// Additionally the first character must match and the length difference must
// not exceed the limit, which keeps short/nonsense queries from matching.
// ---------------------------------------------------------------------------

/// Maximum edit distance accepted for a candidate word of this length.
///
/// # Arguments
///
/// * `word` - Candidate word (already normalized/lowercase by the caller).
///
/// # Returns
///
/// `0` for words shorter than 4 characters, `1` for 4–6 characters, and `2`
/// for longer words.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(max_edits("tgr"), 0);
/// assert_eq!(max_edits("tiger"), 1);
/// assert_eq!(max_edits("orangutan"), 2);
/// ```
pub(crate) fn max_edits(word: &str) -> usize {
    match word.chars().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// Computes one Levenshtein row from the previous row.
///
/// # Arguments
///
/// * `previous` - Previous DP row (`previous[0] == row_index`).
/// * `current` - Character of the source string being processed.
/// * `candidate` - Characters of the target string.
/// * `row_index` - Zero-based index of the row being produced.
///
/// # Returns
///
/// The new DP row of length `candidate.len() + 1`.
///
/// # Example
///
/// ```rust,ignore
/// let row = next_row(&[0, 1, 2], 'a', &['b', 'c'], 0);
/// // row == [1, 1, 2]
/// ```
fn next_row(previous: &[usize], current: char, candidate: &[char], row_index: usize) -> Vec<usize> {
    let cells = candidate
        .iter()
        .zip(previous.iter().zip(previous.iter().skip(1)))
        .scan(
            (row_index + 1, previous[0]),
            |(left, diagonal), (ch, (diag, up))| {
                let substitution = diag + usize::from(current != *ch);
                let value = substitution.min(*left + 1).min(up + 1);
                *left = value;
                *diagonal = *up;
                Some(value)
            },
        );

    once(row_index + 1).chain(cells).collect()
}

/// Computes the Levenshtein (edit) distance between two strings.
///
/// # Arguments
///
/// * `a` - Source string.
/// * `b` - Target string.
///
/// # Returns
///
/// Minimum number of single-character insertions, deletions, or substitutions
/// needed to turn `a` into `b`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(levenshtein("orangutn", "orangutan"), 1);
/// assert_eq!(levenshtein("", "abc"), 3);
/// ```
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let candidate: Vec<char> = b.chars().collect();
    let initial: Vec<usize> = (0..=candidate.len()).collect();

    a.chars()
        .enumerate()
        .fold(initial, |previous, (index, ch)| {
            next_row(&previous, ch, &candidate, index)
        })
        .last()
        .copied()
        .unwrap_or(0)
}

/// Returns `true` when `input` is a plausible misspelling of `candidate`.
///
/// # Arguments
///
/// * `input` - Normalized user keyword.
/// * `candidate` - Normalized word taken from the searchable text.
///
/// # Returns
///
/// `true` when the word is long enough, starts with the same character, has a
/// compatible length, and stays within the edit limit from [`max_edits`].
///
/// # Example
///
/// ```rust,ignore
/// assert!(is_near_match("orangutn", "orangutan"));
/// assert!(!is_near_match("tgr", "tiger"));
/// assert!(!is_near_match("xangutan", "orangutan"));
/// ```
pub(crate) fn is_near_match(input: &str, candidate: &str) -> bool {
    let input = input.trim();
    let candidate = candidate.trim();
    let limit = max_edits(candidate);

    if limit == 0 || input.chars().count() < 4 {
        return false;
    }
    if input.chars().next() != candidate.chars().next() {
        return false;
    }
    if input.chars().count().abs_diff(candidate.chars().count()) > limit {
        return false;
    }

    levenshtein(input, candidate) <= limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::{orangutan, rafflesia, SpeciesBuilder};
    use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

    #[test]
    fn levenshtein_handles_classic_cases() {
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("orangutn", "orangutan"), 1);
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("abc", ""), 3);
        assert_eq!(levenshtein("", ""), 0);
        assert_eq!(levenshtein("sama", "sama"), 0);
    }

    #[test]
    fn edit_limits_follow_word_length() {
        assert_eq!(max_edits("tgr"), 0);
        assert_eq!(max_edits("tiger"), 1);
        assert_eq!(max_edits("orangutan"), 2);
    }

    #[test]
    fn near_match_accepts_common_misspellings() {
        assert!(is_near_match("orangutn", "orangutan"));
        assert!(is_near_match("tigr", "tiger"));
        assert!(is_near_match("bekantn", "bekantan"));
        assert!(is_near_match("  orangutn  ", "orangutan"));
    }

    #[test]
    fn near_match_rejects_short_tokens_and_other_first_letters() {
        assert!(!is_near_match("tgr", "tiger"));
        assert!(!is_near_match("xangutan", "orangutan"));
        assert!(!is_near_match("orang", "orangutan"));
        assert!(!is_near_match("badak", "bekantan"));
    }

    #[test]
    fn eq_text_handles_unicode_and_whitespace() {
        assert!(eq_text("  Mammalia ", "mammalia"));
        assert!(eq_text("Café", "café"));
        assert!(!eq_text("Animalia", "Plantae"));
    }

    #[test]
    fn matches_db_bebas_value_against_tidak_dilindungi_filter() {
        let plant = SpeciesBuilder::new(10, "Shorea leprosula")
            .p106("Bebas")
            .cites("Not Listed")
            .species_type("Invasive")
            .build();
        let filters = QueryFilters {
            p106: Some(ProtectionStatus::TidakDilindungi),
            cites: Some(CitesAppendix::NotListed),
            species_type: Some(SpeciesOrigin::Invasive),
            ..Default::default()
        };

        assert!(matches_conservation(&plant, &filters));
        assert!(matches_species_type(&plant, &filters));
    }

    #[test]
    fn filter_species_matches_kingdom_and_iucn_enums() {
        let data = [orangutan(), rafflesia()];
        let filters = QueryFilters {
            kingdom: Some(Kingdom::Plantae),
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };

        let matched = filter_species(&data, &filters);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].scientific_name, "Rafflesia arnoldii");
    }
}

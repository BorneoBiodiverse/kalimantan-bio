//! Stage 2 — Multi-Attribute Filtering.
//!
//! Evaluates candidate species against parsed [`QueryFilters`] using composable
//! pure predicates and shared check arrays.

use std::convert::identity;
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
///
/// # Arguments
///
/// * `species` - Candidate species record.
/// * `filters` - Parsed query filters.
///
/// # Returns
///
/// `true` if every free-text keyword matches, `false` otherwise.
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
    filters
        .free_text
        .iter()
        .all(|kw| haystack.contains(&normalize_text(kw)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::{orangutan, rafflesia, SpeciesBuilder};
    use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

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

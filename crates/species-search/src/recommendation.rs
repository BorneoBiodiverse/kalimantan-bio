//! Stage 4 — Related-Query Recommendation.
//!
//! Generates intelligent follow-up query suggestions based on common patterns
//! and dominant attributes found within the current search results.
//!
//! The stage is a composition of four pure steps:
//!
//! 1. [`extract_common_attributes`] — find the attributes shared by the results.
//! 2. [`generate_candidate_queries`] — turn those attributes into query strings
//!    that the Stage 1 parser understands.
//! 3. [`score_query_candidate`] — measure how well a candidate preserves the
//!    user's original intent.
//! 4. [`rank_related_queries`] — order the candidates by that score.
//!
//! Score combination, frequency counting, and ranking reuse the shared library
//! ([`combine_weighted_scores`], [`count_by_key`], and [`rank_by_score`]); every
//! function here is pure: it depends only on its arguments, mutates nothing,
//! and performs no I/O.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::iter::once;
use std::str::FromStr;

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::scoring::{combine_weighted_scores, rank_by_score};
use kalimantanbio_shared::stats::count_by_key;
use kalimantanbio_shared::text::normalize_text;

use crate::filter::eq_text;
use crate::parser::{
    normalize_class, normalize_cites, normalize_iucn, normalize_kingdom, normalize_p106,
    normalize_species_type,
};
use crate::types::{ParseEnumError, ProtectionStatus, QueryFilters};
use crate::vocab::{vocabulary, PrefixField};

/// Relative weight of free-text preservation when scoring a candidate query.
const CANDIDATE_TEXT_WEIGHT: f64 = 0.6;

/// Relative weight of attribute alignment when scoring a candidate query.
const CANDIDATE_ATTRIBUTE_WEIGHT: f64 = 0.4;

/// Canonical filter facet recognized by recommendation generation and alignment.
///
/// Using a closed enum rather than arbitrary strings makes [`filter_value`]
/// exhaustive so typos or missing fields fail at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterField {
    /// IUCN Red List category (`iucn`).
    Iucn,
    /// CITES appendix (`cites`).
    Cites,
    /// P.106 protection status (`p106`).
    P106,
    /// Geographic origin (`type`).
    SpeciesType,
    /// Numeric kingdom ID (`kingdom_id`).
    KingdomId,
    /// Numeric class ID (`class_id`).
    ClassId,
    /// Biological kingdom (`kingdom`).
    Kingdom,
    /// Taxonomic class (`class`).
    Class,
    /// Taxonomic order (`order`).
    Order,
    /// Taxonomic family (`family`).
    Family,
    /// Taxonomic genus (`genus`).
    Genus,
    /// Record verification flag (`is_verified`).
    IsVerified,
}

impl FilterField {
    /// Returns the canonical query-prefix string for this field.
    ///
    /// # Arguments
    ///
    /// * `self` - The filter field variant.
    ///
    /// # Returns
    ///
    /// A static string slice such as `"iucn"` or `"family"`.
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// assert_eq!(FilterField::SpeciesType.as_str(), "type");
    /// ```
    const fn as_str(self) -> &'static str {
        match self {
            Self::Iucn => "iucn",
            Self::Cites => "cites",
            Self::P106 => "p106",
            Self::SpeciesType => "type",
            Self::KingdomId => "kingdom_id",
            Self::ClassId => "class_id",
            Self::Kingdom => "kingdom",
            Self::Class => "class",
            Self::Order => "order",
            Self::Family => "family",
            Self::Genus => "genus",
            Self::IsVerified => "is_verified",
        }
    }
}

impl FromStr for FilterField {
    type Err = ParseEnumError;

    /// Parses a canonical attribute field name into [`FilterField`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Canonical field name from an attribute label (e.g. `"iucn"`, `"type"`).
    ///
    /// # Returns
    ///
    /// `Ok(FilterField)` on known fields, or `Err(ParseEnumError)` otherwise.
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// assert_eq!(FilterField::from_str("family"), Ok(FilterField::Family));
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "iucn" => Ok(Self::Iucn),
            "cites" => Ok(Self::Cites),
            "p106" => Ok(Self::P106),
            "type" => Ok(Self::SpeciesType),
            "kingdom_id" => Ok(Self::KingdomId),
            "class_id" => Ok(Self::ClassId),
            "kingdom" => Ok(Self::Kingdom),
            "class" => Ok(Self::Class),
            "order" => Ok(Self::Order),
            "family" => Ok(Self::Family),
            "genus" => Ok(Self::Genus),
            "is_verified" => Ok(Self::IsVerified),
            _ => Err(ParseEnumError::new("FilterField", raw)),
        }
    }
}

/// Normalizes a value for comparison: lowercase, trimmed, with `-` and `_`
/// treated as spaces so `"Appendix I"`, `"appendix-i"`, and `"APPENDIX_I"` match.
///
/// # Arguments
///
/// * `value` - Raw attribute or query token value.
///
/// # Returns
///
/// Space-separated normalized lowercase string.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(normalize_value("Appendix_I"), "appendix i");
/// ```
fn normalize_value(value: &str) -> String {
    normalize_text(&value.replace(['-', '_'], " "))
}

/// Converts a normalized value into a single whitespace-free query token.
///
/// Multi-word values (e.g. `"Tidak Dilindungi"`) become hyphenated
/// (`"tidak-dilindungi"`), which the Stage 1 parser maps back to its enum.
///
/// # Arguments
///
/// * `value` - Attribute value to format as a single query token.
///
/// # Returns
///
/// Hyphenated lowercase query value string.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(query_token("Tidak Dilindungi"), "tidak-dilindungi");
/// ```
fn query_token(value: &str) -> String {
    normalize_value(value).replace(' ', "-")
}

/// Returns `true` when a raw attribute value carries meaningful information.
///
/// Empty strings, `"-"`, and `"Unknown"` placeholders are treated as absent.
///
/// # Arguments
///
/// * `value` - Raw string field from a [`Species`] record.
///
/// # Returns
///
/// `true` if `value` is populated with a non-placeholder value.
///
/// # Example
///
/// ```rust,ignore
/// assert!(!is_present("-"));
/// assert!(!is_present("Unknown"));
/// assert!(is_present("CR"));
/// ```
fn is_present(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed != "-" && !trimmed.eq_ignore_ascii_case("unknown")
}

/// Builds a canonical `field:value` label, or `None` for placeholder values.
///
/// # Arguments
///
/// * `field` - Canonical [`FilterField`] tag.
/// * `value` - Raw species field value.
///
/// # Returns
///
/// `Some("field:token")` when `value` is present, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(attribute_label(FilterField::Iucn, "CR"), Some("iucn:cr".to_string()));
/// ```
fn attribute_label(field: FilterField, value: &str) -> Option<String> {
    is_present(value).then(|| format!("{}:{}", field.as_str(), query_token(value)))
}

/// Collects the canonical `field:value` labels of a single species.
///
/// Normalizes P.106 DB values (`"Bebas"` -> `"Tidak Dilindungi"`) so generated
/// attribute labels match the canonical parser vocabulary.
///
/// # Arguments
///
/// * `species` - Species record to inspect.
///
/// # Returns
///
/// Vector of canonical `field:value` strings present on `species`.
///
/// # Example
///
/// ```rust,ignore
/// let attrs = species_attributes(&orangutan);
/// assert!(attrs.contains(&"iucn:cr".to_string()));
/// ```
fn species_attributes(species: &Species) -> Vec<String> {
    let p106_canonical = ProtectionStatus::from_str(&species.p106)
        .ok()
        .map(|status| status.as_str().to_string());

    [
        attribute_label(FilterField::Iucn, &species.iucn),
        attribute_label(FilterField::Cites, &species.cites),
        p106_canonical.and_then(|val| attribute_label(FilterField::P106, &val)),
        attribute_label(FilterField::SpeciesType, &species.species_type),
        attribute_label(FilterField::Family, &species.taxonomy.family),
        attribute_label(FilterField::Genus, &species.taxonomy.genus),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Extracts frequently occurring attributes from current search results.
///
/// An attribute counts as *common* when at least half of the results carry it
/// (rounded up). Uses [`count_by_key`] and an ordered [`BTreeSet`] so output
/// is sorted by frequency descending then alphabetically without mutation.
///
/// # Arguments
///
/// * `results` - The matching species from the primary search.
///
/// # Returns
///
/// A list of representative attribute labels; empty when there are no results.
///
/// # Example
///
/// ```rust,ignore
/// let attrs = extract_common_attributes(&results);
/// assert!(attrs.contains(&"iucn:cr".to_string()));
/// ```
pub(crate) fn extract_common_attributes(results: &[&Species]) -> Vec<String> {
    if results.is_empty() {
        return Vec::new();
    }

    let all_labels: Vec<String> = results
        .iter()
        .flat_map(|species| species_attributes(species))
        .collect();
    let counts = count_by_key(&all_labels, Clone::clone);
    let minimum = results.len().div_ceil(2);

    counts
        .into_iter()
        .filter(|(_, count)| *count >= minimum)
        .map(|(label, count)| (Reverse(count), label))
        .collect::<BTreeSet<(Reverse<usize>, String)>>()
        .into_iter()
        .map(|(_, label)| label)
        .collect()
}

/// Renders the active query filters as whitespace-separated query fragments.
///
/// Keeps the user's current context (free-text keywords, conservation/origin
/// filters, verification flag, and taxonomy filters) when building narrower
/// query suggestions.
///
/// # Arguments
///
/// * `filters` - Parsed active [`QueryFilters`].
///
/// # Returns
///
/// Ordered list of query fragments representing `filters`.
///
/// # Example
///
/// ```rust,ignore
/// let frags = filter_fragments(&filters);
/// assert!(frags.contains(&"iucn:cr".to_string()));
/// ```
fn filter_fragments(filters: &QueryFilters) -> Vec<String> {
    let structured: [Option<String>; 12] = [
        filters
            .iucn
            .map(|c| format!("iucn:{}", query_token(c.as_str()))),
        filters
            .cites
            .map(|c| format!("cites:{}", query_token(c.as_str()))),
        filters
            .p106
            .map(|p| format!("p106:{}", query_token(p.as_str()))),
        filters
            .species_type
            .map(|t| format!("type:{}", query_token(t.as_str()))),
        filters.kingdom_id.map(|id| format!("kingdom_id:{id}")),
        filters.class_id.map(|id| format!("class_id:{id}")),
        filters.is_verified.map(|flag| format!("verified:{flag}")),
        filters
            .kingdom
            .map(|k| format!("kingdom:{}", query_token(k.as_str()))),
        filters
            .class
            .as_deref()
            .map(|c| format!("class:{}", query_token(c))),
        filters
            .order
            .as_deref()
            .map(|o| format!("order:{}", query_token(o))),
        filters
            .family
            .as_deref()
            .map(|f| format!("family:{}", query_token(f))),
        filters
            .genus
            .as_deref()
            .map(|g| format!("genus:{}", query_token(g))),
    ];

    filters
        .free_text
        .iter()
        .map(|keyword| normalize_text(keyword))
        .filter(|keyword| !keyword.is_empty())
        .chain(structured.into_iter().flatten())
        .collect()
}

/// Returns the normalized value that `filters` already constrains `field` to.
///
/// `None` means the query leaves `field` open, so a suggestion may introduce
/// it without contradicting the user.
///
/// # Arguments
///
/// * `filters` - Active [`QueryFilters`].
/// * `field` - Canonical [`FilterField`] to inspect.
///
/// # Returns
///
/// `Some(normalized_value)` if `field` is constrained, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(filter_value(&filters, FilterField::Iucn), Some("cr".to_string()));
/// ```
fn filter_value(filters: &QueryFilters, field: FilterField) -> Option<String> {
    match field {
        FilterField::Iucn => filters.iucn.map(|v| normalize_value(v.as_str())),
        FilterField::Cites => filters.cites.map(|v| normalize_value(v.as_str())),
        FilterField::P106 => filters.p106.map(|v| normalize_value(v.as_str())),
        FilterField::SpeciesType => filters.species_type.map(|v| normalize_value(v.as_str())),
        FilterField::KingdomId => filters.kingdom_id.map(|id| id.to_string()),
        FilterField::ClassId => filters.class_id.map(|id| id.to_string()),
        FilterField::Kingdom => filters.kingdom.map(|v| normalize_value(v.as_str())),
        FilterField::Class => filters.class.as_deref().map(normalize_value),
        FilterField::Order => filters.order.as_deref().map(normalize_value),
        FilterField::Family => filters.family.as_deref().map(normalize_value),
        FilterField::Genus => filters.genus.as_deref().map(normalize_value),
        FilterField::IsVerified => filters.is_verified.map(|flag| flag.to_string()),
    }
}

/// Converts a dominant attribute label into a query fragment the parser accepts.
///
/// `iucn`, `cites`, `p106`, `type`, `family`, and `order` remain `field:value`
/// tokens; `genus` becomes a free-text keyword matching scientific names.
///
/// # Arguments
///
/// * `label` - Canonical `field:value` attribute string.
///
/// # Returns
///
/// `Some(fragment)` when expressible as a query token, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(attribute_fragment("genus:pongo"), Some("pongo".to_string()));
/// ```
fn attribute_fragment(label: &str) -> Option<String> {
    let (raw_field, value) = label.split_once(':')?;
    let field = FilterField::from_str(raw_field).ok()?;

    match field {
        FilterField::Iucn
        | FilterField::Cites
        | FilterField::P106
        | FilterField::SpeciesType
        | FilterField::Family
        | FilterField::Order => Some(label.to_string()),
        FilterField::Genus => Some(value.replace('-', " ")),
        FilterField::KingdomId
        | FilterField::ClassId
        | FilterField::Kingdom
        | FilterField::Class
        | FilterField::IsVerified => None,
    }
}

/// Deduplicates candidate query strings case-insensitively without mutation,
/// preserving first-seen order.
///
/// # Arguments
///
/// * `candidates` - Iterator yielding candidate query strings.
///
/// # Returns
///
/// Deduplicated `Vec<String>` in order of first appearance.
///
/// # Example
///
/// ```rust,ignore
/// let unique = deduplicate_candidates(["iucn:cr".into(), "IUCN:CR".into()]);
/// assert_eq!(unique, vec!["iucn:cr".to_string()]);
/// ```
fn deduplicate_candidates<I>(candidates: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let (_, unique) = candidates.into_iter().fold(
        (BTreeSet::<String>::new(), Vec::<String>::new()),
        |(seen, acc), candidate| {
            let key = normalize_text(&candidate);
            if seen.contains(&key) {
                (seen, acc)
            } else {
                (
                    seen.into_iter().chain(once(key)).collect(),
                    acc.into_iter().chain(once(candidate)).collect(),
                )
            }
        },
    );
    unique
}

/// Generates candidate follow-up queries by combining original filters with common attributes.
///
/// Two suggestions are emitted per usable attribute: a *narrower* query keeping
/// the user's context (`"orangutan iucn:cr"`) and a *broader* query dropping it
/// (`"iucn:cr"`). Suggestions already constrained or present in context are omitted
/// and deduplicated case-insensitively.
///
/// # Arguments
///
/// * `filters` - The original query filters.
/// * `attrs` - Prominent attributes discovered in the search results.
///
/// # Returns
///
/// A collection of suggested query strings, narrowing suggestions first.
///
/// # Example
///
/// ```rust,ignore
/// let filters = QueryFilters { free_text: vec!["orangutan".into()], ..Default::default() };
/// let candidates = generate_candidate_queries(&filters, &["iucn:cr".to_string()]);
/// assert_eq!(candidates, vec!["orangutan iucn:cr".to_string(), "iucn:cr".to_string()]);
/// ```
pub(crate) fn generate_candidate_queries(filters: &QueryFilters, attrs: &[String]) -> Vec<String> {
    let context = filter_fragments(filters);
    let context_query = context.join(" ");

    let raw_candidates = attrs
        .iter()
        .filter_map(|attr| {
            let (raw_field, _) = attr.split_once(':')?;
            let field = FilterField::from_str(raw_field).ok()?;
            filter_value(filters, field)
                .is_none()
                .then(|| attribute_fragment(attr))
                .flatten()
        })
        .filter(|fragment| {
            !context
                .iter()
                .any(|existing| eq_text(existing, fragment))
        })
        .flat_map(|fragment| {
            (!context_query.is_empty())
                .then(|| format!("{context_query} {fragment}"))
                .into_iter()
                .chain(once(fragment))
        });

    deduplicate_candidates(raw_candidates)
}

/// Scores how much of the original free-text intent a candidate query keeps.
///
/// Returns the fraction of original keywords present in `query`, or `1.0` when
/// the original query had no free-text keywords.
///
/// # Arguments
///
/// * `query` - Candidate query string.
/// * `filters` - Original query filters.
///
/// # Returns
///
/// Preservation ratio in `0.0..=1.0`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(text_preservation("orangutan iucn:cr", &filters), 1.0);
/// ```
fn text_preservation(query: &str, filters: &QueryFilters) -> f64 {
    let keywords: Vec<String> = filters
        .free_text
        .iter()
        .map(|keyword| normalize_text(keyword))
        .filter(|keyword| !keyword.is_empty())
        .collect();

    if keywords.is_empty() {
        return 1.0;
    }

    let haystack = normalize_text(query);
    let kept = keywords
        .iter()
        .filter(|keyword| haystack.contains(keyword.as_str()))
        .count();

    kept as f64 / keywords.len() as f64
}

/// Parses a `field:value` word from a candidate query using the shared external
/// prefix vocabulary from `config/vocabulary.json`.
///
/// Ensures Stage 4 scoring agrees 100% with Stage 1 parsing on all prefix aliases
/// (`kelas:`, `kerajaan:`, `perlindungan:`, `status:`, etc.).
///
/// # Arguments
///
/// * `token` - Whitespace-delimited token from a candidate query.
///
/// # Returns
///
/// `Some((FilterField, normalized_canonical_value))` for recognized prefixes, or `None`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(structured_token("kelas:mamalia"), Some((FilterField::Class, "mammalia".into())));
/// ```
fn structured_token(token: &str) -> Option<(FilterField, String)> {
    let (prefix, value) = token.split_once(':')?;
    let prefix_field = vocabulary().prefixes.get(&normalize_text(prefix)).copied()?;

    match prefix_field {
        PrefixField::Iucn => Some((
            FilterField::Iucn,
            normalize_iucn(value)
                .map_or_else(|| normalize_value(value), |v| normalize_value(v.as_str())),
        )),
        PrefixField::Status => normalize_iucn(value)
            .map(|v| (FilterField::Iucn, normalize_value(v.as_str())))
            .or_else(|| {
                normalize_p106(value, false)
                    .map(|v| (FilterField::P106, normalize_value(v.as_str())))
            }),
        PrefixField::P106 => Some((
            FilterField::P106,
            normalize_p106(value, true)
                .map_or_else(|| normalize_value(value), |v| normalize_value(v.as_str())),
        )),
        PrefixField::SpeciesType => Some((
            FilterField::SpeciesType,
            normalize_species_type(value)
                .map_or_else(|| normalize_value(value), |v| normalize_value(v.as_str())),
        )),
        PrefixField::Cites => Some((
            FilterField::Cites,
            normalize_cites(value, true)
                .map_or_else(|| normalize_value(value), |v| normalize_value(v.as_str())),
        )),
        PrefixField::KingdomId => Some((FilterField::KingdomId, normalize_value(value))),
        PrefixField::ClassId => Some((FilterField::ClassId, normalize_value(value))),
        PrefixField::Kingdom => {
            if value.parse::<u64>().is_ok() {
                Some((FilterField::KingdomId, normalize_value(value)))
            } else {
                Some((
                    FilterField::Kingdom,
                    normalize_kingdom(value)
                        .map_or_else(|| normalize_value(value), |v| normalize_value(v.as_str())),
                ))
            }
        }
        PrefixField::Class => {
            if value.parse::<u64>().is_ok() {
                Some((FilterField::ClassId, normalize_value(value)))
            } else {
                Some((
                    FilterField::Class,
                    normalize_class(value)
                        .map_or_else(|| normalize_value(value), |c| normalize_value(&c)),
                ))
            }
        }
        PrefixField::Category => normalize_class(value)
            .map(|c| (FilterField::Class, normalize_value(&c)))
            .or_else(|| {
                normalize_kingdom(value)
                    .map(|k| (FilterField::Kingdom, normalize_value(k.as_str())))
            })
            .or_else(|| Some((FilterField::Class, normalize_value(value)))),
        PrefixField::Order => Some((FilterField::Order, normalize_value(value))),
        PrefixField::Family => Some((FilterField::Family, normalize_value(value))),
        PrefixField::Genus => Some((FilterField::Genus, normalize_value(value))),
        PrefixField::IsVerified => Some((FilterField::IsVerified, normalize_value(value))),
    }
}

/// Scores how well a candidate query's attributes agree with the original query.
///
/// Returns `1.0` when the candidate carries no structured attributes.
///
/// # Arguments
///
/// * `query` - Candidate query string.
/// * `filters` - Original query filters.
///
/// # Returns
///
/// Alignment fraction in `0.0..=1.0`.
///
/// # Example
///
/// ```rust,ignore
/// assert_eq!(attribute_alignment("orangutan iucn:cr", &filters), 1.0);
/// ```
fn attribute_alignment(query: &str, filters: &QueryFilters) -> f64 {
    let tokens: Vec<(FilterField, String)> = query
        .split_whitespace()
        .filter_map(structured_token)
        .collect();

    if tokens.is_empty() {
        return 1.0;
    }

    let aligned = tokens
        .iter()
        .map(|(field, value)| match filter_value(filters, *field) {
            Some(active) => active == *value,
            None => true,
        })
        .filter(|is_aligned| *is_aligned)
        .count();

    aligned as f64 / tokens.len() as f64
}

/// Evaluates how relevant a candidate query suggestion is to the user's intent.
///
/// Combines free-text preservation (60%) and structured attribute alignment (40%)
/// via [`combine_weighted_scores`].
///
/// # Arguments
///
/// * `query` - The candidate suggestion string.
/// * `original_filters` - The initial user query criteria.
///
/// # Returns
///
/// A relevance score between 0.0 and 1.0.
///
/// # Example
///
/// ```rust,ignore
/// let filters = QueryFilters { free_text: vec!["orangutan".into()], ..Default::default() };
/// assert_eq!(score_query_candidate("orangutan iucn:cr", &filters), 1.0);
/// ```
pub(crate) fn score_query_candidate(query: &str, original_filters: &QueryFilters) -> f64 {
    let text_score = text_preservation(query, original_filters);
    let attribute_score = attribute_alignment(query, original_filters);

    combine_weighted_scores(&[
        (text_score, CANDIDATE_TEXT_WEIGHT),
        (attribute_score, CANDIDATE_ATTRIBUTE_WEIGHT),
    ])
    .clamp(0.0, 1.0)
}

/// Ranks candidate query suggestions descending by relevance score.
///
/// # Arguments
///
/// * `candidates` - Candidate query strings to rank.
/// * `filters` - The original query criteria.
///
/// # Returns
///
/// Ordered query candidates paired with their relevance scores, highest first.
///
/// # Example
///
/// ```rust,ignore
/// let ranked = rank_related_queries(candidates, &filters);
/// ```
pub(crate) fn rank_related_queries(
    candidates: Vec<String>,
    filters: &QueryFilters,
) -> Vec<(String, f64)> {
    let scored = candidates
        .into_iter()
        .map(|candidate| {
            let score = score_query_candidate(&candidate, filters);
            (candidate, score)
        })
        .collect();

    rank_by_score(scored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::{orangutan, orangutan_sumatra, tiger, SpeciesBuilder};
    use crate::types::{IucnStatus, ProtectionStatus};

    #[test]
    fn common_attributes_require_at_least_half_of_the_results() {
        let results = [&orangutan(), &orangutan_sumatra(), &tiger()];

        let attributes = extract_common_attributes(&results);

        assert!(attributes.contains(&"p106:dilindungi".to_string()));
        assert!(attributes.contains(&"cites:appendix-i".to_string()));
        assert!(attributes.contains(&"iucn:cr".to_string()));
        assert!(attributes.contains(&"family:hominidae".to_string()));

        assert!(!attributes.contains(&"iucn:en".to_string()));
        assert!(!attributes.contains(&"family:felidae".to_string()));
        assert!(!attributes.contains(&"type:endemic".to_string()));
    }

    #[test]
    fn common_attributes_are_sorted_by_frequency_then_label() {
        let results = [&orangutan(), &orangutan_sumatra(), &tiger()];

        let attributes = extract_common_attributes(&results);

        assert_eq!(attributes.first(), Some(&"cites:appendix-i".to_string()));
        assert_eq!(attributes.get(1), Some(&"p106:dilindungi".to_string()));
        let rest = &attributes[2..];
        assert!(rest.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn common_attributes_ignore_placeholders_and_map_bebas() {
        let rafflesia = SpeciesBuilder::new(5, "Rafflesia arnoldii")
            .species_type("Endemic")
            .iucn("-")
            .cites("Unknown")
            .p106("Bebas")
            .taxonomy(
                2,
                "Plantae",
                11,
                "Magnoliophyta",
                12,
                "Magnoliopsida",
                13,
                "Malpighiales",
                14,
                "Rafflesiaceae",
                15,
                "Rafflesia",
            )
            .build();

        let attributes = extract_common_attributes(&[&rafflesia]);

        assert!(!attributes.iter().any(|label| label.starts_with("iucn:")));
        assert!(!attributes.iter().any(|label| label.starts_with("cites:")));
        assert!(attributes.contains(&"p106:tidak-dilindungi".to_string()));
        assert!(attributes.contains(&"family:rafflesiaceae".to_string()));
    }

    #[test]
    fn common_attributes_of_empty_results_are_empty() {
        assert!(extract_common_attributes(&[]).is_empty());
    }

    #[test]
    fn candidates_narrow_and_broaden_from_the_original_query() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            ..Default::default()
        };

        let candidates = generate_candidate_queries(&filters, &["iucn:cr".to_string()]);

        assert_eq!(
            candidates,
            vec!["orangutan iucn:cr".to_string(), "iucn:cr".to_string()]
        );
    }

    #[test]
    fn candidates_keep_existing_filters_as_context() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            p106: Some(ProtectionStatus::Dilindungi),
            ..Default::default()
        };

        let candidates = generate_candidate_queries(&filters, &["iucn:cr".to_string()]);

        assert_eq!(
            candidates,
            vec![
                "orangutan p106:dilindungi iucn:cr".to_string(),
                "iucn:cr".to_string()
            ]
        );
    }

    #[test]
    fn candidates_skip_attributes_the_query_already_constrains() {
        let filters = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };

        assert!(generate_candidate_queries(&filters, &["iucn:cr".to_string()]).is_empty());
        assert!(generate_candidate_queries(&filters, &["iucn:en".to_string()]).is_empty());
    }

    #[test]
    fn candidates_emit_attributes_the_parser_can_express() {
        let candidates =
            generate_candidate_queries(&QueryFilters::default(), &["family:hominidae".to_string()]);

        assert_eq!(candidates, vec!["family:hominidae".to_string()]);
    }

    #[test]
    fn context_keeps_taxonomy_name_filters() {
        let filters = QueryFilters {
            class: Some("Mammalia".into()),
            ..Default::default()
        };

        let candidates = generate_candidate_queries(&filters, &["iucn:cr".to_string()]);

        assert_eq!(
            candidates,
            vec![
                "class:mammalia iucn:cr".to_string(),
                "iucn:cr".to_string()
            ]
        );
    }

    #[test]
    fn candidates_skip_family_the_query_already_constrains() {
        let filters = QueryFilters {
            family: Some("Hominidae".into()),
            ..Default::default()
        };

        assert!(
            generate_candidate_queries(&filters, &["family:hominidae".to_string()]).is_empty()
        );
    }

    #[test]
    fn candidates_emit_genus_as_free_text_and_deduplicate() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            ..Default::default()
        };

        let candidates = generate_candidate_queries(
            &filters,
            &["genus:pongo".to_string(), "genus:pongo".to_string()],
        );

        assert_eq!(
            candidates,
            vec!["orangutan pongo".to_string(), "pongo".to_string()]
        );
    }

    #[test]
    fn candidates_are_empty_without_attributes() {
        assert!(generate_candidate_queries(&QueryFilters::default(), &[]).is_empty());
    }

    #[test]
    fn identical_candidate_scores_one() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };

        assert_eq!(score_query_candidate("orangutan iucn:cr", &filters), 1.0);
    }

    #[test]
    fn candidate_that_keeps_the_intent_scores_higher() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            ..Default::default()
        };

        let refined = score_query_candidate("orangutan iucn:cr", &filters);
        let unrelated = score_query_candidate("iucn:en", &filters);

        assert!(refined > unrelated);
    }

    #[test]
    fn candidate_contradicting_an_active_filter_loses_attribute_weight() {
        let filters = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };

        let score = score_query_candidate("iucn:en", &filters);

        assert!((score - 0.6).abs() < 1e-12);
    }

    #[test]
    fn structured_token_shares_parser_aliases() {
        let filters = QueryFilters {
            class: Some("Mammalia".into()),
            p106: Some(ProtectionStatus::TidakDilindungi),
            ..Default::default()
        };
        assert_eq!(
            attribute_alignment("kelas:mamalia perlindungan:bebas", &filters),
            1.0
        );
        assert_eq!(
            attribute_alignment("kelas:aves", &filters),
            0.0
        );
    }

    #[test]
    fn ranking_orders_candidates_by_relevance() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            ..Default::default()
        };

        let ranked = rank_related_queries(
            vec!["iucn:en".to_string(), "orangutan iucn:cr".to_string()],
            &filters,
        );

        assert_eq!(ranked[0].0, "orangutan iucn:cr");
        assert!(ranked.windows(2).all(|pair| pair[0].1 >= pair[1].1));
    }
}

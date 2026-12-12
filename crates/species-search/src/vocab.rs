//! Static lookup vocabulary loaded once from `config/vocabulary.json`.
//!
//! Keeps multilingual synonyms, prefix aliases, and multi-word phrase rules
//! outside Rust source code without performing runtime file I/O. Both the
//! Stage 1 parser and Stage 4 recommendation modules share this single table.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

/// Raw external vocabulary JSON embedded at compile time.
const VOCAB_JSON: &str = include_str!("../config/vocabulary.json");

/// Canonical query field identified by a `prefix:value` token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PrefixField {
    /// Explicit IUCN Red List status prefix (`iucn:`).
    Iucn,
    /// Ambiguous status prefix (`status:`) resolved as IUCN first, then P.106.
    Status,
    /// National protection prefix (`p106:`, `protection:`, `perlindungan:`).
    P106,
    /// Species origin prefix (`type:`, `species_type:`, `origin:`, `tipe:`, `asal:`).
    SpeciesType,
    /// CITES appendix prefix (`cites:`).
    Cites,
    /// Numeric kingdom ID prefix (`kingdom_id:`).
    KingdomId,
    /// Numeric class ID prefix (`class_id:`).
    ClassId,
    /// Kingdom prefix (`kingdom:`, `kerajaan:`).
    Kingdom,
    /// Class prefix (`class:`, `kelas:`).
    Class,
    /// Ambiguous category prefix (`kategori:`, `category:`).
    Category,
    /// Taxonomic order prefix (`order:`, `ordo:`).
    Order,
    /// Taxonomic family prefix (`family:`, `famili:`).
    Family,
    /// Taxonomic genus prefix (`genus:`).
    Genus,
    /// Verification status prefix (`verified:`, `is_verified:`, `terverifikasi:`).
    IsVerified,
}

/// Multi-word phrase rewrite rule collapsing consecutive tokens into one token.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct PhraseRule {
    /// Lowercase constituent words matched consecutively.
    pub words: Vec<String>,
    /// Single hyphenated token produced when `words` match.
    pub token: String,
}

/// Intermediate deserialization representation of `config/vocabulary.json`.
#[derive(Debug, Deserialize)]
struct RawVocabulary {
    iucn: HashMap<String, String>,
    cites: HashMap<String, String>,
    cites_prefixed: HashMap<String, String>,
    p106: HashMap<String, String>,
    booleans: HashMap<String, bool>,
    verified_keywords: HashMap<String, bool>,
    species_type: HashMap<String, String>,
    kingdom: HashMap<String, String>,
    class: HashMap<String, String>,
    prefixes: HashMap<String, PrefixField>,
    phrases: Vec<PhraseRule>,
}

/// Pre-parsed, immutable lookup tables used by the query parser and recommender.
#[derive(Debug)]
pub(crate) struct Vocabulary {
    /// Alias map for IUCN status codes.
    pub iucn: HashMap<String, IucnStatus>,
    /// Standalone alias map for CITES designations.
    pub cites: HashMap<String, CitesAppendix>,
    /// Extended CITES alias map valid after `cites:` prefix (`i`, `1`, ...).
    pub cites_prefixed: HashMap<String, CitesAppendix>,
    /// Alias map for P.106 protection status.
    pub p106: HashMap<String, ProtectionStatus>,
    /// Boolean literals accepted in `verified:` and `p106:` prefixed values.
    pub booleans: HashMap<String, bool>,
    /// Standalone verification keywords.
    pub verified_keywords: HashMap<String, bool>,
    /// Alias map for species origin categories.
    pub species_type: HashMap<String, SpeciesOrigin>,
    /// Alias map for biological kingdoms.
    pub kingdom: HashMap<String, Kingdom>,
    /// Alias map for canonical taxonomic class names.
    pub class: HashMap<String, String>,
    /// Prefix alias table shared by parser and recommendation scoring.
    pub prefixes: HashMap<String, PrefixField>,
    /// Ordered multi-word phrase rewrite rules.
    pub phrases: Vec<PhraseRule>,
}

/// Converts a raw string-to-canonical-string map into a typed enum lookup table.
///
/// # Arguments
///
/// * `raw` - Alias-to-canonical string map read from `config/vocabulary.json`.
///
/// # Returns
///
/// A map whose values are validated enum variants of type `T`.
///
/// # Example
///
/// ```rust,ignore
/// let typed: HashMap<String, IucnStatus> = parse_enum_map(raw.iucn);
/// ```
fn parse_enum_map<T>(raw: HashMap<String, String>) -> HashMap<String, T>
where
    T: FromStr,
    T::Err: std::fmt::Debug,
{
    raw.into_iter()
        .map(|(alias, canonical)| {
            let parsed = T::from_str(&canonical).unwrap_or_else(|err| {
                panic!("vocabulary.json canonical value '{canonical}' is invalid: {err:?}")
            });
            (alias, parsed)
        })
        .collect()
}

/// Constructs [`Vocabulary`] once from the embedded `config/vocabulary.json` payload.
///
/// # Arguments
///
/// * None.
///
/// # Returns
///
/// A fully validated [`Vocabulary`] struct ready for pure read-only lookups.
///
/// # Example
///
/// ```rust,ignore
/// let vocab = build_vocabulary();
/// assert!(vocab.iucn.contains_key("kritis"));
/// ```
fn build_vocabulary() -> Vocabulary {
    let raw: RawVocabulary = serde_json::from_str(VOCAB_JSON)
        .expect("config/vocabulary.json must be valid JSON matching Vocabulary schema");

    Vocabulary {
        iucn: parse_enum_map(raw.iucn),
        cites: parse_enum_map(raw.cites),
        cites_prefixed: parse_enum_map(raw.cites_prefixed),
        p106: parse_enum_map(raw.p106),
        booleans: raw.booleans,
        verified_keywords: raw.verified_keywords,
        species_type: parse_enum_map(raw.species_type),
        kingdom: parse_enum_map(raw.kingdom),
        class: raw.class,
        prefixes: raw.prefixes,
        phrases: raw.phrases,
    }
}

/// Returns a reference to the process-wide static [`Vocabulary`] loaded once.
///
/// # Arguments
///
/// * None.
///
/// # Returns
///
/// A `'static` reference to the initialized [`Vocabulary`].
///
/// # Example
///
/// ```rust,ignore
/// let iucn = vocabulary().iucn.get("kritis").copied();
/// assert_eq!(iucn, Some(IucnStatus::Cr));
/// ```
pub(crate) fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(build_vocabulary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocabulary_loads_and_canonical_values_sync_with_enums() {
        let vocab = vocabulary();
        let raw: RawVocabulary = serde_json::from_str(VOCAB_JSON).expect("valid json");

        assert!(raw.iucn.values().all(|v| IucnStatus::from_str(v).is_ok()));
        assert!(raw.cites.values().all(|v| CitesAppendix::from_str(v).is_ok()));
        assert!(raw
            .cites_prefixed
            .values()
            .all(|v| CitesAppendix::from_str(v).is_ok()));
        assert!(raw
            .p106
            .values()
            .all(|v| ProtectionStatus::from_str(v).is_ok()));
        assert!(raw
            .species_type
            .values()
            .all(|v| SpeciesOrigin::from_str(v).is_ok()));
        assert!(raw.kingdom.values().all(|v| Kingdom::from_str(v).is_ok()));
        assert!(!vocab.prefixes.is_empty());
        assert!(!vocab.phrases.is_empty());
    }
}

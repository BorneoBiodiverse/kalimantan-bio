//! Module 3 — Synonym and Accepted Name Explorer.
//!
//! Resolves historical or alternative scientific names (synonyms) to currently
//! accepted scientific names using explicit [`SynonymRecord`] mappings and links
//! the result to platform [`Species`] records when available.

use std::collections::BTreeSet;

use kalimantanbio_shared::core::Species;

use crate::types::{NameResolution, SynonymRecord};

/// Resolves a scientific name query to its accepted name and known synonyms.
///
/// Matching is case-insensitive and ignores leading/trailing whitespace:
/// 1. If `query` matches a [`SynonymRecord::synonym_name`], resolves to its
///    `accepted_name` with `matched_as_synonym = true`.
/// 2. Otherwise, if `query` matches a [`Species::scientific_name`] or
///    [`SynonymRecord::accepted_name`], returns that accepted name with
///    `matched_as_synonym = false`.
/// 3. Returns `None` when `query` is blank or does not match any known name.
///
/// # Arguments
///
/// * `query` - The scientific name (accepted or synonym) to look up.
/// * `species` - The species dataset used to attach matching species details.
/// * `synonyms` - Explicit synonym-to-accepted-name mappings.
///
/// # Returns
///
/// `Some(NameResolution)` when the name is recognized, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// let resolved = resolve_scientific_name("Simia pygmaeus", &species, &synonyms);
/// ```
pub fn resolve_scientific_name(
    query: &str,
    species: &[Species],
    synonyms: &[SynonymRecord],
) -> Option<NameResolution> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (accepted_name, matched_as_synonym) = if let Some(record) = synonyms
        .iter()
        .find(|rec| rec.synonym_name.trim().eq_ignore_ascii_case(trimmed))
    {
        (record.accepted_name.trim().to_string(), true)
    } else if let Some(sp) = species
        .iter()
        .find(|sp| sp.scientific_name.trim().eq_ignore_ascii_case(trimmed))
    {
        (sp.scientific_name.trim().to_string(), false)
    } else if let Some(record) = synonyms
        .iter()
        .find(|rec| rec.accepted_name.trim().eq_ignore_ascii_case(trimmed))
    {
        (record.accepted_name.trim().to_string(), false)
    } else {
        return None;
    };

    let known_synonyms: BTreeSet<String> = synonyms
        .iter()
        .filter(|rec| {
            rec.accepted_name
                .trim()
                .eq_ignore_ascii_case(&accepted_name)
        })
        .map(|rec| rec.synonym_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();

    let matched_species = species
        .iter()
        .find(|sp| {
            sp.scientific_name
                .trim()
                .eq_ignore_ascii_case(&accepted_name)
        })
        .cloned();

    Some(NameResolution {
        query: trimmed.to_string(),
        accepted_name,
        matched_as_synonym,
        synonyms: known_synonyms.into_iter().collect(),
        species: matched_species,
    })
}

/// Returns a small built-in dummy synonym dataset aligned with the shared fixtures.
///
/// Intended as explicit development/demo input until a production synonym table
/// or external nomenclature file is configured.
///
/// # Returns
///
/// A vector of sample [`SynonymRecord`] entries.
///
/// # Example
///
/// ```rust,ignore
/// let dummy = dummy_synonym_records();
/// let resolved = resolve_scientific_name("Simia pygmaeus", &species, &dummy);
/// ```
pub fn dummy_synonym_records() -> Vec<SynonymRecord> {
    vec![
        SynonymRecord {
            synonym_name: "Simia pygmaeus".to_string(),
            accepted_name: "Pongo pygmaeus".to_string(),
            source_note: Some("Linnaeus, 1760 (dummy fixture)".to_string()),
        },
        SynonymRecord {
            synonym_name: "Simia satyrus".to_string(),
            accepted_name: "Pongo pygmaeus".to_string(),
            source_note: Some("Historical synonym (dummy fixture)".to_string()),
        },
        SynonymRecord {
            synonym_name: "Pongo pygmaeus abelii".to_string(),
            accepted_name: "Pongo abelii".to_string(),
            source_note: Some("Former subspecies rank (dummy fixture)".to_string()),
        },
        SynonymRecord {
            synonym_name: "Felis tigris".to_string(),
            accepted_name: "Panthera tigris".to_string(),
            source_note: Some("Linnaeus, 1758 (dummy fixture)".to_string()),
        },
        SynonymRecord {
            synonym_name: "Neofelis nebulosa diardi".to_string(),
            accepted_name: "Neofelis diardi".to_string(),
            source_note: Some("Former subspecies rank (dummy fixture)".to_string()),
        },
        SynonymRecord {
            synonym_name: "Rafflesia titan".to_string(),
            accepted_name: "Rafflesia arnoldii".to_string(),
            source_note: Some("Historical synonym (dummy fixture)".to_string()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kalimantanbio_shared::core::Taxonomy;

    fn sample_species(id: u64, name: &str) -> Species {
        Species {
            id,
            scientific_name: name.to_string(),
            common_name: String::new(),
            description: String::new(),
            species_type: "Endemic".to_string(),
            iucn: "CR".to_string(),
            cites: "-".to_string(),
            p106: "-".to_string(),
            is_verified: true,
            image_url: None,
            taxonomy: Taxonomy {
                kingdom: "Animalia".to_string(),
                kingdom_id: 1,
                phylum_division: "Chordata".to_string(),
                phylum_division_id: 2,
                class: "Mammalia".to_string(),
                class_id: 3,
                order: "Primates".to_string(),
                order_id: 4,
                family: "Hominidae".to_string(),
                family_id: 5,
                genus: "Pongo".to_string(),
                genus_id: 6,
            },
            habitats: Default::default(),
            characteristics: Default::default(),
            observation_count: 0,
            recorded_individuals_total: 0,
            latest_observation_year: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn test_resolve_synonym_to_accepted_name_and_species() {
        let species = vec![sample_species(1, "Pongo pygmaeus")];
        let synonyms = dummy_synonym_records();

        let resolved = resolve_scientific_name(" simia pygmaeus ", &species, &synonyms).unwrap();

        assert_eq!(resolved.query, "simia pygmaeus");
        assert_eq!(resolved.accepted_name, "Pongo pygmaeus");
        assert!(resolved.matched_as_synonym);
        assert_eq!(
            resolved.synonyms,
            vec!["Simia pygmaeus".to_string(), "Simia satyrus".to_string()]
        );
        assert_eq!(resolved.species.as_ref().map(|s| s.id), Some(1));
    }

    #[test]
    fn test_resolve_accepted_name_lists_synonyms() {
        let species = vec![sample_species(1, "Pongo pygmaeus")];
        let synonyms = dummy_synonym_records();

        let resolved = resolve_scientific_name("pongo pygmaeus", &species, &synonyms).unwrap();

        assert_eq!(resolved.accepted_name, "Pongo pygmaeus");
        assert!(!resolved.matched_as_synonym);
        assert_eq!(resolved.synonyms.len(), 2);
        assert!(resolved.species.is_some());
    }

    #[test]
    fn test_resolve_unknown_or_blank_returns_none() {
        let species = vec![sample_species(1, "Pongo pygmaeus")];
        let synonyms = dummy_synonym_records();

        assert!(resolve_scientific_name("   ", &species, &synonyms).is_none());
        assert!(resolve_scientific_name("Unknown species", &species, &synonyms).is_none());
    }
}

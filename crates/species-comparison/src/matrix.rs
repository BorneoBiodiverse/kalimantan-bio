//! Stage 2: Matrix assembly and column extraction.
//!
//! Provides table-level comparison matrix construction and vertical
//! attribute-column extraction for downstream pairwise and multi-species
//! analytics.

use std::collections::{BTreeSet, HashMap};

use kalimantanbio_shared::core::{Observation, Species};
use kalimantanbio_shared::taxonomy::build_taxonomy_path;

use crate::types::SpeciesAttributeRow;

/// Builds a display row for one species.
///
/// Bundles species taxonomy path, conservation classifications, and observation
/// occurrences into a [`SpeciesAttributeRow`].
///
/// # Arguments
///
/// * `species` - The target species record.
/// * `observations` - All observation records associated with the species.
///
/// # Returns
///
/// A fully populated [`SpeciesAttributeRow`].
pub(crate) fn build_attribute_row(
    species: &Species,
    observations: &[&Observation],
) -> SpeciesAttributeRow {
    let kabupaten_list: Vec<String> = observations
        .iter()
        .map(|obs| obs.kabupaten_name.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(String::from)
        .collect();

    SpeciesAttributeRow {
        species_id: species.id,
        scientific_name: species.scientific_name.clone(),
        common_name: species.common_name.clone(),
        taxonomy_path: build_taxonomy_path(&species.taxonomy),
        species_type: species.species_type.clone(),
        iucn: species.iucn.clone(),
        cites: species.cites.clone(),
        p106: species.p106.clone(),
        observation_count: species.observation_count,
        kabupaten_list,
        is_verified: species.is_verified,
    }
}

/// Assemble the comparison matrix for all selected species.
///
/// Pre-groups observations in a single pass ($O(M)$) and maps over the species
/// list in query order to assemble a [`SpeciesAttributeRow`] for each species.
///
/// # Arguments
///
/// * `species_list` - The selected species in validated query order.
/// * `all_observations` - The complete observations dataset.
///
/// # Returns
///
/// A vector of attribute rows corresponding 1:1 with `species_list`.
///
/// # Example
///
/// ```rust,ignore
/// let matrix = build_attribute_matrix(&species_refs, &all_observations);
/// assert_eq!(matrix.len(), species_refs.len());
/// ```
pub(crate) fn build_attribute_matrix(
    species_list: &[&Species],
    all_observations: &[Observation],
) -> Vec<SpeciesAttributeRow> {
    let observations_by_species = all_observations.iter().fold(
        HashMap::<u64, Vec<&Observation>>::new(),
        |mut grouped, observation| {
            grouped
                .entry(observation.species_id)
                .or_default()
                .push(observation);
            grouped
        },
    );

    species_list
        .iter()
        .map(|species| {
            let observations = observations_by_species
                .get(&species.id)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            build_attribute_row(species, observations)
        })
        .collect()
}

/// Extract a single column of attribute values across all rows in the matrix.
///
/// Used by downstream analysis functions that need column-oriented values
/// rather than full row bundles (e.g. comparing all IUCN statuses, species types,
/// or individual taxonomy ranks).
///
/// # Arguments
///
/// * `matrix` - The comparison attribute matrix.
/// * `key` - The attribute key to extract. Supported keys (case-insensitive):
///   - Conservation & metadata: `"iucn"`, `"cites"`, `"p106"`, `"species_type"`,
///     `"scientific_name"`, `"common_name"`, `"taxonomy_path"`, `"species_id"`,
///     `"observation_count"`, `"is_verified"`
///   - Canonical taxonomy ranks (parsed from `taxonomy_path`): `"kingdom"`,
///     `"phylum"` / `"phylum_division"`, `"class"`, `"order"`, `"family"`, `"genus"`
///
/// # Returns
///
/// A vector of attribute value strings for each row in the matrix. If `key` is
/// unrecognized, returns an empty vector without panicking.
///
/// # Example
///
/// ```rust,ignore
/// let iucn_statuses = extract_attribute_values(&matrix, "iucn");
/// assert_eq!(iucn_statuses.len(), matrix.len());
/// ```
pub(crate) fn extract_attribute_values(matrix: &[SpeciesAttributeRow], key: &str) -> Vec<String> {
    let normalized = key.trim().to_ascii_lowercase();
    matrix
        .iter()
        .map(|row| extract_row_attribute(row, &normalized))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// Maps canonical rank names to their 0-based depth index in `taxonomy_path`.
fn taxonomy_rank_index(key: &str) -> Option<usize> {
    match key {
        "kingdom" => Some(0),
        "phylum" | "phylum_division" => Some(1),
        "class" => Some(2),
        "order" => Some(3),
        "family" => Some(4),
        "genus" => Some(5),
        _ => None,
    }
}

/// Extract a single attribute value from one row, or `None` if the key is unknown.
fn extract_row_attribute(row: &SpeciesAttributeRow, key: &str) -> Option<String> {
    if let Some(rank_idx) = taxonomy_rank_index(key) {
        return Some(parse_taxonomy_rank(&row.taxonomy_path, rank_idx).unwrap_or_default());
    }

    match key {
        "iucn" => Some(row.iucn.clone()),
        "cites" => Some(row.cites.clone()),
        "p106" => Some(row.p106.clone()),
        "species_type" => Some(row.species_type.clone()),
        "scientific_name" => Some(row.scientific_name.clone()),
        "common_name" => Some(row.common_name.clone()),
        "taxonomy_path" => Some(row.taxonomy_path.clone()),
        "species_id" => Some(row.species_id.to_string()),
        "observation_count" => Some(row.observation_count.to_string()),
        "is_verified" => Some(row.is_verified.to_string()),
        _ => None,
    }
}

/// Parse a specific taxonomic rank segment from a rendered `taxonomy_path`.
///
/// Assumes standard `"Kingdom > Phylum > Class > Order > Family > Genus"` delimiter format.
fn parse_taxonomy_rank(taxonomy_path: &str, rank_index: usize) -> Option<String> {
    taxonomy_path
        .split(" > ")
        .nth(rank_index)
        .map(|s| s.trim().to_string())
}

#[cfg(test)]
#[path = "tests/matrix_tests.rs"]
mod tests;

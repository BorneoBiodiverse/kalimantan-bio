//! Stage 3: Shared and unique attribute analysis.
//!
//! Provides multi-species attribute comparison: identifying shared attributes across
//! all species, discovering unique attributes possessed by a single species, and
//! extracting key distinguishing characteristics sorted by analytical priority.

use std::collections::HashMap;

use crate::matrix::extract_attribute_values;
use crate::types::SpeciesAttributeRow;

/// Canonical candidate attribute keys inspected for comparative analysis.
const COMPARISON_KEYS: &[&str] = &[
    "kingdom",
    "phylum",
    "class",
    "order",
    "family",
    "genus",
    "species_type",
    "iucn",
    "cites",
    "p106",
];

/// Returns priority score for distinguishing characteristics ordering.
/// Higher value indicates higher priority (Planning Doc §6 priority:
/// iucn > species_type > family > order > class > phylum).
fn distinguishing_priority(key: &str) -> usize {
    match key {
        "iucn" => 10,
        "species_type" => 9,
        "family" => 8,
        "order" => 7,
        "class" => 6,
        "phylum" => 5,
        "kingdom" => 4,
        "genus" => 3,
        "cites" => 2,
        "p106" => 1,
        _ => 0,
    }
}

/// Check whether all values in a slice are non-empty and identical.
///
/// Returns `true` if and only if the slice is non-empty, the first element
/// is non-empty, and every subsequent element matches the first.
///
/// # Arguments
///
/// * `values` - The attribute value slice to test.
///
/// # Returns
///
/// `true` if all values are non-empty and identical; `false` otherwise.
///
/// # Example
///
/// ```rust,ignore
/// let values = vec!["Animalia".to_string(), "Animalia".to_string()];
/// assert!(is_attribute_shared(&values));
/// ```
pub(crate) fn is_attribute_shared(values: &[String]) -> bool {
    if values.is_empty() || values[0].is_empty() {
        return false;
    }
    values.windows(2).all(|w| w[0] == w[1])
}

/// Find attributes that have identical values across all compared species.
///
/// Scans canonical taxonomy and conservation/status attributes. When all species
/// share the same non-empty value, the attribute is recorded in `"key=value"` format.
///
/// # Arguments
///
/// * `matrix` - The comparison attribute matrix.
///
/// # Returns
///
/// A vector of shared attribute strings in `"key=value"` format (e.g. `"kingdom=Animalia"`).
///
/// # Example
///
/// ```rust,ignore
/// let shared = find_shared_attributes(&matrix);
/// assert!(shared.contains(&"kingdom=Animalia".to_string()));
/// ```
pub(crate) fn find_shared_attributes(matrix: &[SpeciesAttributeRow]) -> Vec<String> {
    if matrix.is_empty() {
        return Vec::new();
    }

    COMPARISON_KEYS
        .iter()
        .filter_map(|&key| {
            let values = extract_attribute_values(matrix, key);
            is_attribute_shared(&values).then(|| format!("{key}={}", values[0]))
        })
        .collect()
}

/// Find attributes whose value is uniquely possessed by exactly one species in the comparison.
///
/// For each attribute column, counts value frequencies across the matrix. If a value
/// occurs exactly once (frequency == 1), it is reported as unique to that species in
/// `"species_id:key=value"` format, preserving matrix row order.
///
/// # Arguments
///
/// * `matrix` - The comparison attribute matrix.
///
/// # Returns
///
/// A vector of unique attribute strings in `"species_id:key=value"` format
/// (e.g. `"1:species_type=Endemic"`).
///
/// # Example
///
/// ```rust,ignore
/// let unique = find_unique_attributes(&matrix);
/// ```
pub(crate) fn find_unique_attributes(matrix: &[SpeciesAttributeRow]) -> Vec<String> {
    if matrix.len() < 2 {
        return Vec::new();
    }

    COMPARISON_KEYS
        .iter()
        .flat_map(|&key| {
            let values = extract_attribute_values(matrix, key);
            if values.len() != matrix.len() {
                return Vec::new();
            }

            // Frequency of each distinct value in this column.
            let frequencies = values
                .iter()
                .filter(|value| !value.is_empty() && value.as_str() != "-")
                .fold(HashMap::<&str, usize>::new(), |mut counts, value| {
                    *counts.entry(value.as_str()).or_insert(0) += 1;
                    counts
                });

            // Keep entries that appear exactly once, in matrix row order.
            matrix
                .iter()
                .zip(&values)
                .filter(|(_, value)| frequencies.get(value.as_str()).copied() == Some(1))
                .map(|(row, value)| format!("{}:{key}={value}", row.species_id))
                .collect()
        })
        .collect()
}

/// Identify attributes that exhibit variation across species, sorted by diagnostic priority.
///
/// Attributes that vary across the compared species are formatted as
/// `"{key}: {val1} vs {val2} vs ..."` in matrix row order, prioritized by
/// analytical importance: `iucn` > `species_type` > `family` > `order` > `class` > `phylum`
/// (Planning Doc §6).
///
/// # Arguments
///
/// * `matrix` - The comparison attribute matrix.
///
/// # Returns
///
/// A vector of distinguishing characteristic strings.
///
/// # Example
///
/// ```rust,ignore
/// let diffs = find_distinguishing_characteristics(&matrix);
/// assert!(diffs.iter().any(|d| d.starts_with("iucn:")));
/// ```
pub(crate) fn find_distinguishing_characteristics(matrix: &[SpeciesAttributeRow]) -> Vec<String> {
    if matrix.len() < 2 {
        return Vec::new();
    }

    let mut characteristics: Vec<(&str, usize, String)> = COMPARISON_KEYS
        .iter()
        .filter_map(|&key| {
            let values = extract_attribute_values(matrix, key);
            // Only consider distinguishing if there is actual variation.
            (values.len() == matrix.len() && !is_attribute_shared(&values)).then(|| {
                let formatted = values.join(" vs ");
                (
                    key,
                    distinguishing_priority(key),
                    format!("{key}: {formatted}"),
                )
            })
        })
        .collect();

    // `sort_by_key` needs mutable access; the binding stays `mut` for that reason.
    characteristics.sort_by_key(|item| std::cmp::Reverse(item.1));

    characteristics
        .into_iter()
        .map(|(_, _, desc)| desc)
        .collect()
}

#[cfg(test)]
#[path = "tests/attributes_tests.rs"]
mod tests;

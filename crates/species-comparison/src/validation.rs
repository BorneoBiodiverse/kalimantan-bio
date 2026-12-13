//! Stage 1: Comparison query validation and data retrieval.
//!
//! Validates species comparison queries against bounds (2 to 10 distinct species)
//! and resolves species datasets and observations into working lookups.

use std::collections::{HashMap, HashSet};

use kalimantanbio_shared::core::{Observation, Species};
use kalimantanbio_shared::ValidationError;

use crate::types::{ComparisonQuery, DataError, QueryError};

/// Minimum number of species a comparison must request.
pub(crate) const MIN_SPECIES: usize = 2;

/// Maximum number of species a comparison may request (this is the bound the
/// module passes to the shared `validate_id_list`).
pub(crate) const MAX_SPECIES: usize = 10;

/// Reject a malformed comparison query before any species data is fetched.
///
/// The counting and duplicate rules come from the shared validation contract
/// (`kalimantanbio_shared::validation::validate_id_list`), so this module never
/// re-implements them. The shared error is translated into the module's own
/// private [`QueryError`], which callers of the public API never see.
///
/// # Arguments
///
/// * `query` - The comparison query to validate.
///
/// # Returns
///
/// `Ok(())` for a query holding 2 to 10 distinct species ids, otherwise the
/// matching [`QueryError`].
pub(crate) fn validate_query(query: &ComparisonQuery) -> Result<(), QueryError> {
    match kalimantanbio_shared::validation::validate_id_list(
        &query.species_ids,
        MIN_SPECIES,
        MAX_SPECIES,
    ) {
        Ok(()) => Ok(()),
        Err(ValidationError::TooFewItems { .. }) => Err(QueryError::TooFewSpecies),
        Err(ValidationError::TooManyItems { .. }) => Err(QueryError::TooManySpecies),
        Err(ValidationError::DuplicateIds) => Err(QueryError::DuplicateId),
        Err(other) => unreachable!("validate_id_list cannot return {other}"),
    }
}

/// Resolve the requested species ids against the provided dataset.
///
/// Reads only from the slice it is given — no implicit fetching, no database
/// access (planning §19.4). The order of the result follows the order of
/// `ids`, so the comparison matrix stays in the order the caller asked for.
///
/// # Arguments
///
/// * `ids` - The species ids to resolve, already validated by [`validate_query`].
/// * `all_species` - The species dataset to look the ids up in.
///
/// # Returns
///
/// Borrowed references to the matched species, or [`DataError::SpeciesNotFound`]
/// carrying the first id that has no match.
pub(crate) fn fetch_species_by_ids<'a>(
    ids: &[u64],
    all_species: &'a [Species],
) -> Result<Vec<&'a Species>, DataError> {
    ids.iter()
        .map(|id| {
            all_species
                .iter()
                .find(|species| species.id == *id)
                .ok_or(DataError::SpeciesNotFound(*id))
        })
        .collect()
}

/// Collect every observation record belonging to one species.
///
/// An empty result is **not** an error: a species may legitimately have no
/// observations yet, and downstream distribution scoring already treats an
/// empty regency set as a score of `0.0` (planning §15 edge cases).
///
/// # Arguments
///
/// * `species_id` - The species whose observations are wanted.
/// * `all_observations` - The observation dataset to filter.
///
/// # Returns
///
/// Borrowed references to the matching observations, possibly empty.
pub(crate) fn fetch_observations_for_species(
    species_id: u64,
    all_observations: &[Observation],
) -> Vec<&Observation> {
    all_observations
        .iter()
        .filter(|observation| observation.species_id == species_id)
        .collect()
}

/// Collect the distinct regency (kabupaten) ids from one species' observations.
///
/// Several observations usually fall in the same regency, so the result is a
/// set: ten sightings spread over two regencies collapse to a two-element set
/// such as `{6201, 6202}`. That set is exactly what the geographic (Jaccard)
/// dimension of pair scoring consumes.
///
/// # Arguments
///
/// * `observations` - The observations belonging to a single species.
///
/// # Returns
///
/// The distinct regency ids, empty when the species has no observations.
pub(crate) fn build_kabupaten_set(observations: &[&Observation]) -> HashSet<u64> {
    observations
        .iter()
        .map(|observation| observation.kabupaten_id)
        .collect()
}

/// Map every selected species to the set of regencies it was observed in.
///
/// The pair-scoring stage needs one regency set per species; building them all
/// in one pass keeps the pipeline from rescanning the observation dataset for
/// every comparison.
///
/// # Arguments
///
/// * `species_list` - The species selected by the (already validated) query.
/// * `all_observations` - The full observation dataset.
///
/// # Returns
///
/// A map from species id to its distinct regency ids. A species with no
/// observations maps to an empty set rather than being omitted, so callers can
/// look it up without a fallback branch.
pub(crate) fn build_observations_map(
    species_list: &[&Species],
    all_observations: &[Observation],
) -> HashMap<u64, HashSet<u64>> {
    species_list
        .iter()
        .map(|species| {
            let observations = fetch_observations_for_species(species.id, all_observations);
            (species.id, build_kabupaten_set(&observations))
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/validation_tests.rs"]
mod tests;

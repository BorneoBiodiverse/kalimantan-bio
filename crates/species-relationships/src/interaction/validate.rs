//! Snapshot-level assertion graph validation.
//!
//! Used on seeded data and in contract tests. Runtime handlers may also call
//! it per request when the assertion set is small; it never mutates input.

use std::collections::{HashMap, HashSet};

use kalimantanbio_shared::text::normalize_text;

use crate::error::ExplorerError;
use crate::types::{AssertionStatus, InteractionSnapshot, InteractionType};

/// Validate the assertion graph in a snapshot.
///
/// Rejects self-loops, unknown species or interaction types, direction
/// mismatches, and duplicate active assertions. Deactivated interaction types
/// remain valid for historical assertions; only new revisions reject them.
///
/// # Arguments
///
/// * `snapshot` - Species, assertions, and interaction types to check.
///
/// # Returns
///
/// `Ok(())`, or [`ExplorerError::InvalidDataset`] naming the first offending
/// assertion.
///
/// # Example
///
/// ```rust,ignore
/// validate_snapshot(&seed_snapshot)?;
/// ```
pub fn validate_snapshot(snapshot: &InteractionSnapshot) -> Result<(), ExplorerError> {
    let species: HashSet<u64> = snapshot.species.iter().map(|species| species.id).collect();
    let types: HashMap<i64, &InteractionType> = snapshot
        .interaction_types
        .iter()
        .map(|interaction_type| (interaction_type.id, interaction_type))
        .collect();
    let mut active = HashSet::new();

    for assertion in &snapshot.assertions {
        if assertion.subject_id == assertion.object_id {
            return Err(invalid(format!(
                "assertion {} is a self-loop",
                assertion.id
            )));
        }
        if !species.contains(&assertion.subject_id) {
            return Err(invalid(format!(
                "assertion {} references unknown subject species {}",
                assertion.id, assertion.subject_id
            )));
        }
        if !species.contains(&assertion.object_id) {
            return Err(invalid(format!(
                "assertion {} references unknown object species {}",
                assertion.id, assertion.object_id
            )));
        }
        let Some(interaction_type) = types.get(&assertion.interaction_type_id) else {
            return Err(invalid(format!(
                "assertion {} references unknown interaction type {}",
                assertion.id, assertion.interaction_type_id
            )));
        };
        if interaction_type.default_direction != assertion.direction {
            return Err(invalid(format!(
                "assertion {} direction does not match interaction type '{}'",
                assertion.id, interaction_type.code
            )));
        }

        if assertion.status == AssertionStatus::Active {
            let key = (
                assertion.subject_id,
                assertion.object_id,
                assertion.interaction_type_id,
                locality_key(assertion.evidence.locality.as_deref()),
            );
            if !active.insert(key) {
                return Err(invalid(format!(
                    "assertion {} duplicates an active assertion for the same pair, type, and locality",
                    assertion.id
                )));
            }
        }
    }

    Ok(())
}

fn locality_key(locality: Option<&str>) -> String {
    locality.map(normalize_text).unwrap_or_default()
}

fn invalid(message: impl Into<String>) -> ExplorerError {
    ExplorerError::InvalidDataset(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures;

    #[test]
    fn accepts_seed_scenario() {
        assert_eq!(
            validate_snapshot(&test_fixtures::interaction_scenario()),
            Ok(())
        );
    }

    #[test]
    fn rejects_self_loop() {
        let mut snapshot = test_fixtures::interaction_scenario();
        let subject = snapshot.assertions[0].subject_id;
        snapshot.assertions[0].object_id = subject;

        assert!(matches!(
            validate_snapshot(&snapshot),
            Err(ExplorerError::InvalidDataset(_))
        ));
    }

    #[test]
    fn rejects_unknown_species_and_type() {
        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot.assertions[0].object_id = 99;
        assert!(matches!(
            validate_snapshot(&snapshot),
            Err(ExplorerError::InvalidDataset(_))
        ));

        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot.assertions[0].interaction_type_id = 99;
        assert!(matches!(
            validate_snapshot(&snapshot),
            Err(ExplorerError::InvalidDataset(_))
        ));
    }

    #[test]
    fn rejects_direction_mismatch() {
        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot.assertions[0].direction = crate::types::Direction::Undirected;

        assert!(matches!(
            validate_snapshot(&snapshot),
            Err(ExplorerError::InvalidDataset(_))
        ));
    }

    #[test]
    fn allows_inactive_type_on_historical_assertion() {
        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot.interaction_types[0].is_active = false;

        assert_eq!(validate_snapshot(&snapshot), Ok(()));
    }

    #[test]
    fn rejects_duplicate_active_assertion() {
        let mut snapshot = test_fixtures::interaction_scenario();
        let mut duplicate = snapshot.assertions[0].clone();
        duplicate.id = 99;
        duplicate.evidence.locality = Some("  gunung   palung ".to_string());
        snapshot.assertions.push(duplicate);

        assert!(matches!(
            validate_snapshot(&snapshot),
            Err(ExplorerError::InvalidDataset(_))
        ));
    }

    #[test]
    fn allows_same_pair_with_different_locality() {
        let mut snapshot = test_fixtures::interaction_scenario();
        let mut other = snapshot.assertions[0].clone();
        other.id = 99;
        other.evidence.locality = Some("Kinabalu".to_string());
        snapshot.assertions.push(other);

        assert_eq!(validate_snapshot(&snapshot), Ok(()));
    }
}

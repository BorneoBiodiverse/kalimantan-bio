//! Public revision functions: proposal validation and pure application.
//!
//! Community members propose corrections to a species' relationship evidence
//! (`habitats` / `characteristics`). The api-server adapter owns HTTP parsing,
//! timestamps, persistence, and locking; this module only validates proposals
//! and folds approved revisions into a new snapshot.

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::text::normalize_text;

use crate::error::ExplorerError;
use crate::types::{RelationshipRevision, RevisionAction, RevisionField, RevisionStatus};

/// Maximum length of a revision value, in characters.
pub(crate) const VALUE_MAX_CHARS: usize = 80;
/// Minimum length of a revision reason, in characters.
pub(crate) const REASON_MIN_CHARS: usize = 10;
/// Maximum length of a revision reason, in characters.
pub(crate) const REASON_MAX_CHARS: usize = 500;
/// Maximum length of a citation URL, in characters.
pub(crate) const CITATION_MAX_CHARS: usize = 300;

/// Validate a pending proposal against the current snapshot.
///
/// Pure: reads only its arguments. The api-server normalizes `value` and
/// trims `reason` before building the revision; this function re-checks
/// the contract.
///
/// # Arguments
///
/// * `revision` - The proposal to validate (state must be set by the caller).
/// * `species` - The current snapshot.
///
/// # Returns
///
/// `Ok(())`, or [`ExplorerError::SpeciesNotFound`] /
/// [`ExplorerError::InvalidRevision`] with an actionable message.
///
/// # Example
///
/// ```rust,ignore
/// let ok = validate_revision(&proposal, &snapshot).is_ok();
/// ```
pub fn validate_revision(
    revision: &RelationshipRevision,
    species: &[Species],
) -> Result<(), ExplorerError> {
    if !species.iter().any(|s| s.id == revision.species_id) {
        return Err(ExplorerError::SpeciesNotFound(revision.species_id));
    }
    let value = normalize_text(&revision.value);
    if value.is_empty() {
        return Err(ExplorerError::InvalidRevision(
            "value is empty after normalization".to_string(),
        ));
    }
    if value.chars().count() > VALUE_MAX_CHARS {
        return Err(ExplorerError::InvalidRevision(format!(
            "value exceeds {VALUE_MAX_CHARS} characters"
        )));
    }
    let reason_len = revision.reason.trim().chars().count();
    if !(REASON_MIN_CHARS..=REASON_MAX_CHARS).contains(&reason_len) {
        return Err(ExplorerError::InvalidRevision(format!(
            "reason must be {REASON_MIN_CHARS}..={REASON_MAX_CHARS} characters"
        )));
    }
    if let Some(url) = revision.citation_url.as_deref() {
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"));
        let has_host = rest.is_some_and(|tail| {
            let host = tail.split(['/', '?', '#']).next().unwrap_or("");
            !host.is_empty()
        });
        let has_whitespace = url.chars().any(char::is_whitespace);
        if !has_host || has_whitespace || url.chars().count() > CITATION_MAX_CHARS {
            return Err(ExplorerError::InvalidRevision(format!(
                "citation_url must be an http(s) URL of at most {CITATION_MAX_CHARS} characters"
            )));
        }
    }
    Ok(())
}

/// Build a new snapshot with one revision applied.
///
/// Pure and idempotent: adding an existing value or removing an absent
/// value succeeds without changing the set. `input` is never mutated.
///
/// # Arguments
///
/// * `input` - The current snapshot.
/// * `revision` - The approved revision to apply.
///
/// # Returns
///
/// A new `Vec<Species>`, or [`ExplorerError::SpeciesNotFound`].
///
/// # Example
///
/// ```rust,ignore
/// let next = apply_revision(&snapshot, &approved)?;
/// ```
pub fn apply_revision(
    input: &[Species],
    revision: &RelationshipRevision,
) -> Result<Vec<Species>, ExplorerError> {
    if !input.iter().any(|s| s.id == revision.species_id) {
        return Err(ExplorerError::SpeciesNotFound(revision.species_id));
    }
    let normalized = normalize_text(&revision.value);
    if normalized.is_empty() {
        return Err(ExplorerError::InvalidRevision(
            "value is empty after normalization".to_string(),
        ));
    }
    let mut output = input.to_vec();
    for species in output.iter_mut() {
        if species.id != revision.species_id {
            continue;
        }
        match (revision.field, revision.action) {
            (RevisionField::Habitat, RevisionAction::Add) => {
                species.habitats.insert(normalized.clone());
            }
            (RevisionField::Habitat, RevisionAction::Remove) => {
                species.habitats.remove(&normalized);
            }
            (RevisionField::Characteristic, RevisionAction::Add) => {
                species.characteristics.insert(normalized.clone());
            }
            (RevisionField::Characteristic, RevisionAction::Remove) => {
                species.characteristics.remove(&normalized);
            }
        }
    }
    Ok(output)
}

/// Fold all approved revisions (sorted by id) over a base snapshot.
///
/// Deterministic composition used by both approval and startup. Revisions
/// whose species no longer exists are skipped (the api-server logs them).
///
/// # Arguments
///
/// * `input` - The base snapshot (database or fixture).
/// * `revisions` - The full revision list; only `Approved` entries apply.
///
/// # Returns
///
/// The folded snapshot (a clone of `input` when nothing applies).
///
/// # Example
///
/// ```rust,ignore
/// let snapshot = apply_approved_revisions(&base, &store.revisions);
/// ```
pub fn apply_approved_revisions(
    input: &[Species],
    revisions: &[RelationshipRevision],
) -> Vec<Species> {
    let mut approved: Vec<&RelationshipRevision> = revisions
        .iter()
        .filter(|r| r.status == RevisionStatus::Approved)
        .collect();
    approved.sort_by_key(|r| r.id);
    approved
        .into_iter()
        .fold(input.to_vec(), |species, revision| {
            apply_revision(&species, revision).unwrap_or(species)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPECIES_JSON: &str = r#"{
        "id": 1,
        "scientific_name": "Species synthetica",
        "common_name": "Synthetic species",
        "description": "",
        "species_type": "native",
        "iucn": "-",
        "cites": "-",
        "p106": "-",
        "is_verified": true,
        "image_url": null,
        "taxonomy": {
            "kingdom": "animalia",
            "kingdom_id": 1,
            "phylum_division": "chordata",
            "phylum_division_id": 2,
            "class": "mammalia",
            "class_id": 3,
            "order": "primates",
            "order_id": 4,
            "family": "hominidae",
            "family_id": 5,
            "genus": "pongo",
            "genus_id": 6
        },
        "habitats": ["wetland"],
        "characteristics": ["woody"],
        "observation_count": 0,
        "recorded_individuals_total": 0,
        "latest_observation_year": null,
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    }"#;

    fn species(id: u64) -> Species {
        let mut value: serde_json::Value = serde_json::from_str(SPECIES_JSON).unwrap();
        value["id"] = serde_json::json!(id);
        serde_json::from_value(value).unwrap()
    }

    fn snapshot() -> Vec<Species> {
        vec![species(1), species(2)]
    }

    fn revision(id: u64, field: RevisionField, action: RevisionAction) -> RelationshipRevision {
        RelationshipRevision {
            id,
            species_id: 1,
            field,
            action,
            value: "mangrove".to_string(),
            reason: "IUCN lists mangrove habitat for this species.".to_string(),
            citation_url: Some("https://www.iucnredlist.org/".to_string()),
            status: RevisionStatus::Pending,
            submitted_at: Some(1_767_250_000),
            reviewed_at: None,
            review_note: None,
        }
    }

    #[test]
    fn validate_approves_minimal_proposal() {
        let proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        assert_eq!(validate_revision(&proposal, &snapshot()), Ok(()));
    }

    #[test]
    fn validate_rejects_unknown_species() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.species_id = 999;
        assert_eq!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::SpeciesNotFound(999))
        );
    }

    #[test]
    fn validate_rejects_bad_reason() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.reason = "short".to_string();
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.reason = "x".repeat(REASON_MAX_CHARS + 1);
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_rejects_bad_value_and_citation() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);

        proposal.value = "   ".to_string();
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.value = "x".repeat(VALUE_MAX_CHARS + 1);
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.value = "mangrove".to_string();
        proposal.citation_url = Some("ftp://example.com".to_string());
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.citation_url = Some(format!("https://example.com/{}", "x".repeat(300)));
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn apply_adds_habitat_to_target_species_only() {
        let input = snapshot();
        let proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);

        let output = apply_revision(&input, &proposal).unwrap();

        assert!(output[0].habitats.contains("mangrove"));
        assert_eq!(output[1], input[1]);
        assert!(!input[0].habitats.contains("mangrove"));
    }

    #[test]
    fn apply_is_idempotent() {
        let proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        let once = apply_revision(&snapshot(), &proposal).unwrap();
        let twice = apply_revision(&once, &proposal).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn apply_removes_value() {
        let input = vec![{
            let mut s = species(1);
            s.habitats.insert("mangrove".to_string());
            s
        }];
        let proposal = revision(1, RevisionField::Habitat, RevisionAction::Remove);

        let output = apply_revision(&input, &proposal).unwrap();
        assert!(!output[0].habitats.contains("mangrove"));

        let again = apply_revision(&output, &proposal).unwrap();
        assert_eq!(output, again);
    }

    #[test]
    fn apply_errors_on_missing_species() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.species_id = 999;
        assert_eq!(
            apply_revision(&snapshot(), &proposal),
            Err(ExplorerError::SpeciesNotFound(999))
        );
    }

    #[test]
    fn fold_applies_only_approved_sorted_by_id() {
        let mut add = revision(10, RevisionField::Habitat, RevisionAction::Add);
        add.status = RevisionStatus::Approved;
        let mut remove = revision(20, RevisionField::Habitat, RevisionAction::Remove);
        remove.status = RevisionStatus::Approved;
        let mut pending = revision(5, RevisionField::Habitat, RevisionAction::Add);
        pending.status = RevisionStatus::Pending;

        let input = snapshot();
        let output = apply_approved_revisions(&input, &[remove.clone(), pending, add.clone()]);

        // id 10 adds, id 20 removes → final state has no mangrove.
        assert!(!output[0].habitats.contains("mangrove"));
        assert!(!input[0].habitats.contains("mangrove"));

        let again = apply_approved_revisions(&input, &[add, remove]);
        assert_eq!(output, again);
    }

    #[test]
    fn fold_skips_revisions_for_vanished_species() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.species_id = 999;
        proposal.status = RevisionStatus::Approved;

        assert_eq!(
            apply_approved_revisions(&snapshot(), &[proposal]),
            snapshot()
        );
    }

    #[test]
    fn validate_rejects_empty_host_citation() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.citation_url = Some("https://".to_string());
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.citation_url = Some("https://example.com/with space".to_string());
        assert!(matches!(
            validate_revision(&proposal, &snapshot()),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn apply_revision_normalizes_value() {
        let mut proposal = revision(1, RevisionField::Habitat, RevisionAction::Add);
        proposal.value = "  Peat   Swamp ".to_string();

        let added = apply_revision(&snapshot(), &proposal).unwrap();
        assert!(added[0].habitats.contains("peat swamp"));

        proposal.action = RevisionAction::Remove;
        proposal.value = "PEAT SWAMP".to_string();
        let removed = apply_revision(&added, &proposal).unwrap();
        assert!(!removed[0].habitats.contains("peat swamp"));
    }
}

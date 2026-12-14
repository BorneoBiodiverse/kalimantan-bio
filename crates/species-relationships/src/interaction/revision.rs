//! Interaction revision validation and pure application.
//!
//! A revision targets one species-to-species assertion, never a species
//! attribute. `add` creates an assertion, `update` replaces its evidence
//! and/or confidence, and `retract` marks it `Retracted`. Every function is
//! pure; the adapter owns ids, timestamps, persistence, and transactions.

use kalimantanbio_shared::text::normalize_text;
use serde::{Deserialize, Serialize};

use crate::error::ExplorerError;
use crate::revision::{CITATION_MAX_CHARS, REASON_MAX_CHARS, REASON_MIN_CHARS};
use crate::types::{
    AssertionStatus, Direction, EvidenceBasis, InteractionAssertion, InteractionConfidence,
    InteractionEvidence, InteractionSnapshot, InteractionType, RevisionStatus, SpeciesId,
};

/// Maximum length of a locality label, in characters.
pub(crate) const LOCALITY_MAX_CHARS: usize = 200;
/// Maximum length of a free-form observation date, in characters.
pub(crate) const OBSERVED_AT_MAX_CHARS: usize = 64;
/// Maximum length of an evidence source reference, in characters.
pub(crate) const SOURCE_MAX_CHARS: usize = 500;
/// Maximum length of a strength unit, in characters.
pub(crate) const UNIT_MAX_CHARS: usize = 40;

/// Mutation an interaction revision applies to the assertion graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevisionAction {
    /// Create a new assertion.
    Add,
    /// Replace evidence and/or confidence on an existing assertion.
    Update,
    /// Mark an existing assertion as retracted.
    Retract,
}

/// A proposed interaction revision, before resolution against the snapshot.
///
/// `add` requires the species pair, type, direction, and evidence. `update`
/// and `retract` require `assertion_id`; any species/type/direction they also
/// send must match the referenced assertion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevisionProposal {
    /// Target assertion; required for `update`/`retract`, forbidden for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assertion_id: Option<u64>,
    /// Assertion subject; required for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_species_id: Option<SpeciesId>,
    /// Assertion object; required for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_species_id: Option<SpeciesId>,
    /// Interaction vocabulary row; required for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction_type_id: Option<i64>,
    /// Assertion direction; required for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Mutation to apply.
    pub action: RevisionAction,
    /// Evidence and provenance; required for `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<InteractionEvidence>,
    /// Optional confidence override; defaults from the evidence basis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<InteractionConfidence>,
    /// Public justification (10–500 characters, trimmed).
    pub reason: String,
    /// Optional source URL (`http`/`https`, at most 300 characters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation_url: Option<String>,
}

/// A revision resolved against the snapshot, ready to store or apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevisionTarget {
    /// Target assertion; `None` for `add`, `Some` for `update`/`retract`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assertion_id: Option<u64>,
    /// Resolved subject species.
    pub subject_species_id: SpeciesId,
    /// Resolved object species.
    pub object_species_id: SpeciesId,
    /// Resolved interaction vocabulary row.
    pub interaction_type_id: i64,
    /// Resolved direction.
    pub direction: Direction,
    /// Mutation to apply.
    pub action: RevisionAction,
    /// Evidence to write; `None` keeps the current evidence on `update`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<InteractionEvidence>,
    /// Confidence to write; `None` keeps the current value on `update`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<InteractionConfidence>,
}

/// A stored interaction revision row (audit envelope around [`RevisionTarget`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionRevision {
    /// Monotonic revision id, assigned by the adapter.
    pub id: u64,
    /// Resolved revision payload.
    pub target: RevisionTarget,
    /// Public justification.
    pub reason: String,
    /// Optional source URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation_url: Option<String>,
    /// Moderation state.
    pub status: RevisionStatus,
    /// Unix seconds, stamped by the adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_at: Option<u64>,
    /// Unix seconds of the review decision, stamped by the adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<u64>,
    /// Optional owner note on rejection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_note: Option<String>,
}

/// Validate a proposal and resolve it against the current snapshot.
///
/// # Arguments
///
/// * `snapshot` - Species, assertions, and interaction types in scope.
/// * `proposal` - The untrusted revision payload.
///
/// # Returns
///
/// A fully resolved [`RevisionTarget`], or [`ExplorerError::InvalidRevision`] /
/// [`ExplorerError::SpeciesNotFound`] / [`ExplorerError::RevisionNotFound`].
///
/// # Example
///
/// ```rust,ignore
/// let target = validate_revision(&snapshot, &proposal)?;
/// ```
pub fn validate_revision(
    snapshot: &InteractionSnapshot,
    proposal: &RevisionProposal,
) -> Result<RevisionTarget, ExplorerError> {
    check_reason(&proposal.reason)?;
    check_citation(proposal.citation_url.as_deref())?;

    match proposal.action {
        RevisionAction::Add => validate_add(snapshot, proposal),
        RevisionAction::Update | RevisionAction::Retract => validate_existing(snapshot, proposal),
    }
}

/// Apply one resolved revision to a snapshot.
///
/// Pure and idempotent: a duplicate `add` is a no-op, a repeated `update`
/// rewrites the same fields, and a repeated `retract` keeps the assertion
/// retracted. Species data is never modified. Missing species or assertions
/// make the call a no-op.
///
/// # Arguments
///
/// * `snapshot` - The current snapshot.
/// * `target` - A revision target, usually produced by [`validate_revision`].
///
/// # Returns
///
/// A new snapshot; the input is never mutated.
///
/// # Example
///
/// ```rust,ignore
/// let next = apply_revision(&snapshot, &target);
/// ```
pub fn apply_revision(
    snapshot: &InteractionSnapshot,
    target: &RevisionTarget,
) -> InteractionSnapshot {
    let mut output = snapshot.clone();

    if !has_species(&output, target.subject_species_id)
        || !has_species(&output, target.object_species_id)
    {
        return output;
    }

    match target.action {
        RevisionAction::Add => {
            let Some(evidence) = target.evidence.clone() else {
                return output;
            };
            if has_duplicate(
                &output,
                target.subject_species_id,
                target.object_species_id,
                target.interaction_type_id,
                evidence.locality.as_deref(),
                None,
            ) {
                return output;
            }
            let next_id = output
                .assertions
                .iter()
                .map(|assertion| assertion.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            output.assertions.push(InteractionAssertion {
                id: next_id,
                subject_id: target.subject_species_id,
                object_id: target.object_species_id,
                interaction_type_id: target.interaction_type_id,
                direction: target.direction,
                confidence: target
                    .confidence
                    .unwrap_or_else(|| default_confidence(evidence.basis)),
                evidence,
                status: AssertionStatus::Active,
            });
        }
        RevisionAction::Update => {
            let Some(id) = target.assertion_id else {
                return output;
            };
            let Some(assertion) = output.assertions.iter_mut().find(|assertion| {
                assertion.id == id && assertion.status == AssertionStatus::Active
            }) else {
                return output;
            };
            if let Some(evidence) = &target.evidence {
                assertion.evidence = evidence.clone();
            }
            if let Some(confidence) = target.confidence {
                assertion.confidence = confidence;
            }
        }
        RevisionAction::Retract => {
            let Some(id) = target.assertion_id else {
                return output;
            };
            if let Some(assertion) = output
                .assertions
                .iter_mut()
                .find(|assertion| assertion.id == id)
            {
                assertion.status = AssertionStatus::Retracted;
            }
        }
    }

    output
}

/// Fold all approved revisions (sorted by id) over a base snapshot.
///
/// Revisions whose species or assertion no longer exist are skipped, which
/// mirrors the database approval path. Composition is deterministic and
/// idempotent for replay.
///
/// # Arguments
///
/// * `snapshot` - The base snapshot.
/// * `revisions` - The full revision list; only `Approved` entries apply.
///
/// # Returns
///
/// The folded snapshot (a clone of `snapshot` when nothing applies).
///
/// # Example
///
/// ```rust,ignore
/// let next = apply_approved_revisions(&base, &revisions);
/// ```
pub fn apply_approved_revisions(
    snapshot: &InteractionSnapshot,
    revisions: &[InteractionRevision],
) -> InteractionSnapshot {
    let mut approved: Vec<&InteractionRevision> = revisions
        .iter()
        .filter(|revision| revision.status == RevisionStatus::Approved)
        .collect();
    approved.sort_by_key(|revision| revision.id);
    approved
        .into_iter()
        .fold(snapshot.clone(), |current, revision| {
            apply_revision(&current, &revision.target)
        })
}

/// Default confidence tier for an observed evidence basis.
///
/// Used when an `add` revision omits `confidence`. `Inferred` bases always
/// produce [`InteractionConfidence::Inferred`], never a higher tier.
///
/// # Arguments
///
/// * `basis` - Evidence basis of the assertion.
///
/// # Returns
///
/// The default confidence tier.
///
/// # Example
///
/// ```rust
/// use species_relationships::interaction::default_confidence;
/// use species_relationships::types::{EvidenceBasis, InteractionConfidence};
///
/// assert_eq!(
///     default_confidence(EvidenceBasis::Literature),
///     InteractionConfidence::Medium
/// );
/// ```
pub fn default_confidence(basis: EvidenceBasis) -> InteractionConfidence {
    match basis {
        EvidenceBasis::PreservedSpecimen => InteractionConfidence::High,
        EvidenceBasis::HumanObservation | EvidenceBasis::MachineObservation => {
            InteractionConfidence::Medium
        }
        EvidenceBasis::Literature => InteractionConfidence::Medium,
        EvidenceBasis::LocalKnowledge => InteractionConfidence::Low,
        EvidenceBasis::Inferred => InteractionConfidence::Inferred,
    }
}

fn validate_add(
    snapshot: &InteractionSnapshot,
    proposal: &RevisionProposal,
) -> Result<RevisionTarget, ExplorerError> {
    if proposal.assertion_id.is_some() {
        return Err(invalid("add must not reference an assertion_id"));
    }
    let subject = proposal
        .subject_species_id
        .ok_or_else(|| invalid("add requires subject_species_id"))?;
    let object = proposal
        .object_species_id
        .ok_or_else(|| invalid("add requires object_species_id"))?;
    let type_id = proposal
        .interaction_type_id
        .ok_or_else(|| invalid("add requires interaction_type_id"))?;
    let direction = proposal
        .direction
        .ok_or_else(|| invalid("add requires direction"))?;
    let evidence = proposal
        .evidence
        .clone()
        .ok_or_else(|| invalid("add requires evidence"))?;

    if subject == object {
        return Err(invalid(
            "subject_species_id and object_species_id must differ",
        ));
    }
    ensure_species(snapshot, subject)?;
    ensure_species(snapshot, object)?;
    let interaction_type = active_type(snapshot, type_id)?;
    ensure_direction(interaction_type, direction)?;
    check_evidence(&evidence)?;

    if has_duplicate(
        snapshot,
        subject,
        object,
        type_id,
        evidence.locality.as_deref(),
        None,
    ) {
        return Err(invalid(
            "an active assertion already exists for this subject, object, type, and locality",
        ));
    }

    Ok(RevisionTarget {
        assertion_id: None,
        subject_species_id: subject,
        object_species_id: object,
        interaction_type_id: type_id,
        direction,
        action: RevisionAction::Add,
        evidence: Some(evidence),
        confidence: proposal.confidence,
    })
}

fn validate_existing(
    snapshot: &InteractionSnapshot,
    proposal: &RevisionProposal,
) -> Result<RevisionTarget, ExplorerError> {
    let id = proposal
        .assertion_id
        .ok_or_else(|| invalid("update and retract require assertion_id"))?;
    let assertion = snapshot
        .assertions
        .iter()
        .find(|assertion| assertion.id == id)
        .ok_or(ExplorerError::RevisionNotFound(id))?;

    if assertion.status != AssertionStatus::Active {
        return Err(invalid(format!("assertion {id} is not active")));
    }
    ensure_species(snapshot, assertion.subject_id)?;
    ensure_species(snapshot, assertion.object_id)?;
    ensure_matches(proposal, assertion)?;

    let evidence = match proposal.action {
        RevisionAction::Update => {
            if let Some(evidence) = &proposal.evidence {
                check_evidence(evidence)?;
                Some(evidence.clone())
            } else {
                None
            }
        }
        RevisionAction::Retract => {
            if proposal.evidence.is_some() {
                return Err(invalid("retract must not carry evidence"));
            }
            None
        }
        RevisionAction::Add => unreachable!("validated by the caller"),
    };

    if let Some(evidence) = &evidence {
        if has_duplicate(
            snapshot,
            assertion.subject_id,
            assertion.object_id,
            assertion.interaction_type_id,
            evidence.locality.as_deref(),
            Some(id),
        ) {
            return Err(invalid(
                "an active assertion already exists for this subject, object, type, and locality",
            ));
        }
    }

    Ok(RevisionTarget {
        assertion_id: Some(id),
        subject_species_id: assertion.subject_id,
        object_species_id: assertion.object_id,
        interaction_type_id: assertion.interaction_type_id,
        direction: assertion.direction,
        action: proposal.action,
        evidence,
        confidence: proposal.confidence,
    })
}

fn ensure_matches(
    proposal: &RevisionProposal,
    assertion: &InteractionAssertion,
) -> Result<(), ExplorerError> {
    if proposal
        .subject_species_id
        .is_some_and(|value| value != assertion.subject_id)
    {
        return Err(invalid(
            "subject_species_id does not match the referenced assertion",
        ));
    }
    if proposal
        .object_species_id
        .is_some_and(|value| value != assertion.object_id)
    {
        return Err(invalid(
            "object_species_id does not match the referenced assertion",
        ));
    }
    if proposal
        .interaction_type_id
        .is_some_and(|value| value != assertion.interaction_type_id)
    {
        return Err(invalid(
            "interaction_type_id does not match the referenced assertion",
        ));
    }
    if proposal
        .direction
        .is_some_and(|value| value != assertion.direction)
    {
        return Err(invalid("direction does not match the referenced assertion"));
    }
    Ok(())
}

fn ensure_species(snapshot: &InteractionSnapshot, id: SpeciesId) -> Result<(), ExplorerError> {
    if has_species(snapshot, id) {
        Ok(())
    } else {
        Err(ExplorerError::SpeciesNotFound(id))
    }
}

fn has_species(snapshot: &InteractionSnapshot, id: SpeciesId) -> bool {
    snapshot.species.iter().any(|species| species.id == id)
}

fn active_type(snapshot: &InteractionSnapshot, id: i64) -> Result<&InteractionType, ExplorerError> {
    let interaction_type = snapshot
        .interaction_types
        .iter()
        .find(|interaction_type| interaction_type.id == id)
        .ok_or_else(|| invalid(format!("interaction type {id} does not exist")))?;
    if !interaction_type.is_active {
        return Err(invalid(format!(
            "interaction type '{}' is not active",
            interaction_type.code
        )));
    }
    Ok(interaction_type)
}

fn ensure_direction(
    interaction_type: &InteractionType,
    direction: Direction,
) -> Result<(), ExplorerError> {
    if interaction_type.default_direction == direction {
        Ok(())
    } else {
        Err(invalid(format!(
            "direction must be '{}' for interaction type '{}'",
            direction_label(interaction_type.default_direction),
            interaction_type.code
        )))
    }
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Directed => "directed",
        Direction::Undirected => "undirected",
    }
}

fn has_duplicate(
    snapshot: &InteractionSnapshot,
    subject: SpeciesId,
    object: SpeciesId,
    type_id: i64,
    locality: Option<&str>,
    exclude: Option<u64>,
) -> bool {
    let locality = locality_key(locality);
    snapshot.assertions.iter().any(|assertion| {
        Some(assertion.id) != exclude
            && assertion.status == AssertionStatus::Active
            && assertion.subject_id == subject
            && assertion.object_id == object
            && assertion.interaction_type_id == type_id
            && locality_key(assertion.evidence.locality.as_deref()) == locality
    })
}

fn locality_key(locality: Option<&str>) -> String {
    locality.map(normalize_text).unwrap_or_default()
}

fn check_reason(reason: &str) -> Result<(), ExplorerError> {
    let length = reason.trim().chars().count();
    if !(REASON_MIN_CHARS..=REASON_MAX_CHARS).contains(&length) {
        return Err(invalid(format!(
            "reason must be {REASON_MIN_CHARS}..={REASON_MAX_CHARS} characters"
        )));
    }
    Ok(())
}

fn check_citation(url: Option<&str>) -> Result<(), ExplorerError> {
    let Some(url) = url else {
        return Ok(());
    };
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"));
    let has_host = rest.is_some_and(|tail| {
        let host = tail.split(['/', '?', '#']).next().unwrap_or("");
        !host.is_empty()
    });
    let has_whitespace = url.chars().any(char::is_whitespace);
    if !has_host || has_whitespace || url.chars().count() > CITATION_MAX_CHARS {
        return Err(invalid(format!(
            "citation_url must be an http(s) URL of at most {CITATION_MAX_CHARS} characters"
        )));
    }
    Ok(())
}

fn check_evidence(evidence: &InteractionEvidence) -> Result<(), ExplorerError> {
    let source = evidence.source.as_deref().unwrap_or("").trim();
    if source.is_empty() {
        return Err(invalid("evidence source is required"));
    }
    if source.chars().count() > SOURCE_MAX_CHARS {
        return Err(invalid(format!(
            "evidence source exceeds {SOURCE_MAX_CHARS} characters"
        )));
    }
    if let Some(locality) = evidence.locality.as_deref() {
        let locality = locality.trim();
        if locality.is_empty() || locality.chars().count() > LOCALITY_MAX_CHARS {
            return Err(invalid(format!(
                "locality must be 1..={LOCALITY_MAX_CHARS} characters"
            )));
        }
    }
    if let Some(observed_at) = evidence.observed_at.as_deref() {
        let observed_at = observed_at.trim();
        if observed_at.is_empty() || observed_at.chars().count() > OBSERVED_AT_MAX_CHARS {
            return Err(invalid(format!(
                "observed_at must be 1..={OBSERVED_AT_MAX_CHARS} characters"
            )));
        }
    }
    if let Some(strength) = &evidence.strength {
        if strength.value.is_none() && strength.unit.is_none() {
            return Err(invalid("strength requires a value or a unit"));
        }
        if let Some(value) = strength.value {
            if !value.is_finite() || value < 0.0 {
                return Err(invalid(
                    "strength value must be a finite non-negative number",
                ));
            }
        }
        if let Some(unit) = strength.unit.as_deref() {
            let unit = unit.trim();
            if unit.is_empty() || unit.chars().count() > UNIT_MAX_CHARS {
                return Err(invalid(format!(
                    "strength unit must be 1..={UNIT_MAX_CHARS} characters"
                )));
            }
        }
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> ExplorerError {
    ExplorerError::InvalidRevision(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures;

    fn interaction_type(
        id: i64,
        code: &str,
        direction: Direction,
        is_active: bool,
    ) -> InteractionType {
        InteractionType {
            id,
            code: code.to_string(),
            label: code.to_uppercase(),
            default_direction: direction,
            description: None,
            is_active,
            sort_order: i32::try_from(id).unwrap_or(i32::MAX),
        }
    }

    fn evidence(
        basis: EvidenceBasis,
        source: Option<&str>,
        locality: Option<&str>,
    ) -> InteractionEvidence {
        InteractionEvidence {
            basis,
            source: source.map(str::to_string),
            locality: locality.map(str::to_string),
            observed_at: None,
            strength: None,
        }
    }

    fn assertion(
        id: u64,
        subject: SpeciesId,
        object: SpeciesId,
        type_id: i64,
        locality: &str,
    ) -> InteractionAssertion {
        InteractionAssertion {
            id,
            subject_id: subject,
            object_id: object,
            interaction_type_id: type_id,
            direction: Direction::Directed,
            evidence: evidence(
                EvidenceBasis::Literature,
                Some("https://example.org/record"),
                Some(locality),
            ),
            confidence: InteractionConfidence::Medium,
            status: AssertionStatus::Active,
        }
    }

    fn snapshot() -> InteractionSnapshot {
        InteractionSnapshot {
            species: vec![
                test_fixtures::species(
                    1,
                    "Pongo pygmaeus",
                    "primates",
                    "hominidae",
                    "pongo",
                    &["lowland"],
                    &["woody"],
                ),
                test_fixtures::species(
                    2,
                    "Ficus obscura",
                    "rosales",
                    "moraceae",
                    "ficus",
                    &["lowland"],
                    &["woody"],
                ),
            ],
            assertions: vec![assertion(10, 1, 2, 1, "Gunung Palung")],
            interaction_types: vec![
                interaction_type(1, "eats", Direction::Directed, true),
                interaction_type(2, "mutualist", Direction::Undirected, true),
                interaction_type(3, "pollinates", Direction::Directed, false),
            ],
        }
    }

    fn add_proposal() -> RevisionProposal {
        RevisionProposal {
            assertion_id: None,
            subject_species_id: Some(2),
            object_species_id: Some(1),
            interaction_type_id: Some(2),
            direction: Some(Direction::Undirected),
            action: RevisionAction::Add,
            evidence: Some(evidence(
                EvidenceBasis::HumanObservation,
                Some("https://example.org/observation"),
                Some("Danum Valley"),
            )),
            confidence: None,
            reason: "Field observation of a mutualistic association.".to_string(),
            citation_url: Some("https://example.org/paper".to_string()),
        }
    }

    fn update_proposal() -> RevisionProposal {
        RevisionProposal {
            assertion_id: Some(10),
            subject_species_id: None,
            object_species_id: None,
            interaction_type_id: None,
            direction: None,
            action: RevisionAction::Update,
            evidence: Some(evidence(
                EvidenceBasis::PreservedSpecimen,
                Some("https://example.org/specimen"),
                Some("Gunung Palung"),
            )),
            confidence: Some(InteractionConfidence::High),
            reason: "Specimen confirms the literature record.".to_string(),
            citation_url: None,
        }
    }

    fn retract_proposal() -> RevisionProposal {
        RevisionProposal {
            assertion_id: Some(10),
            subject_species_id: None,
            object_species_id: None,
            interaction_type_id: None,
            direction: None,
            action: RevisionAction::Retract,
            evidence: None,
            confidence: None,
            reason: "The original record was a misidentification.".to_string(),
            citation_url: None,
        }
    }

    fn stored(id: u64, target: RevisionTarget, status: RevisionStatus) -> InteractionRevision {
        InteractionRevision {
            id,
            target,
            reason: "Reason is long enough for the contract.".to_string(),
            citation_url: None,
            status,
            submitted_at: None,
            reviewed_at: None,
            review_note: None,
        }
    }

    #[test]
    fn validate_add_resolves_target() {
        let snapshot = snapshot();
        let target = validate_revision(&snapshot, &add_proposal()).unwrap();

        assert_eq!(target.assertion_id, None);
        assert_eq!(target.subject_species_id, 2);
        assert_eq!(target.object_species_id, 1);
        assert_eq!(target.interaction_type_id, 2);
        assert_eq!(target.direction, Direction::Undirected);
        assert_eq!(target.action, RevisionAction::Add);
        assert_eq!(target.confidence, None);
        assert_eq!(
            target.evidence.and_then(|evidence| evidence.locality),
            Some("Danum Valley".to_string())
        );
    }

    #[test]
    fn validate_add_rejects_assertion_id() {
        let mut proposal = add_proposal();
        proposal.assertion_id = Some(10);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_rejects_self_loop() {
        let mut proposal = add_proposal();
        proposal.object_species_id = Some(2);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_rejects_unknown_species() {
        let mut proposal = add_proposal();
        proposal.object_species_id = Some(99);
        assert_eq!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::SpeciesNotFound(99))
        );
    }

    #[test]
    fn validate_add_rejects_unknown_and_inactive_types() {
        let mut proposal = add_proposal();
        proposal.interaction_type_id = Some(99);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));

        proposal.interaction_type_id = Some(3);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_rejects_direction_mismatch() {
        let mut proposal = add_proposal();
        proposal.direction = Some(Direction::Directed);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_requires_evidence_and_source() {
        let mut proposal = add_proposal();
        proposal.evidence = None;
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));

        let mut proposal = add_proposal();
        proposal.evidence = Some(evidence(
            EvidenceBasis::Literature,
            None,
            Some("Danum Valley"),
        ));
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));

        let mut proposal = add_proposal();
        proposal.evidence = Some(evidence(
            EvidenceBasis::Literature,
            Some("   "),
            Some("Danum Valley"),
        ));
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_rejects_duplicate_active_assertion() {
        let mut proposal = add_proposal();
        proposal.subject_species_id = Some(1);
        proposal.object_species_id = Some(2);
        proposal.interaction_type_id = Some(1);
        proposal.direction = Some(Direction::Directed);
        // Same locality with different case and spacing still collides.
        proposal.evidence = Some(evidence(
            EvidenceBasis::Literature,
            Some("https://example.org/other"),
            Some("  gunung   palung "),
        ));

        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_add_allows_cross_kingdom() {
        let mut snapshot = snapshot();
        snapshot.species[1].taxonomy.kingdom = "plantae".to_string();

        let mut proposal = add_proposal();
        proposal.subject_species_id = Some(1);
        proposal.object_species_id = Some(2);

        assert!(validate_revision(&snapshot, &proposal).is_ok());
    }

    #[test]
    fn validate_update_resolves_from_assertion() {
        let target = validate_revision(&snapshot(), &update_proposal()).unwrap();

        assert_eq!(target.assertion_id, Some(10));
        assert_eq!(target.subject_species_id, 1);
        assert_eq!(target.object_species_id, 2);
        assert_eq!(target.interaction_type_id, 1);
        assert_eq!(target.direction, Direction::Directed);
        assert_eq!(target.action, RevisionAction::Update);
        assert_eq!(target.confidence, Some(InteractionConfidence::High));
    }

    #[test]
    fn validate_update_rejects_mismatched_fields() {
        let mut proposal = update_proposal();
        proposal.subject_species_id = Some(2);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));

        let mut proposal = update_proposal();
        proposal.direction = Some(Direction::Undirected);
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_update_requires_existing_active_assertion() {
        let mut proposal = update_proposal();
        proposal.assertion_id = Some(999);
        assert_eq!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::RevisionNotFound(999))
        );

        let mut snapshot = snapshot();
        snapshot.assertions[0].status = AssertionStatus::Retracted;
        assert!(matches!(
            validate_revision(&snapshot, &update_proposal()),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_retract_rejects_evidence() {
        let mut proposal = retract_proposal();
        proposal.evidence = Some(evidence(
            EvidenceBasis::Literature,
            Some("https://x.test"),
            None,
        ));
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn validate_reason_and_citation_contract() {
        let mut proposal = add_proposal();
        proposal.reason = "short".to_string();
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));

        let mut proposal = add_proposal();
        proposal.citation_url = Some("ftp://example.org/file".to_string());
        assert!(matches!(
            validate_revision(&snapshot(), &proposal),
            Err(ExplorerError::InvalidRevision(_))
        ));
    }

    #[test]
    fn apply_add_is_idempotent_and_keeps_species() {
        let snapshot = snapshot();
        let target = validate_revision(&snapshot, &add_proposal()).unwrap();

        let once = apply_revision(&snapshot, &target);
        let twice = apply_revision(&once, &target);

        assert_eq!(once.assertions.len(), 2);
        assert_eq!(twice.assertions, once.assertions);
        assert_eq!(once.species, snapshot.species);
        assert_eq!(once.assertions[1].id, 11);
        assert_eq!(once.assertions[1].status, AssertionStatus::Active);
    }

    #[test]
    fn apply_add_defaults_confidence_from_basis() {
        let snapshot = snapshot();
        let target = validate_revision(&snapshot, &add_proposal()).unwrap();
        let output = apply_revision(&snapshot, &target);
        assert_eq!(
            output.assertions[1].confidence,
            InteractionConfidence::Medium
        );

        let mut proposal = add_proposal();
        proposal.evidence = Some(evidence(
            EvidenceBasis::PreservedSpecimen,
            Some("https://example.org/specimen"),
            Some("Danum Valley"),
        ));
        let target = validate_revision(&snapshot, &proposal).unwrap();
        let output = apply_revision(&snapshot, &target);
        assert_eq!(output.assertions[1].confidence, InteractionConfidence::High);
    }

    #[test]
    fn apply_update_replaces_evidence_and_confidence() {
        let snapshot = snapshot();
        let target = validate_revision(&snapshot, &update_proposal()).unwrap();
        let output = apply_revision(&snapshot, &target);

        assert_eq!(
            output.assertions[0].evidence.basis,
            EvidenceBasis::PreservedSpecimen
        );
        assert_eq!(
            output.assertions[0].evidence.source.as_deref(),
            Some("https://example.org/specimen")
        );
        assert_eq!(output.assertions[0].confidence, InteractionConfidence::High);
        assert_eq!(output.assertions[0].status, AssertionStatus::Active);
    }

    #[test]
    fn apply_retract_marks_status() {
        let snapshot = snapshot();
        let target = validate_revision(&snapshot, &retract_proposal()).unwrap();
        let output = apply_revision(&snapshot, &target);

        assert_eq!(output.assertions[0].status, AssertionStatus::Retracted);
        assert_eq!(snapshot.assertions[0].status, AssertionStatus::Active);
    }

    #[test]
    fn fold_applies_only_approved_in_id_order() {
        let snapshot = snapshot();
        let add = validate_revision(&snapshot, &add_proposal()).unwrap();
        let update = validate_revision(&snapshot, &update_proposal()).unwrap();
        let retract = validate_revision(&snapshot, &retract_proposal()).unwrap();

        let revisions = vec![
            stored(30, retract, RevisionStatus::Approved),
            stored(5, add.clone(), RevisionStatus::Pending),
            stored(20, update, RevisionStatus::Approved),
            stored(10, add, RevisionStatus::Approved),
        ];

        let output = apply_approved_revisions(&snapshot, &revisions);

        // id 10 adds assertion 11, id 20 updates assertion 10, id 30 retracts it.
        assert_eq!(output.assertions.len(), 2);
        assert_eq!(output.assertions[1].id, 11);
        assert_eq!(output.assertions[0].status, AssertionStatus::Retracted);

        let replayed = apply_approved_revisions(&output, &[revisions[3].clone()]);
        assert_eq!(replayed.assertions, output.assertions);
    }

    #[test]
    fn fold_skips_vanished_assertions() {
        let snapshot = snapshot();
        let mut target = validate_revision(&snapshot, &retract_proposal()).unwrap();
        target.assertion_id = Some(999);

        let output =
            apply_approved_revisions(&snapshot, &[stored(1, target, RevisionStatus::Approved)]);
        assert_eq!(output, snapshot);
    }

    #[test]
    fn apply_skips_vanished_species() {
        let base = snapshot();
        let target = validate_revision(&base, &add_proposal()).unwrap();
        let mut reduced = base;
        reduced.species.retain(|species| species.id != 2);

        let output = apply_revision(&reduced, &target);
        assert_eq!(output.assertions, reduced.assertions);
    }
}

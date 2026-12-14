//! Interaction edge model: assertion validation, evidence, and revisions.
//!
//! Public entry points are re-exported here; the API adapter and the owner
//! queue call these pure functions and own ids, timestamps, and persistence.

pub mod revision;

pub use revision::{
    apply_approved_revisions, apply_revision, default_confidence, validate_revision,
    InteractionRevision, RevisionAction, RevisionProposal, RevisionTarget,
};

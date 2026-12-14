//! Interaction edge model: assertion validation, evidence, and revisions.
//!
//! Public entry points are re-exported here; the API adapter and the owner
//! queue call these pure functions and own ids, timestamps, and persistence.

pub mod edges;
pub mod revision;
pub mod validate;

pub use edges::{build_interaction_graph, InteractionGraph, InteractionQuery};
pub use revision::{
    apply_approved_revisions, apply_revision, default_confidence, validate_revision,
    InteractionRevision, RevisionAction, RevisionProposal, RevisionTarget,
};
pub use validate::validate_snapshot;

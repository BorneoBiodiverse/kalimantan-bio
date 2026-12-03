//! Module-specific types for the Species Relationship Explorer.

use kalimantanbio_shared::core::Species;
use serde::{Deserialize, Serialize};

/// Identifier of a species in the network.
pub type SpeciesId = u64;

/// Evidence basis for a relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AttributeKind {
    /// Shared taxonomy.
    Taxonomy,
    /// Shared habitat.
    Habitat,
    /// Shared characteristic.
    Characteristic,
}

/// Weighted contribution of each evidence basis.
#[derive(Debug, Clone, Serialize)]
pub struct ScoreWeights {
    /// Taxonomy weight.
    pub taxonomy: f64,
    /// Habitat weight.
    pub habitat: f64,
    /// Characteristic weight.
    pub characteristic: f64,
}

impl Default for ScoreWeights {
    /// Bobot pipeline A5: taksonomi `0.50`, habitat `0.30`, karakteristik `0.20`.
    fn default() -> Self {
        Self {
            taxonomy: 0.5,
            habitat: 0.3,
            characteristic: 0.2,
        }
    }
}

impl ScoreWeights {
    /// Bobot untuk satu dimensi bukti.
    pub(crate) fn weight(&self, kind: AttributeKind) -> f64 {
        match kind {
            AttributeKind::Taxonomy => self.taxonomy,
            AttributeKind::Habitat => self.habitat,
            AttributeKind::Characteristic => self.characteristic,
        }
    }
}

/// Query for relationship exploration.
#[derive(Debug, Clone, Serialize)]
pub struct RelationshipQuery {
    /// Center species identifier.
    pub species_id: SpeciesId,
    /// Minimum acceptable relationship score.
    pub min_score: f64,
    /// Maximum number of related species to return.
    pub limit: usize,
    /// Optional constraint on the evidence basis.
    pub required_basis: Option<AttributeKind>,
}

/// Evidence collected for one relationship dimension.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttributeEvidence {
    /// Evidence basis.
    pub attribute: AttributeKind,
    /// Similarity for this dimension, when computed.
    pub similarity: Option<f64>,
    /// Shared values for this dimension.
    pub shared_values: Vec<String>,
}

/// Relationship score for a pair of species.
#[derive(Debug, Clone, Serialize)]
pub struct RelationshipScore {
    /// Combined score.
    pub total: f64,
    /// Coverage of the evidence available.
    pub coverage: f64,
    /// Per-basis evidence.
    pub evidence: Vec<AttributeEvidence>,
}

/// A related species with its score and explanations.
#[derive(Debug, Clone, Serialize)]
pub struct RelatedSpecies {
    /// The related species.
    pub species: Species,
    
    /// Relationship score.
    pub score: RelationshipScore,
    
    /// Human-readable explanations.
    pub explanations: Vec<String>,
    
    /// Taxonomic affinity level relative to center: "genus", "family", "order", or None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxonomic_affinity: Option<String>,
}

/// Network node.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkNode {
    /// Species identifier.
    pub id: SpeciesId,
    
    /// Display label.
    pub label: String,
    
    /// Whether this node is the center species.
    pub is_center: bool,
}

/// Network edge.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkEdge {
    /// Source node.
    pub source: SpeciesId,
    
    /// Target node.
    pub target: SpeciesId,
    
    /// Relationship score of the edge.
    pub score: RelationshipScore,
    
    /// Human-readable explanations.
    pub explanations: Vec<String>,
    
    /// Taxonomic affinity level relative to center: "genus", "family", "order", or None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxonomic_affinity: Option<String>,
}

/// The species relationship network.
#[derive(Debug, Clone, Serialize)]
pub struct SpeciesNetwork {
    /// Network nodes.
    pub nodes: Vec<NetworkNode>,
    /// Network edges.
    pub edges: Vec<NetworkEdge>,
}

/// Result of a relationship exploration.
#[derive(Debug, Clone, Serialize)]
pub struct ExplorerResult {
    /// Identifier of the center species.
    pub center_id: SpeciesId,
    /// Top related species.
    pub related: Vec<RelatedSpecies>,
    /// Network representation.
    pub network: SpeciesNetwork,
    /// Weights used for scoring.
    pub weights: ScoreWeights,
    /// Scoring formula version.
    pub scoring_version: String,
}

/// Evidence dimension a revision targets (the two set-valued fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevisionField {
    /// `Species.habitats` labels.
    #[serde(rename = "habitats")]
    Habitat,
    /// `Species.characteristics` labels (e.g. `growth_form:tree`).
    #[serde(rename = "characteristics")]
    Characteristic,
}

/// Set mutation a revision applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevisionAction {
    /// Insert the value into the target set.
    Add,
    /// Remove the value from the target set.
    Remove,
}

/// Moderation state of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevisionStatus {
    /// Awaiting owner review; no effect on data.
    Pending,
    /// Applied (and re-applied on startup fold).
    Approved,
    /// Never applied.
    Rejected,
}

/// One public revision proposal for a species' relationship evidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelationshipRevision {
    /// Monotonic revision id, assigned by the api-server.
    pub id: u64,
    /// Target species id.
    pub species_id: u64,
    /// Evidence set being revised.
    pub field: RevisionField,
    /// Set mutation to apply.
    pub action: RevisionAction,
    /// Normalized label to add or remove (1–80 chars).
    pub value: String,
    /// Public justification (10–500 chars).
    pub reason: String,
    /// Optional source URL (`http`/`https`, at most 300 chars).
    pub citation_url: Option<String>,
    /// Moderation state.
    pub status: RevisionStatus,
    /// Unix seconds, stamped by the adapter (never by the domain).
    pub submitted_at: Option<u64>,
    /// Unix seconds of the review decision, stamped by the adapter.
    pub reviewed_at: Option<u64>,
    /// Optional owner note on rejection.
    pub review_note: Option<String>,
}

pub use crate::error::ExplorerError;

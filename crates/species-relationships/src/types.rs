//! Module-specific types for the Species Relationship Explorer.

use kalimantanbio_shared::core::Species;
use serde::{Deserialize, Serialize};

/// Identifier of a species in the network.
pub type SpeciesId = u64;

/// Similarity basis for a taxonomic relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SimilarityBasis {
    /// Shared taxonomy.
    Taxonomy,
    /// Shared habitat.
    Habitat,
    /// Shared characteristic.
    Characteristic,
}

/// Weighted contribution of each similarity basis.
///
/// These weights are a **similarity heuristic**, not an interaction
/// probability: they combine taxonomic, habitat, and characteristic
/// similarity into one ranking score.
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
    pub required_basis: Option<SimilarityBasis>,
}

/// Evidence collected for one similarity dimension.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttributeEvidence {
    /// Similarity basis.
    pub attribute: SimilarityBasis,
    /// Similarity for this dimension, when computed.
    pub similarity: Option<f64>,
    /// Shared values for this dimension.
    pub shared_values: Vec<String>,
}

/// Relationship score for a pair of species.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxonomicScore {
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
    pub score: TaxonomicScore,

    /// Human-readable explanations.
    pub explanations: Vec<String>,

    /// Taxonomic affinity level relative to center: "genus", "family", "order", or None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxonomic_affinity: Option<String>,
}

/// Network node.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    pub score: TaxonomicScore,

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

// ---------------------------------------------------------------------------
// Interaction model (edge layer)
// ---------------------------------------------------------------------------

/// Relationship layer selected by the explorer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationshipMode {
    /// Taxonomic similarity around the center species.
    Taxonomic,
    /// Explicit species-to-species assertions around the center species.
    Interaction,
}

/// Discriminator for one edge kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationshipKind {
    /// Similarity edge derived from taxonomy/habitat/characteristics.
    Taxonomic,
    /// Explicit interaction assertion.
    Interaction,
}

/// Durable provenance reference (URL, DOI, or record identifier).
pub type SourceRef = String;

/// Direction of an interaction assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// The assertion holds from subject to object only.
    Directed,
    /// The assertion holds in both directions.
    Undirected,
}

/// Evidence basis for an observed interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceBasis {
    /// Preserved specimen record.
    PreservedSpecimen,
    /// Field observation by a human.
    HumanObservation,
    /// Sensor or camera-trap observation.
    MachineObservation,
    /// Published literature.
    Literature,
    /// Local or indigenous knowledge.
    LocalKnowledge,
    /// Inferred, not observed.
    Inferred,
}

/// Confidence tier for an interaction assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InteractionConfidence {
    /// Direct observation with strong provenance.
    High,
    /// Plausible observation with partial provenance.
    Medium,
    /// Weak or indirect evidence.
    Low,
    /// Inferred edge; never presented as observed.
    Inferred,
}

/// Lifecycle state of an interaction assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssertionStatus {
    /// Visible in the interaction graph.
    Active,
    /// Withdrawn; never visible as an edge.
    Retracted,
    /// Kept but flagged; visible with a disputed marker.
    Disputed,
}

/// Optional quantitative strength of an interaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionStrength {
    /// Measured value, when known.
    pub value: Option<f64>,
    /// Unit of `value` (e.g. `count`, `g`).
    pub unit: Option<String>,
}

/// Evidence and provenance attached to an assertion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionEvidence {
    /// How the interaction was recorded.
    pub basis: EvidenceBasis,
    /// Durable source reference; required for `add` revisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceRef>,
    /// Locality where the interaction was observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locality: Option<String>,
    /// Observation date or interval (free-form, e.g. `2024-03-01`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
    /// Optional measured strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<InteractionStrength>,
}

/// Interaction vocabulary row, owned by Django/PostgreSQL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionType {
    /// Database identifier.
    pub id: i64,
    /// Stable slug (e.g. `eats`).
    pub code: String,
    /// Human-readable label.
    pub label: String,
    /// Direction new assertions must use.
    pub default_direction: Direction,
    /// Optional description for the UI.
    pub description: Option<String>,
    /// Whether new revisions may use this type.
    pub is_active: bool,
    /// Display order, ascending.
    pub sort_order: i32,
}

/// One species-to-species interaction assertion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionAssertion {
    /// Database identifier; also the edge `assertion_id`.
    pub id: u64,
    /// Species the assertion is stated from.
    pub subject_id: SpeciesId,
    /// Species the assertion is stated about.
    pub object_id: SpeciesId,
    /// Interaction vocabulary row.
    pub interaction_type_id: i64,
    /// Direction of this assertion; must match the type default.
    pub direction: Direction,
    /// Evidence and provenance.
    pub evidence: InteractionEvidence,
    /// Confidence tier.
    pub confidence: InteractionConfidence,
    /// Lifecycle state.
    pub status: AssertionStatus,
}

/// Pure domain input for interaction exploration and revision application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionSnapshot {
    /// Species referenced by the assertions, plus the center.
    pub species: Vec<Species>,
    /// Assertions for the requested center species.
    pub assertions: Vec<InteractionAssertion>,
    /// Interaction vocabulary in display order.
    pub interaction_types: Vec<InteractionType>,
}

/// One typed edge in a relationship response.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RelationshipEdge {
    /// Edge kind; exactly one kind per response.
    pub kind: RelationshipKind,
    /// Source node.
    pub source: SpeciesId,
    /// Target node.
    pub target: SpeciesId,
    /// Taxonomic similarity; present only for taxonomic edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxonomic_score: Option<TaxonomicScore>,
    /// Assertion identifier; present only for interaction edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assertion_id: Option<u64>,
    /// Interaction vocabulary; present only for interaction edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction_type: Option<InteractionType>,
    /// Direction; present only for interaction edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Confidence tier; present only for interaction edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<InteractionConfidence>,
    /// Assertion status; present only for interaction edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AssertionStatus>,
    /// Evidence rows; empty for taxonomic edges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<InteractionEvidence>,
}

pub use crate::error::ExplorerError;

/// Deprecated alias for [`SimilarityBasis`]; use the new name.
#[deprecated(note = "renamed to SimilarityBasis")]
pub type AttributeKind = SimilarityBasis;

/// Deprecated alias for [`TaxonomicScore`]; use the new name.
#[deprecated(note = "renamed to TaxonomicScore")]
pub type RelationshipScore = TaxonomicScore;

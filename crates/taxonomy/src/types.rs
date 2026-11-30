//! Module-specific types for the Taxonomy & Classification Explorer.

use std::collections::HashSet;

use kalimantanbio_shared::core::{Species, TaxonomicRank};
use serde::Serialize;

/// Identifier of a taxon in the taxonomy tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct TaxonId(pub u64);

/// A node in the taxonomy tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Taxon {
    /// Taxon identifier.
    pub id: TaxonId,
    /// Taxon name.
    pub name: String,
    /// Taxon rank.
    pub rank: TaxonomicRank,
    /// Parent taxon identifier, when present.
    pub parent_id: Option<TaxonId>,
}

/// Raw taxon record used as pipeline input.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct RawTaxonRecord {
    /// Taxon identifier.
    pub id: TaxonId,
    /// Taxon name.
    pub name: String,
    /// Taxon rank.
    pub rank: TaxonomicRank,
    /// Parent taxon identifier, when present.
    pub parent_id: Option<TaxonId>,
}

/// Raw species record used as pipeline input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RawSpeciesRecord {
    /// Species identifier.
    pub id: u64,
    /// Scientific name.
    pub scientific_name: String,
    /// Genus identifier the species belongs to.
    pub genus_id: TaxonId,
    /// Species type as stored in the source data (for example `"Endemic"`).
    ///
    /// Required to classify endemic taxa; it is never defaulted during parsing.
    pub species_type: String,
}

/// Diversity statistics of a dataset.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DiversityStats {
    /// Number of distinct families.
    pub total_families: usize,
    /// Number of distinct genera.
    pub total_genera: usize,
    /// Number of species.
    pub total_species: usize,
    /// Number of endemic species.
    pub endemic_species_count: usize,
}

/// Input for the taxonomy exploration pipeline.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BioDataInput {
    /// Raw taxon records.
    pub raw_taxons: Vec<RawTaxonRecord>,
    /// Raw species records.
    pub raw_species: Vec<RawSpeciesRecord>,
    /// Reference genera used for gap analysis.
    pub reference_genera: HashSet<String>,
}

/// Result of a taxonomic gap analysis.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GapReport {
    /// Taxa missing from the dataset.
    pub missing_taxa: Vec<String>,
    /// Coverage score between 0.0 and 1.0.
    pub coverage_score: f64,
}

/// Full taxonomy exploration report.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExplorationReport {
    /// Endemic genera found.
    pub endemic_genera: Vec<Taxon>,
    /// Families that contain at least one endemic species.
    pub endemic_families: Vec<Taxon>,
    /// Families ranked by species richness (most species first).
    pub richness_rank: Vec<(Taxon, usize)>,
    /// Taxa missing from the dataset.
    pub missing_taxa: Vec<String>,
    /// Coverage score between 0.0 and 1.0.
    pub coverage_score: f64,
}

/// Errors reported by the taxonomy pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PipelineError {
    /// Failed to parse input data.
    Parse(String),
    /// Failed to validate input data.
    Validation(String),
    /// The dataset produced no results.
    Empty(String),
}

/// A node of the taxonomic tree together with its aggregated species count.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxonNode {
    /// The taxon represented by this node.
    pub taxon: Taxon,
    /// Number of species in the dataset located at or below this taxon.
    pub species_count: usize,
    /// Direct children, sorted by name.
    pub children: Vec<TaxonNode>,
}

/// Result of exploring a single taxon: where it sits and what it contains.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxonExploration {
    /// The selected taxon.
    pub taxon: Taxon,
    /// Lineage from the selected taxon up to the root (the taxon itself comes first).
    pub lineage: Vec<Taxon>,
    /// Direct children of the selected taxon, sorted by name.
    pub children: Vec<Taxon>,
    /// Every species located at or below the selected taxon.
    pub species: Vec<Species>,
    /// Diversity statistics of those species.
    pub diversity: DiversityStats,
}

/// A family or genus that has few species in the dataset.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnderrepresentedTaxon {
    /// The family or genus.
    pub taxon: Taxon,
    /// Number of species of this taxon present in the dataset.
    pub species_count: usize,
}

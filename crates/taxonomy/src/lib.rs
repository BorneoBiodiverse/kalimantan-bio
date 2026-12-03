#![warn(missing_docs)]
//! Module 3 — Taxonomy & Classification Explorer.
//!
//! Provides interactive exploration of biological taxonomy and classification:
//! taxonomic tree construction, diversity analysis, gap analysis, and endemic
//! taxa exploration.
//!
//! Contract-level API: `generate_taxonomy_report`, `calculate_diversity`,
//! `analyze_taxonomic_gap`, `build_taxonomy_tree`, `explore_taxon`,
//! `find_underrepresented_taxa`. The stage modules below are declared `pub` so their
//! documented helpers (tree traversal, endemic filtering, ...) stay reachable;
//! only the functions above are the stable inter-module contract.

pub mod distribution;
pub mod diversity;
pub mod explorer;
pub mod gap_analysis;
pub mod ingestion;
pub mod synonyms;
pub mod taxonomictree;
pub mod types;

use std::collections::{HashMap, HashSet};

use kalimantanbio_shared::core::{Observation, Species, TaxonomicRank, Taxonomy};

use crate::ingestion::{parse_species, parse_taxons, validate_hierarchy};
use crate::taxonomictree::{build_taxonomy_map, get_lineage};
use crate::types::{
    BioDataInput, DiversityStats, ExplorationReport, GapReport, NameResolution, PipelineError,
    RawSpeciesRecord, SynonymRecord, Taxon, TaxonExploration, TaxonId, TaxonNode,
    TaxonomicDistribution, UnderrepresentedTaxon,
};

/// Build the full taxonomic tree with the species count of every node.
///
/// # Arguments
///
/// * `taxons` - Validated taxon nodes (see [`ingestion::parse_taxons`]).
/// * `species` - The species dataset used for the counts.
///
/// # Returns
///
/// The root nodes with their nested children, sorted by name.
///
/// # Example
///
/// ```rust,ignore
/// let tree = build_taxonomy_tree(&taxons, &species);
/// ```
pub fn build_taxonomy_tree(taxons: &[Taxon], species: &[Species]) -> Vec<TaxonNode> {
    taxonomictree::build_taxonomy_tree(taxons, species)
}

/// Explore one taxon: lineage, direct children, species and diversity.
///
/// # Arguments
///
/// * `target` - The taxon the user selected.
/// * `taxons` - Validated taxon nodes.
/// * `species` - The species dataset to search.
///
/// # Returns
///
/// `Some(TaxonExploration)` when the taxon exists, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// let view = explore_taxon(&TaxonId(2), &taxons, &species);
/// ```
pub fn explore_taxon(
    target: &TaxonId,
    taxons: &[Taxon],
    species: &[Species],
) -> Option<TaxonExploration> {
    explorer::explore_taxon(target, taxons, species)
}

/// Find families and genera that exist but have few species in the dataset.
///
/// # Arguments
///
/// * `species` - The species dataset.
/// * `max_species` - Highest species count that still counts as poorly represented.
///
/// # Returns
///
/// Poorly represented families and genera, fewest species first.
///
/// # Example
///
/// ```rust,ignore
/// let sparse = find_underrepresented_taxa(&species, 2);
/// ```
pub fn find_underrepresented_taxa(
    species: &[Species],
    max_species: usize,
) -> Vec<UnderrepresentedTaxon> {
    gap_analysis::find_underrepresented_taxa(species, max_species)
}

/// Find the reference genera that are missing from the platform dataset.
///
/// This measures *absence* only: a genus that is present with very few species
/// is not flagged. The coverage score is the share of reference genera found in
/// the dataset.
///
/// # Arguments
///
/// * `our_genera` - Genera present in the platform dataset.
/// * `reference_genera` - Genera expected from the reference taxonomy.
///
/// # Returns
///
/// Missing taxa (sorted alphabetically) and the coverage score.
///
/// # Example
///
/// ```rust,ignore
/// let report = analyze_taxonomic_gap(&our_genera, &reference_genera);
/// ```
pub fn analyze_taxonomic_gap(
    our_genera: &HashSet<String>,
    reference_genera: &HashSet<String>,
) -> GapReport {
    gap_analysis::analyze_taxonomic_gap(our_genera, reference_genera)
}

/// Calculate diversity statistics for a species list.
///
/// # Arguments
///
/// * `species_subset` - The species dataset.
///
/// # Returns
///
/// Family/genus/species counts and endemic species count.
///
/// # Example
///
/// ```rust,ignore
/// let stats = calculate_diversity(&species);
/// ```
pub fn calculate_diversity(species_subset: &[Species]) -> DiversityStats {
    diversity::calculate_diversity(species_subset)
}

/// Summarize geographic distribution of a taxonomic group across regions.
///
/// # Arguments
///
/// * `taxon_name` - Optional taxon name (any rank, case-insensitive); `None` summarizes all species.
/// * `species` - The species dataset.
/// * `observations` - Observation records with province and regency information.
///
/// # Returns
///
/// A [`TaxonomicDistribution`] with per-province species and observation counts.
///
/// # Example
///
/// ```rust,ignore
/// let summary = summarize_taxonomic_distribution(Some("Hominidae"), &species, &observations);
/// ```
pub fn summarize_taxonomic_distribution(
    taxon_name: Option<&str>,
    species: &[Species],
    observations: &[Observation],
) -> TaxonomicDistribution {
    distribution::summarize_taxonomic_distribution(taxon_name, species, observations)
}

/// Resolve a scientific name (synonym or accepted name) to its accepted name and synonyms.
///
/// # Arguments
///
/// * `query` - The scientific name to look up.
/// * `species` - The species dataset.
/// * `synonyms` - Explicit synonym-to-accepted-name mappings.
///
/// # Returns
///
/// `Some(NameResolution)` when matched, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// let resolved = resolve_scientific_name("Simia pygmaeus", &species, &synonyms);
/// ```
pub fn resolve_scientific_name(
    query: &str,
    species: &[Species],
    synonyms: &[SynonymRecord],
) -> Option<NameResolution> {
    synonyms::resolve_scientific_name(query, species, synonyms)
}

/// Returns built-in dummy synonym records aligned with the shared fixtures.
///
/// # Returns
///
/// Sample [`SynonymRecord`] mappings for development and testing.
///
/// # Example
///
/// ```rust,ignore
/// let synonyms = dummy_synonym_records();
/// ```
pub fn dummy_synonym_records() -> Vec<SynonymRecord> {
    synonyms::dummy_synonym_records()
}

/// Generate the full taxonomy exploration report.
///
/// Pipeline: parse → validate → build tree → diversity → endemic → gap
/// analysis → assemble the report.
///
/// # Arguments
///
/// * `input` - Raw taxon data, raw species data, and reference genera.
///
/// # Returns
///
/// The exploration report, or a pipeline error.
///
/// # Example
///
/// ```rust,ignore
/// let report = generate_taxonomy_report(&input)?;
/// ```
pub fn generate_taxonomy_report(input: &BioDataInput) -> Result<ExplorationReport, PipelineError> {
    // Tahap 1: parsing dan validasi.
    let taxons = parse_taxons(&input.raw_taxons)?;
    let raw_species = parse_species(&input.raw_species)?;

    if !validate_hierarchy(&taxons) {
        return Err(PipelineError::Validation(
            "Taxonomy hierarchy is invalid: a taxon refers to a missing parent or forms a cycle"
                .to_string(),
        ));
    }

    // Tahap 2: struktur pohon dan pencarian takson berdasarkan ID.
    let taxonomy_map = build_taxonomy_map(&taxons);
    let taxon_by_id: HashMap<TaxonId, Taxon> = taxons
        .iter()
        .cloned()
        .map(|taxon| (taxon.id, taxon))
        .collect();

    // Penghubung: RawSpeciesRecord -> Species (tipe yang dibutuhkan Tahap 3).
    let species = raw_species
        .iter()
        .map(|raw| to_species(raw, &taxon_by_id))
        .collect::<Result<Vec<Species>, PipelineError>>()?;

    // Tahap 3: endemik (genus dan famili) dan peringkat kekayaan famili.
    // `filter_endemic_taxa` hanya mengembalikan Genus dan Famili, jadi sisa
    // setelah dipisah menurut rank Genus adalah famili.
    let (endemic_genera, endemic_families): (Vec<Taxon>, Vec<Taxon>) =
        diversity::filter_endemic_taxa(&taxons, &species)
            .into_iter()
            .partition(|taxon| taxon.rank == TaxonomicRank::Genus);
    let richness_rank = diversity::rank_taxon_richness(&taxonomy_map, &species);

    // Tahap 4: gap analysis terhadap genus referensi.
    let gap = gap_analysis::analyze_taxonomic_gap_from_taxons(&taxons, &input.reference_genera);

    Ok(ExplorationReport {
        endemic_genera,
        endemic_families,
        richness_rank,
        missing_taxa: gap.missing_taxa,
        coverage_score: gap.coverage_score,
    })
}

/// Links a raw species record to the taxonomy and builds the shared [`Species`] type.
///
/// The genus must exist as a taxon of rank `Genus` and must have a family in its
/// lineage. Kingdom, phylum, class and order are filled from the lineage when present
/// (otherwise left empty), and every field that the analytics never read
/// (common name, description, IUCN status, ...) stays empty.
fn to_species(
    raw: &RawSpeciesRecord,
    taxon_by_id: &HashMap<TaxonId, Taxon>,
) -> Result<Species, PipelineError> {
    let genus = taxon_by_id
        .get(&raw.genus_id)
        .filter(|taxon| taxon.rank == TaxonomicRank::Genus)
        .ok_or_else(|| {
            PipelineError::Parse(format!(
                "Species {} refers to genus_id {} which is not a genus taxon",
                raw.id, raw.genus_id.0
            ))
        })?;

    let lineage = get_lineage(&genus.id, taxon_by_id);

    if !lineage
        .iter()
        .any(|taxon| taxon.rank == TaxonomicRank::Family)
    {
        return Err(PipelineError::Validation(format!(
            "Genus {} (species {}) has no family in its lineage",
            genus.name, raw.id
        )));
    }

    let (kingdom_id, kingdom) = lineage_entry(&lineage, TaxonomicRank::Kingdom);
    let (phylum_division_id, phylum_division) = lineage_entry(&lineage, TaxonomicRank::Phylum);
    let (class_id, class) = lineage_entry(&lineage, TaxonomicRank::Class);
    let (order_id, order) = lineage_entry(&lineage, TaxonomicRank::Order);
    let (family_id, family) = lineage_entry(&lineage, TaxonomicRank::Family);

    Ok(Species {
        id: raw.id,
        scientific_name: raw.scientific_name.clone(),
        common_name: String::new(),
        description: String::new(),
        species_type: raw.species_type.clone(),
        iucn: String::new(),
        cites: String::new(),
        p106: String::new(),
        is_verified: false,
        image_url: None,
        taxonomy: Taxonomy {
            kingdom,
            kingdom_id,
            phylum_division,
            phylum_division_id,
            class,
            class_id,
            order,
            order_id,
            family,
            family_id,
            genus: genus.name.clone(),
            genus_id: genus.id.0,
        },
        observation_count: 0,
        recorded_individuals_total: 0,
        latest_observation_year: None,
        characteristics: Default::default(),
        habitats: Default::default(),
        created_at: String::new(),
        updated_at: String::new(),
    })
}

/// Returns the `(id, name)` of the lineage entry with the given rank, or `(0, "")` when absent.
fn lineage_entry(lineage: &[Taxon], rank: TaxonomicRank) -> (u64, String) {
    lineage
        .iter()
        .find(|taxon| taxon.rank == rank)
        .map(|taxon| (taxon.id.0, taxon.name.clone()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RawTaxonRecord;

    fn raw_taxon(id: u64, name: &str, rank: TaxonomicRank, parent: Option<u64>) -> RawTaxonRecord {
        RawTaxonRecord {
            id: TaxonId(id),
            name: name.to_string(),
            rank,
            parent_id: parent.map(TaxonId),
        }
    }

    fn raw_species(id: u64, name: &str, genus_id: u64, species_type: &str) -> RawSpeciesRecord {
        RawSpeciesRecord {
            id,
            scientific_name: name.to_string(),
            genus_id: TaxonId(genus_id),
            species_type: species_type.to_string(),
        }
    }

    fn names(items: &[&str]) -> HashSet<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    /// Plantae > {Dipterocarpaceae > {Shorea, Hopea}, Lauraceae > Litsea}
    fn sample_taxons() -> Vec<RawTaxonRecord> {
        vec![
            raw_taxon(1, "Plantae", TaxonomicRank::Kingdom, None),
            raw_taxon(2, "Dipterocarpaceae", TaxonomicRank::Family, Some(1)),
            raw_taxon(3, "Shorea", TaxonomicRank::Genus, Some(2)),
            raw_taxon(4, "Hopea", TaxonomicRank::Genus, Some(2)),
            raw_taxon(5, "Lauraceae", TaxonomicRank::Family, Some(1)),
            raw_taxon(6, "Litsea", TaxonomicRank::Genus, Some(5)),
        ]
    }

    fn sample_species() -> Vec<RawSpeciesRecord> {
        vec![
            raw_species(1, "Shorea leprosula", 3, "Endemic"),
            raw_species(2, "Shorea parvifolia", 3, "Native"),
            raw_species(3, "Hopea dryobalanoides", 4, "Endemic"),
            raw_species(4, "Litsea firma", 6, "Introduced"),
        ]
    }

    fn sample_input() -> BioDataInput {
        BioDataInput {
            raw_taxons: sample_taxons(),
            raw_species: sample_species(),
            // Litsea sengaja tidak ada di referensi; Vatica dan Dipterocarpus belum kita punya.
            reference_genera: names(&["Shorea", "Hopea", "Vatica", "Dipterocarpus"]),
        }
    }

// ============================================================
// 1. TAXONOMY REPORT GENERATION TESTS
// Tujuan:
// Menguji pembuatan laporan taksonomi, termasuk genus dan famili
// endemik, peringkat kekayaan spesies, cakupan genus referensi,
// serta penanganan data taksonomi yang tidak valid.
// ============================================================

    #[test]
    fn test_generate_taxonomy_report_end_to_end() {
        let report = generate_taxonomy_report(&sample_input()).unwrap();

        let endemic: Vec<&str> = report
            .endemic_genera
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(endemic, vec!["Shorea", "Hopea"]);
        assert!(report
            .endemic_genera
            .iter()
            .all(|taxon| taxon.rank == TaxonomicRank::Genus));

        let richness: Vec<(&str, usize)> = report
            .richness_rank
            .iter()
            .map(|(taxon, count)| (taxon.name.as_str(), *count))
            .collect();
        assert_eq!(richness, vec![("Dipterocarpaceae", 3), ("Lauraceae", 1)]);
        assert_eq!(report.richness_rank[0].0.parent_id, Some(TaxonId(1)));

        assert_eq!(
            report.missing_taxa,
            vec!["Dipterocarpus".to_string(), "Vatica".to_string()]
        );
        // 2 dari 4 genus referensi tercakup. Rumus planning §9 (3 genus kita / 4) akan salah (0.75).
        assert!((report.coverage_score - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_generate_taxonomy_report_without_endemic_species() {
        let mut input = sample_input();
        input.raw_species = vec![raw_species(1, "Shorea leprosula", 3, "Native")];

        let report = generate_taxonomy_report(&input).unwrap();

        assert!(report.endemic_genera.is_empty());
        assert!(report.endemic_families.is_empty());
        assert_eq!(report.richness_rank.len(), 1);
    }

    #[test]
    fn test_generate_taxonomy_report_rejects_unknown_genus_id() {
        let mut input = sample_input();
        input
            .raw_species
            .push(raw_species(5, "Unknown species", 999, "Endemic"));

        assert!(matches!(
            generate_taxonomy_report(&input),
            Err(PipelineError::Parse(_))
        ));
    }

    #[test]
    fn test_generate_taxonomy_report_rejects_species_pointing_to_non_genus() {
        let mut input = sample_input();
        // ID 2 adalah Famili, bukan Genus.
        input
            .raw_species
            .push(raw_species(5, "Wrong link", 2, "Endemic"));

        assert!(matches!(
            generate_taxonomy_report(&input),
            Err(PipelineError::Parse(_))
        ));
    }

    #[test]
    fn test_generate_taxonomy_report_rejects_orphan_taxon() {
        let mut input = sample_input();
        input
            .raw_taxons
            .push(raw_taxon(7, "Orphan", TaxonomicRank::Genus, Some(999)));

        assert!(matches!(
            generate_taxonomy_report(&input),
            Err(PipelineError::Validation(_))
        ));
    }

    #[test]
    fn test_generate_taxonomy_report_rejects_genus_without_family() {
        let input = BioDataInput {
            raw_taxons: vec![
                raw_taxon(1, "Plantae", TaxonomicRank::Kingdom, None),
                raw_taxon(3, "Shorea", TaxonomicRank::Genus, Some(1)),
            ],
            raw_species: vec![raw_species(1, "Shorea leprosula", 3, "Endemic")],
            reference_genera: names(&["Shorea"]),
        };

        assert!(matches!(
            generate_taxonomy_report(&input),
            Err(PipelineError::Validation(_))
        ));
    }

    #[test]
    fn test_generate_taxonomy_report_propagates_parse_errors() {
        let mut empty_taxons = sample_input();
        empty_taxons.raw_taxons.clear();
        assert!(matches!(
            generate_taxonomy_report(&empty_taxons),
            Err(PipelineError::Empty(_))
        ));

        let mut empty_type = sample_input();
        empty_type.raw_species[0].species_type = "  ".to_string();
        assert!(matches!(
            generate_taxonomy_report(&empty_type),
            Err(PipelineError::Validation(_))
        ));
    }

// ============================================================
// 2. TAXONOMIC LINEAGE TESTS
// Tujuan:
// Menguji pengambilan jalur hierarki taksonomi dari suatu takson
// hingga ke tingkatan induknya.
// ============================================================

    #[test]
    fn test_get_lineage_with_dummy_data() {
        let taxons = parse_taxons(&sample_taxons()).unwrap();
        let by_id: HashMap<TaxonId, Taxon> =
            taxons.into_iter().map(|taxon| (taxon.id, taxon)).collect();

        let lineage: Vec<String> = get_lineage(&TaxonId(3), &by_id)
            .into_iter()
            .map(|taxon| taxon.name)
            .collect();

        assert_eq!(lineage, vec!["Shorea", "Dipterocarpaceae", "Plantae"]);
    }

// ============================================================
// 3. MISSING TAXA DETECTION TESTS
// Tujuan:
// Menguji identifikasi genus yang terdapat dalam data referensi
// tetapi belum tersedia dalam data taksonomi.
// ============================================================

    #[test]
    fn test_find_missing_taxa_with_dummy_data() {
        let reference = names(&["Shorea", "Hopea", "Vatica"]);
        let ours = names(&["Shorea", "Litsea"]);

        let missing = gap_analysis::find_missing_taxa(&reference, &ours);

        assert_eq!(missing, vec!["Hopea".to_string(), "Vatica".to_string()]);
    }
// ============================================================
// 4. DIVERSITY CALCULATION TESTS
// Tujuan:
// Menguji perhitungan jumlah spesies, genus, famili, dan
// spesies endemik berdasarkan data spesies.
// ============================================================

    #[test]
    fn test_calculate_diversity_with_dummy_data() {
        let taxons = parse_taxons(&sample_taxons()).unwrap();
        let by_id: HashMap<TaxonId, Taxon> =
            taxons.into_iter().map(|taxon| (taxon.id, taxon)).collect();
        let species: Vec<Species> = parse_species(&sample_species())
            .unwrap()
            .iter()
            .map(|raw| to_species(raw, &by_id).unwrap())
            .collect();

        let stats = calculate_diversity(&species);

        assert_eq!(stats.total_species, 4);
        assert_eq!(stats.total_genera, 3);
        assert_eq!(stats.total_families, 2);
        assert_eq!(stats.endemic_species_count, 2);
    }

    fn sample_domain() -> (Vec<Taxon>, Vec<Species>) {
        let taxons = parse_taxons(&sample_taxons()).unwrap();
        let by_id: HashMap<TaxonId, Taxon> = taxons
            .iter()
            .cloned()
            .map(|taxon| (taxon.id, taxon))
            .collect();
        let species = parse_species(&sample_species())
            .unwrap()
            .iter()
            .map(|raw| to_species(raw, &by_id).unwrap())
            .collect();
        (taxons, species)
    }

// ============================================================
// 5. TAXONOMY TREE CONSTRUCTION TESTS
// Tujuan:
// Menguji pembentukan pohon hierarki taksonomi serta
// perhitungan jumlah spesies pada setiap tingkatan takson.
// ============================================================

    #[test]
    fn test_build_taxonomy_tree_nests_taxa_with_species_counts() {
        let (taxons, species) = sample_domain();

        let tree = build_taxonomy_tree(&taxons, &species);

        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].taxon.name, "Plantae");
        assert_eq!(tree[0].species_count, 4);

        let families: Vec<(&str, usize)> = tree[0]
            .children
            .iter()
            .map(|node| (node.taxon.name.as_str(), node.species_count))
            .collect();
        assert_eq!(families, vec![("Dipterocarpaceae", 3), ("Lauraceae", 1)]);

        let genera: Vec<(&str, usize)> = tree[0].children[0]
            .children
            .iter()
            .map(|node| (node.taxon.name.as_str(), node.species_count))
            .collect();
        assert_eq!(genera, vec![("Hopea", 1), ("Shorea", 2)]);
    }

// ============================================================
// 6. TAXON EXPLORATION TESTS
// Tujuan:
// Menguji penelusuran informasi takson, termasuk lineage,
// takson turunan, spesies, dan informasi keanekaragaman.
// ============================================================

    #[test]
    fn test_explore_taxon_family_lists_lineage_children_and_species() {
        let (taxons, species) = sample_domain();

        let view = explore_taxon(&TaxonId(2), &taxons, &species).unwrap();

        assert_eq!(view.taxon.name, "Dipterocarpaceae");
        let lineage: Vec<&str> = view.lineage.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(lineage, vec!["Dipterocarpaceae", "Plantae"]);
        let children: Vec<&str> = view.children.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(children, vec!["Hopea", "Shorea"]);
        assert_eq!(view.species.len(), 3);
        assert_eq!(view.diversity.total_genera, 2);
        assert_eq!(view.diversity.endemic_species_count, 2);
    }

    #[test]
    fn test_explore_taxon_genus_and_unknown_id() {
        let (taxons, species) = sample_domain();

        let shorea = explore_taxon(&TaxonId(3), &taxons, &species).unwrap();
        assert_eq!(shorea.species.len(), 2);
        assert!(shorea.children.is_empty());

        assert!(explore_taxon(&TaxonId(999), &taxons, &species).is_none());
    }

// ============================================================
// 7. UNDERREPRESENTED TAXA DETECTION TESTS
// Tujuan:
// Menguji identifikasi famili dan genus yang memiliki jumlah
// spesies di bawah ambang batas tertentu.
// ============================================================

    #[test]
    fn test_find_underrepresented_taxa_lists_sparse_families_and_genera() {
        let (_, species) = sample_domain();

        let sparse = find_underrepresented_taxa(&species, 1);

        let found: Vec<(&str, TaxonomicRank, usize)> = sparse
            .iter()
            .map(|entry| {
                (
                    entry.taxon.name.as_str(),
                    entry.taxon.rank,
                    entry.species_count,
                )
            })
            .collect();
        assert_eq!(
            found,
            vec![
                ("Hopea", TaxonomicRank::Genus, 1),
                ("Lauraceae", TaxonomicRank::Family, 1),
                ("Litsea", TaxonomicRank::Genus, 1),
            ]
        );
        // Genus parent = family; family parent stays empty because no order is known.
        assert_eq!(sparse[0].taxon.parent_id, Some(TaxonId(2)));
        assert_eq!(sparse[1].taxon.parent_id, None);

        assert!(find_underrepresented_taxa(&species, 0).is_empty());
        assert_eq!(find_underrepresented_taxa(&species, 2).len(), 4);
    }

    #[test]
    fn test_generate_taxonomy_report_includes_endemic_families() {
        let report = generate_taxonomy_report(&sample_input()).unwrap();

        let families: Vec<&str> = report
            .endemic_families
            .iter()
            .map(|taxon| taxon.name.as_str())
            .collect();
        // Lauraceae hanya punya spesies "Introduced", jadi tidak endemik.
        assert_eq!(families, vec!["Dipterocarpaceae"]);
        assert!(report
            .endemic_families
            .iter()
            .all(|taxon| taxon.rank == TaxonomicRank::Family));
    }
}

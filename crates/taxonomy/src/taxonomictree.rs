//! Module 3 Tahap 2 — Taxonomic Tree Construction.
//!
//! Builds the parent-to-children map, the annotated taxonomic tree, lineage traversal,
//! and subtree species collection.

use crate::types::{Taxon, TaxonId, TaxonNode};
use kalimantanbio_shared::core::{Species, TaxonomicRank};
use kalimantanbio_shared::stats::count_by_key;
use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

/// Builds the parent-to-children map of the taxonomy tree.
///
/// Root taxa (without `parent_id`) never appear as a child, and taxa without
/// children are absent from the map's keys.
///
/// # Arguments
///
/// * `taxons` - Validated taxon nodes of the taxonomy.
///
/// # Returns
///
/// A map from each parent [`TaxonId`] to the IDs of its direct children, in input order.
///
/// # Example
///
/// ```rust,ignore
/// let map = build_taxonomy_map(&taxons);
/// let children_of_family = map.get(&TaxonId(2));
/// ```
pub fn build_taxonomy_map(taxons: &[Taxon]) -> HashMap<TaxonId, Vec<TaxonId>> {
    // Every distinct parent ID that appears in the data.
    let parent_ids: HashSet<TaxonId> = taxons.iter().filter_map(|taxon| taxon.parent_id).collect();

    // For each parent, collect its direct children in input order.
    parent_ids
        .into_iter()
        .map(|parent_id| {
            let children = taxons
                .iter()
                .filter(|taxon| taxon.parent_id == Some(parent_id))
                .map(|taxon| taxon.id)
                .collect();
            (parent_id, children)
        })
        .collect()
}

/// Builds the full taxonomic tree with the species count of every node.
///
/// Roots are the taxa without a parent. A genus counts the species of the dataset
/// that point to it, and every other node counts the sum of its children, so the
/// number at a node is the species richness of that whole group. Siblings are sorted
/// by name for a deterministic order.
///
/// The hierarchy must already be valid (see
/// [`crate::ingestion::validate_hierarchy`]); taxa whose parent is missing are not
/// reachable from a root and are left out.
///
/// # Arguments
///
/// * `taxons` - Validated taxon nodes of the taxonomy.
/// * `species` - The species dataset used for the counts.
///
/// # Returns
///
/// The root nodes, each with its nested children.
///
/// # Example
///
/// ```rust,ignore
/// let tree = build_taxonomy_tree(&taxons, &species);
/// println!("{} has {} species", tree[0].taxon.name, tree[0].species_count);
/// ```
pub fn build_taxonomy_tree(taxons: &[Taxon], species: &[Species]) -> Vec<TaxonNode> {
    let children_map = build_taxonomy_map(taxons);
    let taxon_by_id: HashMap<TaxonId, &Taxon> = taxons.iter().map(|t| (t.id, t)).collect();
    let genus_counts = count_by_key(species, |sp| sp.taxonomy.genus_id);

    sort_nodes(
        taxons
            .iter()
            .filter(|taxon| taxon.parent_id.is_none())
            .map(|root| build_node(root, &children_map, &taxon_by_id, &genus_counts))
            .collect(),
    )
}

/// Builds one node and, recursively, its children.
///
/// Recursion ends because every node has exactly one parent: a parent cycle can
/// never be reached by walking down from a root.
fn build_node(
    taxon: &Taxon,
    children_map: &HashMap<TaxonId, Vec<TaxonId>>,
    taxon_by_id: &HashMap<TaxonId, &Taxon>,
    genus_counts: &HashMap<u64, usize>,
) -> TaxonNode {
    let children = sort_nodes(
        children_map
            .get(&taxon.id)
            .into_iter()
            .flatten()
            .filter_map(|child_id| taxon_by_id.get(child_id).copied())
            .map(|child| build_node(child, children_map, taxon_by_id, genus_counts))
            .collect(),
    );

    let own_species = if taxon.rank == TaxonomicRank::Genus {
        genus_counts.get(&taxon.id.0).copied().unwrap_or(0)
    } else {
        0
    };

    TaxonNode {
        taxon: taxon.clone(),
        species_count: own_species + children.iter().map(|c| c.species_count).sum::<usize>(),
        children,
    }
}

/// Sorts sibling nodes by name, then by ID, for a deterministic order.
fn sort_nodes(mut nodes: Vec<TaxonNode>) -> Vec<TaxonNode> {
    nodes.sort_by(|a, b| {
        a.taxon
            .name
            .cmp(&b.taxon.name)
            .then_with(|| a.taxon.id.0.cmp(&b.taxon.id.0))
    });
    nodes
}

/// Returns the lineage of a taxon, from the taxon itself up to the root.
///
/// The walk stops when it meets an already visited node or an unknown parent, so
/// data with a parent cycle cannot make this function loop forever.
///
/// # Arguments
///
/// * `taxon_id` - The taxon whose lineage is requested.
/// * `map` - All taxa indexed by their [`TaxonId`].
///
/// # Returns
///
/// The taxon followed by its ancestors, nearest first. Empty when `taxon_id` is unknown.
///
/// # Example
///
/// ```rust,ignore
/// let lineage = get_lineage(&TaxonId(3), &taxon_by_id);
/// // ["Shorea", "Dipterocarpaceae", "Plantae"]
/// ```
pub fn get_lineage<T: Borrow<Taxon>>(taxon_id: &TaxonId, map: &HashMap<TaxonId, T>) -> Vec<Taxon> {
    let lookup = |id: &TaxonId| map.get(id).map(Borrow::<Taxon>::borrow);

    // Walk from the taxon up through its parents. A chain can never hold more
    // distinct taxa than the map, so `take` also stops an endless parent cycle.
    let chain: Vec<&Taxon> = std::iter::successors(lookup(taxon_id), |taxon| {
        taxon.parent_id.as_ref().and_then(lookup)
    })
    .take(map.len())
    .collect();

    // Keep the chain up to the first taxon that was already visited (cycle guard).
    let end = (0..chain.len())
        .find(|&i| chain[..i].iter().any(|prev| prev.id == chain[i].id))
        .unwrap_or(chain.len());

    chain[..end].iter().map(|taxon| (*taxon).clone()).collect()
}

/// Collects every species located under a target taxon.
///
/// A species belongs to the subtree when its genus is the target or one of the
/// target's descendants, so a genus target returns that genus' species and a
/// family target returns the species of all its genera.
///
/// # Arguments
///
/// * `target` - Root of the subtree to explore.
/// * `map` - Parent-to-children map produced by [`build_taxonomy_map`].
/// * `species` - The species dataset to filter.
///
/// # Returns
///
/// Clones of the species whose `taxonomy.genus_id` lies in the subtree.
///
/// # Example
///
/// ```rust,ignore
/// let family_species = get_subtree_species(&TaxonId(2), &map, &species);
/// ```
pub fn get_subtree_species(
    target: &TaxonId,
    map: &HashMap<TaxonId, Vec<TaxonId>>,
    species: &[Species],
) -> Vec<Species> {
    // Telusuri semua takson di bawah target, satu tingkat per langkah.
    // `take` membatasi jumlah tingkat, jadi data dengan cycle tidak membuat loop tanpa akhir.
    let descendant_ids: HashSet<TaxonId> = std::iter::successors(Some(vec![*target]), |level| {
        let next: Vec<TaxonId> = level
            .iter()
            .flat_map(|id| map.get(id).into_iter().flatten().copied())
            .collect();
        (!next.is_empty()).then_some(next)
    })
    .take(map.len() + 1)
    .flatten()
    .collect();

    // Ambil spesies yang genus-nya berada di dalam subtree.
    species
        .iter()
        .filter(|sp| descendant_ids.contains(&TaxonId(sp.taxonomy.genus_id)))
        .cloned()
        .collect()
}

/// Names of every taxon with rank `Genus`.
///
/// Re-exported from [`crate::gap_analysis::extract_our_genera`] so there is a
/// single implementation; see that function for arguments, return value and example.
pub use crate::gap_analysis::extract_our_genera;

#[cfg(test)]
mod tests {
    use super::*;
    use kalimantanbio_shared::core::TaxonomicRank;

    // 1. TAXONOMY MAP TESTS
    // Tujuan:
    // Menguji pembentukan peta hubungan parent-child antar takson.

    #[test]
    fn test_build_taxonomy_map() {
        let taxons = vec![
            Taxon {
                id: TaxonId(2),
                name: "Dipterocarpaceae".to_string(),
                rank: TaxonomicRank::Family,
                parent_id: None,
            },
            Taxon {
                id: TaxonId(3),
                name: "Shorea".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(2)),
            },
            Taxon {
                id: TaxonId(4),
                name: "Hopea".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(2)),
            },
        ];

        let result = build_taxonomy_map(&taxons);

        assert_eq!(result.get(&TaxonId(2)), Some(&vec![TaxonId(3), TaxonId(4)]));

        assert_eq!(result.len(), 1);
    }

    // 2. TAXONOMIC LINEAGE TESTS
    // Tujuan:
    // Menguji penelusuran hierarki takson dari suatu node
    // menuju parent hingga mencapai root.

    #[test]
    fn test_get_lineage() {
        let taxons = vec![
            Taxon {
                id: TaxonId(1),
                name: "Plantae".to_string(),
                rank: TaxonomicRank::Kingdom,
                parent_id: None,
            },
            Taxon {
                id: TaxonId(2),
                name: "Dipterocarpaceae".to_string(),
                rank: TaxonomicRank::Family,
                parent_id: Some(TaxonId(1)),
            },
            Taxon {
                id: TaxonId(3),
                name: "Shorea".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(2)),
            },
        ];

        let map: HashMap<TaxonId, Taxon> =
            taxons.into_iter().map(|taxon| (taxon.id, taxon)).collect();

        let lineage = get_lineage(&TaxonId(3), &map);

        let names: Vec<&str> = lineage.iter().map(|taxon| taxon.name.as_str()).collect();

        assert_eq!(names, vec!["Shorea", "Dipterocarpaceae", "Plantae"]);

        assert!(get_lineage(&TaxonId(999), &map).is_empty());
    }

    #[test]
    fn test_get_lineage_stops_on_cycle() {
        let taxons = vec![
            Taxon {
                id: TaxonId(1),
                name: "A".to_string(),
                rank: TaxonomicRank::Family,
                parent_id: Some(TaxonId(2)),
            },
            Taxon {
                id: TaxonId(2),
                name: "B".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(1)),
            },
        ];

        let map: HashMap<TaxonId, Taxon> =
            taxons.into_iter().map(|taxon| (taxon.id, taxon)).collect();

        let lineage = get_lineage(&TaxonId(2), &map);

        assert_eq!(lineage.len(), 2);
    }

    // 3. GENUS EXTRACTION TESTS
    // Tujuan:
    // Menguji ekstraksi takson yang memiliki tingkatan (rank) genus.

    #[test]
    fn test_extract_our_genera() {
        let taxa = vec![
            Taxon {
                id: TaxonId(1),
                name: "Dipterocarpaceae".to_string(),
                rank: TaxonomicRank::Family,
                parent_id: None,
            },
            Taxon {
                id: TaxonId(2),
                name: "Shorea".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(1)),
            },
            Taxon {
                id: TaxonId(3),
                name: "Hopea".to_string(),
                rank: TaxonomicRank::Genus,
                parent_id: Some(TaxonId(1)),
            },
        ];

        let result = extract_our_genera(&taxa);

        assert_eq!(result.len(), 2);
        assert!(result.contains("Shorea"));
        assert!(result.contains("Hopea"));
        assert!(!result.contains("Dipterocarpaceae"));
    }
}

//! Module 3 — Taxon-Based Species Explorer.
//!
//! Lets a user select any taxon (order, family, genus, ...) and see where it sits in
//! the hierarchy, what it contains, and which species belong to it.

use std::collections::HashMap;

use kalimantanbio_shared::core::Species;

use crate::diversity::calculate_diversity;
use crate::taxonomictree::{build_taxonomy_map, get_lineage, get_subtree_species};
use crate::types::{Taxon, TaxonExploration, TaxonId};

/// Explores one taxon: its lineage, its direct children, its species and their diversity.
///
/// # Arguments
///
/// * `target` - The taxon the user selected.
/// * `taxons` - Validated taxon nodes of the taxonomy.
/// * `species` - The species dataset to search.
///
/// # Returns
///
/// `Some(TaxonExploration)` when `target` exists in `taxons`, otherwise `None`.
///
/// # Example
///
/// ```rust,ignore
/// if let Some(view) = explore_taxon(&TaxonId(2), &taxons, &species) {
///     println!("{} species in {}", view.species.len(), view.taxon.name);
/// }
/// ```
pub fn explore_taxon(
    target: &TaxonId,
    taxons: &[Taxon],
    species: &[Species],
) -> Option<TaxonExploration> {
    let taxon_by_id: HashMap<TaxonId, Taxon> = taxons
        .iter()
        .cloned()
        .map(|taxon| (taxon.id, taxon))
        .collect();
    let taxon = taxon_by_id.get(target)?.clone();

    let children_map = build_taxonomy_map(taxons);
    let mut children: Vec<Taxon> = children_map
        .get(target)
        .into_iter()
        .flatten()
        .filter_map(|child_id| taxon_by_id.get(child_id).cloned())
        .collect();
    children.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.0.cmp(&b.id.0)));

    let subtree_species = get_subtree_species(target, &children_map, species);
    let diversity = calculate_diversity(&subtree_species);

    Some(TaxonExploration {
        lineage: get_lineage(target, &taxon_by_id),
        taxon,
        children,
        species: subtree_species,
        diversity,
    })
}

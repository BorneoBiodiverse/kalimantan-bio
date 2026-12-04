//! Module 3 — Taxonomic Distribution Summary.
//!
//! Summarizes how members of a selected taxonomic group (or the full dataset)
//! are distributed across geographic regions (provinces and regencies) using
//! [`Species`] and [`Observation`] records.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use kalimantanbio_shared::core::{Observation, Species};

use crate::types::{RegionDistribution, TaxonomicDistribution};

/// Summarizes the geographic distribution of a taxonomic group across regions.
///
/// When `taxon_name` is `Some(name)`, only species belonging to that taxon at any
/// rank (kingdom through species, case-insensitive) are included. When `None`,
/// all species in the dataset are summarized. Observations with blank province
/// names are ignored.
///
/// # Arguments
///
/// * `taxon_name` - Optional taxon name to filter by (case-insensitive).
/// * `species` - The species dataset.
/// * `observations` - Observation records containing province and regency metadata.
///
/// # Returns
///
/// A [`TaxonomicDistribution`] listing per-province species counts, observation
/// counts, individual totals, and regencies, sorted by `species_count` descending,
/// then `observation_count` descending, then `province_name` ascending.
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
    let matched_species: Vec<&Species> = match taxon_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(query) => species
            .iter()
            .filter(|sp| species_matches_taxon(sp, query))
            .collect(),
        None => species.iter().collect(),
    };

    let matched_ids: HashSet<u64> = matched_species.iter().map(|sp| sp.id).collect();
    let label = taxon_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("All")
        .to_string();

    // province -> (species_ids, kabupaten_names, obs_count, total_individuals)
    let mut by_province: BTreeMap<String, (HashSet<u64>, BTreeSet<String>, usize, i64)> =
        BTreeMap::new();
    let mut observed_species: HashSet<u64> = HashSet::new();

    for obs in observations
        .iter()
        .filter(|obs| matched_ids.contains(&obs.species_id))
    {
        let province = obs.province_name.trim();
        if province.is_empty() {
            continue;
        }
        observed_species.insert(obs.species_id);
        let entry = by_province
            .entry(province.to_string())
            .or_insert_with(|| (HashSet::new(), BTreeSet::new(), 0, 0));
        entry.0.insert(obs.species_id);
        let kabupaten = obs.kabupaten_name.trim();
        if !kabupaten.is_empty() {
            entry.1.insert(kabupaten.to_string());
        }
        entry.2 += 1;
        entry.3 += i64::from(obs.count.max(0));
    }

    let mut regions: Vec<RegionDistribution> = by_province
        .into_iter()
        .map(
            |(
                province_name,
                (species_ids, kabupaten_set, observation_count, total_individuals),
            )| {
                RegionDistribution {
                    province_name,
                    kabupaten_names: kabupaten_set.into_iter().collect(),
                    species_count: species_ids.len(),
                    observation_count,
                    total_individuals,
                }
            },
        )
        .collect();

    regions.sort_by(|a, b| {
        b.species_count
            .cmp(&a.species_count)
            .then_with(|| b.observation_count.cmp(&a.observation_count))
            .then_with(|| a.province_name.cmp(&b.province_name))
    });

    TaxonomicDistribution {
        taxon_name: label,
        total_species: matched_ids.len(),
        observed_species_count: observed_species.len(),
        regions,
    }
}

fn species_matches_taxon(sp: &Species, query: &str) -> bool {
    let t = &sp.taxonomy;
    [
        t.kingdom.as_str(),
        t.phylum_division.as_str(),
        t.class.as_str(),
        t.order.as_str(),
        t.family.as_str(),
        t.genus.as_str(),
        sp.scientific_name.as_str(),
    ]
    .iter()
    .any(|name| name.trim().eq_ignore_ascii_case(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kalimantanbio_shared::core::Taxonomy;

    fn sample_species(id: u64, name: &str, family: &str, genus: &str) -> Species {
        Species {
            id,
            scientific_name: name.to_string(),
            common_name: String::new(),
            description: String::new(),
            species_type: "Endemic".to_string(),
            iucn: "CR".to_string(),
            cites: "-".to_string(),
            p106: "-".to_string(),
            is_verified: true,
            image_url: None,
            taxonomy: Taxonomy {
                kingdom: "Animalia".to_string(),
                kingdom_id: 1,
                phylum_division: "Chordata".to_string(),
                phylum_division_id: 2,
                class: "Mammalia".to_string(),
                class_id: 3,
                order: "Primates".to_string(),
                order_id: 4,
                family: family.to_string(),
                family_id: 5,
                genus: genus.to_string(),
                genus_id: 6,
            },
            habitats: Default::default(),
            characteristics: Default::default(),
            observation_count: 1,
            recorded_individuals_total: 1,
            latest_observation_year: Some(2025),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn sample_obs(
        id: u64,
        species_id: u64,
        province: &str,
        kabupaten: &str,
        count: i32,
    ) -> Observation {
        Observation {
            id,
            species_id,
            latitude: -2.0,
            longitude: 112.0,
            date: "2025-05-01".to_string(),
            count,
            is_verified: true,
            source_method: "Line transect".to_string(),
            kabupaten_id: id,
            kabupaten_name: kabupaten.to_string(),
            province_name: province.to_string(),
        }
    }

    #[test]
    fn test_summarize_distribution_for_family() {
        let species = vec![
            sample_species(1, "Pongo pygmaeus", "Hominidae", "Pongo"),
            sample_species(2, "Pongo abelii", "Hominidae", "Pongo"),
            sample_species(3, "Neofelis diardi", "Felidae", "Neofelis"),
        ];
        let observations = vec![
            sample_obs(1, 1, "Kalimantan Tengah", "Kotawaringin Barat", 4),
            sample_obs(2, 1, "Kalimantan Tengah", "Seruyan", 3),
            sample_obs(3, 2, "Kalimantan Tengah", "Palangka Raya", 2),
            sample_obs(4, 3, "Kalimantan Timur", "Kutai Kartanegara", 1),
        ];

        let summary = summarize_taxonomic_distribution(Some("hominidae"), &species, &observations);

        assert_eq!(summary.taxon_name, "hominidae");
        assert_eq!(summary.total_species, 2);
        assert_eq!(summary.observed_species_count, 2);
        assert_eq!(summary.regions.len(), 1);
        assert_eq!(summary.regions[0].province_name, "Kalimantan Tengah");
        assert_eq!(summary.regions[0].species_count, 2);
        assert_eq!(summary.regions[0].observation_count, 3);
        assert_eq!(summary.regions[0].total_individuals, 9);
        assert_eq!(
            summary.regions[0].kabupaten_names,
            vec!["Kotawaringin Barat", "Palangka Raya", "Seruyan"]
        );
    }

    #[test]
    fn test_summarize_distribution_all_and_unknown_taxon() {
        let species = vec![
            sample_species(1, "Pongo pygmaeus", "Hominidae", "Pongo"),
            sample_species(2, "Neofelis diardi", "Felidae", "Neofelis"),
        ];
        let observations = vec![
            sample_obs(1, 1, "Kalimantan Tengah", "Seruyan", 3),
            sample_obs(2, 2, "Kalimantan Timur", "Berau", 2),
        ];

        let all = summarize_taxonomic_distribution(None, &species, &observations);
        assert_eq!(all.taxon_name, "All");
        assert_eq!(all.total_species, 2);
        assert_eq!(all.regions.len(), 2);

        let missing = summarize_taxonomic_distribution(Some("Nothing"), &species, &observations);
        assert_eq!(missing.total_species, 0);
        assert_eq!(missing.observed_species_count, 0);
        assert!(missing.regions.is_empty());
    }
}

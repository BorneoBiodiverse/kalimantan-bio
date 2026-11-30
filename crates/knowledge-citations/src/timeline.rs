//! Research timelines, topic/location distributions, and publication coverage analysis.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kalimantanbio_shared::scoring::filter_by_threshold;
use kalimantanbio_shared::stats::{build_timeline, calculate_coverage_percentage, count_by_key};
use kalimantanbio_shared::text::normalize_text;

use crate::types::{CoverageRecord, Publication, ResearchTopic};

pub(crate) fn build_research_timeline(items: &[Publication]) -> BTreeMap<u16, usize> {
    build_timeline(items, |publication| publication.publication_year)
}

pub(crate) fn calculate_topic_distribution(items: &[Publication]) -> HashMap<ResearchTopic, usize> {
    let topics = items
        .iter()
        .flat_map(|publication| publication.topics.iter().map(canonical_topic))
        .collect::<Vec<_>>();
    count_by_key(&topics, Clone::clone)
}

pub(crate) fn calculate_location_distribution(items: &[Publication]) -> HashMap<String, usize> {
    let locations = items
        .iter()
        .flat_map(|publication| {
            publication
                .locations
                .iter()
                .map(|location| normalize_text(&location.name))
        })
        .collect::<Vec<_>>();
    count_by_key(&locations, Clone::clone)
}

pub(crate) fn calculate_coverage_score(available: usize, total: usize) -> f64 {
    calculate_coverage_percentage(available, total)
}

pub(crate) fn find_understudied_species(
    coverage: &[CoverageRecord],
    threshold: usize,
) -> Vec<&CoverageRecord> {
    let threshold_f64 = threshold as f64;
    filter_by_threshold(
        coverage
            .iter()
            .map(|record| (record, -(record.publication_count as f64)))
            .collect(),
        -threshold_f64,
    )
    .into_iter()
    .map(|(record, _)| record)
    .collect()
}

fn canonical_topic(topic: &ResearchTopic) -> ResearchTopic {
    match topic {
        ResearchTopic::Other(value) => ResearchTopic::Other(normalize_text(value)),
        _ => topic.clone(),
    }
}

pub(crate) fn calculate_entity_coverage(
    items: &[Publication],
    species_ids: &[u64],
) -> Vec<CoverageRecord> {
    let species_index = build_species_index(items);
    let publication_years = items
        .iter()
        .map(|publication| (publication.id.as_str(), publication.publication_year))
        .collect::<HashMap<_, _>>();
    let ids = if species_ids.is_empty() {
        items
            .iter()
            .flat_map(|publication| publication.species_ids.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        species_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };

    ids.into_iter()
        .map(|species_id| {
            let publication_ids = species_index
                .get(&species_id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let years = publication_ids
                .iter()
                .filter_map(|id| publication_years.get(id.as_str()).copied())
                .collect::<Vec<_>>();
            CoverageRecord {
                entity_name: species_id.to_string(),
                publication_count: publication_ids.len(),
                species_count: 1,
                first_year: years.iter().copied().min(),
                latest_year: years.into_iter().max(),
            }
        })
        .collect()
}

fn build_species_index(items: &[Publication]) -> HashMap<u64, Vec<String>> {
    let mut index = HashMap::new();
    for publication in items {
        for species_id in &publication.species_ids {
            index
                .entry(*species_id)
                .or_insert_with(Vec::new)
                .push(publication.id.clone());
        }
    }
    index
}

//! Publication search, analysis, and biodiversity knowledge-network construction.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::scoring::rank_by_score;
use kalimantanbio_shared::text::normalize_text;

use crate::ingestion::{
    deduplicate_publications, normalize_publication, normalized_topic, parse_publications,
    topic_label, validate_publication,
};
use crate::timeline::{
    build_research_timeline, calculate_coverage_score, calculate_entity_coverage,
    calculate_location_distribution, calculate_topic_distribution, find_understudied_species,
};
use crate::types::{
    KnowledgeEdge, KnowledgeGraph, KnowledgeInput, KnowledgeNetwork, KnowledgeNode,
    KnowledgeNodeKind, KnowledgeQuery, KnowledgeReport, ModuleError, Publication, PublicationQuery,
    RankedPublication, ResearchTopic,
};

/// Explore biodiversity knowledge across the supplied publications.
///
/// The pipeline validates, normalizes and deduplicates the dataset, filters
/// publications using every supplied criterion, and assembles timeline,
/// coverage, understudied-species and knowledge-network results.
///
/// The timeline, the distributions and the network describe the matching
/// publications only. Coverage and understudied species always use the complete
/// dataset, because narrowing the search must not make a species look less
/// studied. An empty dataset is an error; a valid query with no matches returns
/// an empty ranked list, timeline, distributions and network.
///
/// # Arguments
///
/// * `query` - Exploration criteria (species, topic, location, year and text).
/// * `publications` - The publication dataset, typically from a fixture or adapter.
///
/// # Returns
///
/// A report containing ranked matches and research coverage, or a validation
/// error if the query or any publication is invalid.
///
/// # Errors
///
/// Returns [`ModuleError::Empty`] for an empty dataset and
/// [`ModuleError::Validation`] for invalid query bounds or publication metadata.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::explore_knowledge;
/// use knowledge_citations::types::{KnowledgeQuery, Publication, SourceType};
///
/// let query = KnowledgeQuery::default();
/// let publication = Publication {
///     id: String::from("pub-1"),
///     title: String::from("Borneo Flora"),
///     abstract_text: None,
///     publication_year: 2021,
///     authors: vec![],
///     venue: None,
///     doi: None,
///     url: None,
///     source_type: SourceType::JournalArticle,
///     species_ids: vec![1],
///     taxon_names: vec![],
///     topics: vec![],
///     locations: vec![],
///     citation_count: None,
/// };
/// let report = explore_knowledge(&query, &[publication]).unwrap();
/// assert_eq!(report.ranked_publications.len(), 1);
/// ```
pub fn explore_knowledge(
    query: &KnowledgeQuery,
    publications: &[Publication],
) -> Result<KnowledgeReport, ModuleError> {
    validate_knowledge_query(query)?;
    if publications.is_empty() {
        return Err(ModuleError::Empty(String::from(
            "publication dataset is empty",
        )));
    }

    let normalized = publications
        .iter()
        .cloned()
        .map(normalize_publication)
        .collect::<Vec<_>>();
    for publication in &normalized {
        validate_publication(publication)?;
    }
    let publications = deduplicate_publications(&normalized);
    let publication_query = PublicationQuery {
        text: query.text.clone(),
        species_id: if query.species_ids.len() == 1 {
            query.species_ids.first().copied()
        } else {
            None
        },
        taxon_name: query.taxon_name.clone(),
        topic: query.topic.clone(),
        location: query.location.clone(),
        year_from: query.year_from,
        year_to: query.year_to,
        source_type: query.source_type.clone(),
    };
    let species_scope = query
        .species_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let species_scope_set = species_scope.iter().copied().collect::<HashSet<_>>();
    let matches = query_publications(&publications, &publication_query)
        .into_iter()
        .filter(|publication| {
            species_scope.is_empty()
                || publication
                    .species_ids
                    .iter()
                    .any(|species_id| species_scope_set.contains(species_id))
        })
        .collect::<Vec<_>>();
    let ranked = rank_publications(&matches, &publication_query);

    let matched = matches.into_iter().cloned().collect::<Vec<_>>();
    let timeline = build_research_timeline(&matched);
    let topic_distribution = calculate_topic_distribution(&matched)
        .into_iter()
        .map(|(topic, count)| (topic_label(&topic), count))
        .collect::<BTreeMap<_, _>>();
    let location_distribution = calculate_location_distribution(&matched)
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let coverage_scope = if query.species_ids.is_empty() {
        &query.coverage_species_ids
    } else {
        &query.species_ids
    };
    let coverage = calculate_entity_coverage(&publications, coverage_scope);
    let covered_species = coverage
        .iter()
        .filter(|record| record.publication_count > 0)
        .count();
    let coverage_score = calculate_coverage_score(covered_species, coverage.len());
    let understudied_threshold = query.understudied_threshold.unwrap_or(1);
    let understudied_records = find_understudied_species(&coverage, understudied_threshold);
    let understudied = understudied_records.into_iter().cloned().collect();
    let graph = build_knowledge_graph(&matched);

    Ok(KnowledgeReport {
        ranked_publications: ranked
            .into_iter()
            .map(|(publication, score)| RankedPublication {
                publication: publication.clone(),
                score,
            })
            .collect(),
        timeline,
        topic_distribution,
        location_distribution,
        coverage,
        coverage_score,
        understudied,
        graph,
    })
}

/// Convenience entry point for the knowledge exploration pipeline taking [`KnowledgeInput`] (§9).
///
/// Parses `input.raw_publications` as JSON and executes [`explore_knowledge`].
///
/// # Arguments
///
/// * `input` - Raw publication data string and exploration query.
///
/// # Returns
///
/// The same [`KnowledgeReport`] as [`explore_knowledge`].
///
/// # Errors
///
/// Returns [`ModuleError::Parse`] if publication data is invalid JSON, or
/// [`ModuleError::Validation`] / [`ModuleError::Empty`].
///
/// # Example
///
/// ```rust
/// use knowledge_citations::explore_knowledge_from_input;
/// use knowledge_citations::types::{KnowledgeInput, KnowledgeQuery};
///
/// let input = KnowledgeInput {
///     raw_publications: String::from(r#"[{"id":"p1","title":"Forest Study","publication_year":2021,"authors":[],"source_type":"JournalArticle","species_ids":[1],"taxon_names":[],"topics":[],"locations":[]}]"#),
///     query: KnowledgeQuery::default(),
/// };
/// let report = explore_knowledge_from_input(&input).unwrap();
/// assert_eq!(report.ranked_publications.len(), 1);
/// ```
pub fn explore_knowledge_from_input(
    input: &KnowledgeInput,
) -> Result<KnowledgeReport, ModuleError> {
    let publications = parse_publications(&input.raw_publications)?;
    explore_knowledge(&input.query, &publications)
}

/// Find publications that discuss a given species entity from `kalimantanbio-shared`.
///
/// Matches publication records by species ID, taxonomic genus or family, or
/// scientific name.
///
/// # Arguments
///
/// * `items` - The publication dataset.
/// * `species` - A species entity from `kalimantanbio-shared`.
///
/// # Returns
///
/// References to publications discussing the species.
///
/// # Example
///
/// ```rust
/// use kalimantanbio_shared::core::{Species, Taxonomy};
/// use knowledge_citations::publications_for_species_entity;
/// use knowledge_citations::types::{Publication, SourceType};
///
/// let species = Species {
///     id: 1,
///     scientific_name: String::from("Pongo pygmaeus"),
///     common_name: String::from("Bornean Orangutan"),
///     description: String::new(),
///     species_type: String::from("Endemic"),
///     iucn: String::from("CR"),
///     cites: String::from("Appendix I"),
///     p106: String::from("Dilindungi"),
///     is_verified: true,
///     image_url: None,
///     taxonomy: Taxonomy {
///         kingdom: String::from("Animalia"),
///         kingdom_id: 1,
///         phylum_division: String::from("Chordata"),
///         phylum_division_id: 2,
///         class: String::from("Mammalia"),
///         class_id: 3,
///         order: String::from("Primates"),
///         order_id: 4,
///         family: String::from("Hominidae"),
///         family_id: 5,
///         genus: String::from("Pongo"),
///         genus_id: 6,
///     },
///     habitats: std::collections::HashSet::new(),
///     characteristics: std::collections::HashSet::new(),
///     observation_count: 5,
///     recorded_individuals_total: 10,
///     latest_observation_year: Some(2023),
///     created_at: String::new(),
///     updated_at: String::new(),
/// };
/// let publication = Publication {
///     id: String::from("pub-1"),
///     title: String::from("Pongo pygmaeus nesting patterns"),
///     abstract_text: None,
///     publication_year: 2021,
///     authors: vec![],
///     venue: None,
///     doi: None,
///     url: None,
///     source_type: SourceType::JournalArticle,
///     species_ids: vec![1],
///     taxon_names: vec![String::from("Pongo")],
///     topics: vec![],
///     locations: vec![],
///     citation_count: None,
/// };
/// let publications = vec![publication];
/// let matches = publications_for_species_entity(&publications, &species);
/// assert_eq!(matches.len(), 1);
/// ```
pub fn publications_for_species_entity<'a>(
    items: &'a [Publication],
    species: &Species,
) -> Vec<&'a Publication> {
    items
        .iter()
        .filter(|publication| {
            publication.species_ids.contains(&species.id)
                || publication.taxon_names.iter().any(|taxon| {
                    let norm = normalize_text(taxon);
                    norm == normalize_text(&species.taxonomy.genus)
                        || norm == normalize_text(&species.taxonomy.family)
                })
                || publication_matches_text(publication, &species.scientific_name)
        })
        .collect()
}

fn validate_knowledge_query(query: &KnowledgeQuery) -> Result<(), ModuleError> {
    if let (Some(from), Some(to)) = (query.year_from, query.year_to) {
        if from > to {
            return Err(ModuleError::Validation(String::from(
                "year_from must not be later than year_to",
            )));
        }
    }
    if query
        .text
        .as_deref()
        .is_some_and(|value| normalize_text(value).is_empty())
    {
        return Err(ModuleError::Validation(String::from(
            "text query must not be blank",
        )));
    }
    if query
        .taxon_name
        .as_deref()
        .is_some_and(|value| normalize_text(value).is_empty())
    {
        return Err(ModuleError::Validation(String::from(
            "taxon name query must not be blank",
        )));
    }
    if query
        .location
        .as_deref()
        .is_some_and(|value| normalize_text(value).is_empty())
    {
        return Err(ModuleError::Validation(String::from(
            "location query must not be blank",
        )));
    }
    Ok(())
}

fn query_publications<'a>(
    items: &'a [Publication],
    query: &PublicationQuery,
) -> Vec<&'a Publication> {
    items
        .iter()
        .filter(|publication| publication_matches(publication, query))
        .collect()
}

pub(crate) fn publication_matches(publication: &Publication, query: &PublicationQuery) -> bool {
    query.species_id.is_none_or(|id| {
        !publications_for_species(std::slice::from_ref(publication), id).is_empty()
    }) && query.taxon_name.as_deref().is_none_or(|taxon| {
        !publications_for_taxon(std::slice::from_ref(publication), taxon).is_empty()
    }) && query.topic.as_ref().is_none_or(|topic| {
        !publications_for_topic(std::slice::from_ref(publication), topic).is_empty()
    }) && query.location.as_deref().is_none_or(|location| {
        !publications_for_location(std::slice::from_ref(publication), location).is_empty()
    }) && query
        .year_from
        .is_none_or(|year| publication.publication_year >= year)
        && query
            .year_to
            .is_none_or(|year| publication.publication_year <= year)
        && query
            .source_type
            .as_ref()
            .is_none_or(|source_type| &publication.source_type == source_type)
        && query
            .text
            .as_deref()
            .is_none_or(|text| publication_matches_text(publication, text))
}

pub(crate) fn publications_for_species(
    items: &[Publication],
    species_id: u64,
) -> Vec<&Publication> {
    items
        .iter()
        .filter(|publication| publication.species_ids.contains(&species_id))
        .collect()
}

pub(crate) fn publications_for_taxon<'a>(
    items: &'a [Publication],
    taxon: &str,
) -> Vec<&'a Publication> {
    let query = normalize_text(taxon);
    items
        .iter()
        .filter(|publication| {
            publication
                .taxon_names
                .iter()
                .any(|name| normalize_text(name).contains(&query))
        })
        .collect()
}

pub(crate) fn publications_for_topic<'a>(
    items: &'a [Publication],
    topic: &ResearchTopic,
) -> Vec<&'a Publication> {
    items
        .iter()
        .filter(|publication| {
            publication
                .topics
                .iter()
                .any(|item| normalized_topic(item) == normalized_topic(topic))
        })
        .collect()
}

pub(crate) fn publications_for_location<'a>(
    items: &'a [Publication],
    location: &str,
) -> Vec<&'a Publication> {
    let query = normalize_text(location);
    items
        .iter()
        .filter(|publication| {
            publication.locations.iter().any(|item| {
                std::iter::once(item.name.as_str())
                    .chain(item.province.iter().map(String::as_str))
                    .chain(item.regency.iter().map(String::as_str))
                    .any(|value| normalize_text(value) == query)
            })
        })
        .collect()
}

fn publication_matches_text(publication: &Publication, query: &str) -> bool {
    let fields = searchable_fields(publication);
    let tokens = normalize_text(query)
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    !tokens.is_empty()
        && tokens.iter().all(|token| {
            fields
                .iter()
                .any(|field| normalize_text(field).contains(token))
        })
}

fn searchable_fields(publication: &Publication) -> Vec<String> {
    let mut fields = vec![publication.title.clone()];
    fields.extend(publication.abstract_text.iter().cloned());
    fields.extend(publication.authors.iter().map(|author| author.name.clone()));
    fields.extend(publication.venue.iter().cloned());
    fields.extend(publication.taxon_names.iter().cloned());
    fields.extend(publication.topics.iter().map(topic_label));
    for location in &publication.locations {
        fields.push(location.name.clone());
        fields.extend(location.province.iter().cloned());
        fields.extend(location.regency.iter().cloned());
    }
    fields
}

fn score_publication_relevance(publication: &Publication, query: &PublicationQuery) -> f64 {
    let mut weighted = Vec::new();
    if let Some(species_id) = query.species_id {
        weighted.push((
            f64::from(publication.species_ids.contains(&species_id)),
            4.0,
        ));
    }
    if let Some(text) = query.text.as_deref() {
        weighted.push((text_relevance(publication, text), 5.0));
    }
    if query.taxon_name.is_some() {
        weighted.push((1.0, 3.0));
    }
    if query.topic.is_some() {
        weighted.push((1.0, 3.0));
    }
    if query.location.is_some() {
        weighted.push((1.0, 3.0));
    }
    if query.year_from.is_some() || query.year_to.is_some() {
        weighted.push((1.0, 1.0));
    }
    if query.source_type.is_some() {
        weighted.push((1.0, 1.0));
    }
    let total_weight = weighted.iter().map(|(_, weight)| weight).sum::<f64>();
    if total_weight == 0.0 {
        return 0.0;
    }
    weighted
        .iter()
        .map(|(score, weight)| score * weight)
        .sum::<f64>()
        / total_weight
}

fn text_relevance(publication: &Publication, query: &str) -> f64 {
    let tokens = normalize_text(query)
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if tokens.is_empty() {
        return 0.0;
    }
    let title = normalize_text(&publication.title);
    let abstract_text = publication
        .abstract_text
        .as_deref()
        .map(normalize_text)
        .unwrap_or_default();
    let other_fields = searchable_fields(publication)
        .into_iter()
        .skip(1)
        .map(|field| normalize_text(&field))
        .collect::<Vec<_>>();
    let total = tokens
        .iter()
        .map(|token| {
            if title.contains(token) {
                3.0
            } else if abstract_text.contains(token) {
                2.0
            } else if other_fields.iter().any(|field| field.contains(token)) {
                1.0
            } else {
                0.0
            }
        })
        .sum::<f64>();
    total / (tokens.len() as f64 * 3.0)
}

pub(crate) fn rank_publications<'a>(
    items: &[&'a Publication],
    query: &PublicationQuery,
) -> Vec<(&'a Publication, f64)> {
    let scored = items
        .iter()
        .map(|publication| {
            (
                *publication,
                score_publication_relevance(publication, query),
            )
        })
        .collect::<Vec<_>>();
    let mut ranked = rank_by_score(scored);
    ranked.sort_by(|(left, left_score), (right, right_score)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| right.publication_year.cmp(&left.publication_year))
            .then_with(|| {
                right
                    .citation_count
                    .unwrap_or_default()
                    .cmp(&left.citation_count.unwrap_or_default())
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    ranked
}

pub(crate) fn build_knowledge_graph(items: &[Publication]) -> KnowledgeGraph {
    let mut nodes = BTreeMap::<String, KnowledgeNode>::new();
    let mut edges = BTreeSet::<(String, String, String)>::new();
    for publication in items {
        let publication_id = format!("publication:{}", publication.id);
        nodes.insert(
            publication_id.clone(),
            KnowledgeNode {
                id: publication_id.clone(),
                kind: KnowledgeNodeKind::Publication,
                label: publication.title.clone(),
            },
        );
        for species_id in &publication.species_ids {
            let id = format!("species:{species_id}");
            nodes.entry(id.clone()).or_insert_with(|| KnowledgeNode {
                id: id.clone(),
                kind: KnowledgeNodeKind::Species,
                label: species_id.to_string(),
            });
            edges.insert((id, publication_id.clone(), String::from("discussed_in")));
        }
        for topic in &publication.topics {
            let label = topic_label(topic);
            let id = format!("topic:{}", normalize_text(&label));
            nodes.entry(id.clone()).or_insert_with(|| KnowledgeNode {
                id: id.clone(),
                kind: KnowledgeNodeKind::Topic,
                label,
            });
            edges.insert((publication_id.clone(), id, String::from("about")));
        }
        for location in &publication.locations {
            let label = location.name.clone();
            let id = format!("location:{}", normalize_text(&label));
            nodes.entry(id.clone()).or_insert_with(|| KnowledgeNode {
                id: id.clone(),
                kind: KnowledgeNodeKind::Location,
                label,
            });
            edges.insert((publication_id.clone(), id, String::from("studied_at")));
        }
        for author in &publication.authors {
            let label = author.name.clone();
            let identity = author
                .id
                .as_deref()
                .map(normalize_text)
                .unwrap_or_else(|| normalize_text(&label));
            let id = format!("researcher:{identity}");
            nodes.entry(id.clone()).or_insert_with(|| KnowledgeNode {
                id: id.clone(),
                kind: KnowledgeNodeKind::Researcher,
                label,
            });
            edges.insert((publication_id.clone(), id, String::from("written_by")));
        }
    }
    KnowledgeNetwork {
        nodes: nodes.into_values().collect(),
        edges: edges
            .into_iter()
            .map(|(source, target, relation)| KnowledgeEdge {
                source,
                target,
                relation,
            })
            .collect(),
    }
}

/// Find publications that share species, topics, study locations, or researchers
/// with the given publication in the knowledge network.
///
/// # Arguments
///
/// * `graph` - The biodiversity knowledge network.
/// * `publication_id` - Identifier of the source publication.
/// * `items` - Candidate publication records.
///
/// # Returns
///
/// References to related publications from `items`.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::types::KnowledgeQuery;
/// use knowledge_citations::{explore_knowledge, parse_publications, related_publications};
///
/// let items = parse_publications(r#"[
///     {"id":"p1","title":"Diet","publication_year":2020,"authors":[],"source_type":"JournalArticle","species_ids":[1],"taxon_names":[],"topics":[],"locations":[]},
///     {"id":"p2","title":"Nests","publication_year":2021,"authors":[],"source_type":"JournalArticle","species_ids":[1],"taxon_names":[],"topics":[],"locations":[]}
/// ]"#).unwrap();
/// let report = explore_knowledge(&KnowledgeQuery::default(), &items).unwrap();
/// let related = related_publications(&report.graph, "p1", &items);
/// assert_eq!(related[0].id, "p2");
/// ```
pub fn related_publications<'a>(
    graph: &KnowledgeGraph,
    publication_id: &str,
    items: &'a [Publication],
) -> Vec<&'a Publication> {
    let pub_node_id = format!("publication:{publication_id}");
    let mut connected_entities = HashSet::new();
    for edge in &graph.edges {
        if edge.target == pub_node_id {
            connected_entities.insert(&edge.source);
        } else if edge.source == pub_node_id {
            connected_entities.insert(&edge.target);
        }
    }
    if connected_entities.is_empty() {
        return Vec::new();
    }
    let mut related_pub_ids = HashSet::new();
    for edge in &graph.edges {
        if edge.target != pub_node_id
            && connected_entities.contains(&edge.source)
            && edge.target.starts_with("publication:")
        {
            if let Some(other_id) = edge.target.strip_prefix("publication:") {
                related_pub_ids.insert(other_id);
            }
        } else if edge.source != pub_node_id
            && connected_entities.contains(&edge.target)
            && edge.source.starts_with("publication:")
        {
            if let Some(other_id) = edge.source.strip_prefix("publication:") {
                related_pub_ids.insert(other_id);
            }
        }
    }
    items
        .iter()
        .filter(|publication| related_pub_ids.contains(publication.id.as_str()))
        .collect()
}

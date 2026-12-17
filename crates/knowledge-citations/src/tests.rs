use kalimantanbio_shared::core::Species;

use crate::citation::{export_citations, recommend_citations};
use crate::explorer::{
    build_knowledge_graph, explore_knowledge, explore_knowledge_from_input,
    publications_for_location, publications_for_species, publications_for_species_entity,
    publications_for_topic, related_publications,
};
use crate::ingestion::parse_publications;
use crate::species::label_report_species;
use crate::timeline::{calculate_entity_coverage, find_understudied_species};
use crate::types::{
    Author, CitationFormat, KnowledgeInput, KnowledgeQuery, LocationType, ModuleError, Publication,
    PublicationQuery, ResearchLocation, ResearchTopic, SourceType,
};

fn publication(
    id: &str,
    title: &str,
    year: u16,
    species_ids: Vec<u64>,
    topics: Vec<ResearchTopic>,
) -> Publication {
    Publication {
        id: id.to_owned(),
        title: title.to_owned(),
        abstract_text: None,
        publication_year: year,
        authors: vec![Author {
            id: None,
            name: String::from("A. Researcher"),
            affiliation: None,
        }],
        venue: Some(String::from("Borneo Journal")),
        doi: None,
        url: None,
        source_type: SourceType::JournalArticle,
        species_ids,
        taxon_names: vec![String::from("Shorea")],
        topics,
        locations: vec![ResearchLocation {
            name: String::from("Gunung Palung"),
            province: Some(String::from("Kalimantan Barat")),
            regency: None,
            location_type: LocationType::ConservationArea,
        }],
        citation_count: Some(2),
    }
}

#[test]
fn explores_and_reports_timeline_coverage_and_network() {
    let items = vec![
        publication(
            "p1",
            "Forest ecology",
            2020,
            vec![1, 1],
            vec![ResearchTopic::Ecology],
        ),
        publication(
            "p2",
            "Forest conservation",
            2022,
            vec![1],
            vec![ResearchTopic::Conservation],
        ),
    ];
    let query = KnowledgeQuery {
        text: Some(String::from("Forest ecology")),
        species_ids: vec![1, 2],
        ..KnowledgeQuery::default()
    };

    let report = explore_knowledge(&query, &items).expect("valid exploration");
    assert_eq!(report.ranked_publications.len(), 1);
    assert_eq!(report.timeline.get(&2020), Some(&1));
    // Only the matching publication is described, not the whole dataset.
    assert_eq!(report.timeline.get(&2022), None);
    assert_eq!(report.topic_distribution.get("Ecology"), Some(&1));
    assert_eq!(report.topic_distribution.get("Conservation"), None);
    assert_eq!(report.location_distribution.get("gunung palung"), Some(&1));
    assert!(!report
        .graph
        .nodes
        .iter()
        .any(|node| node.id == "publication:p2"));
    assert_eq!(report.coverage_score, 0.5);
    assert_eq!(report.understudied.len(), 1);
    assert_eq!(report.understudied[0].entity_name, "2");
    assert_eq!(report.understudied[0].publication_count, 0);
    assert_eq!(report.ranked_publications[0].score, 1.0);
    assert_eq!(report.ranked_publications[0].publication.id, "p1");
    assert!(report.graph.nodes.iter().any(|node| node.id == "species:1"));
    assert!(report
        .graph
        .edges
        .iter()
        .any(|edge| edge.relation == "discussed_in"));
    assert!(serde_json::to_string(&report).is_ok());
}

#[test]
fn scenario_1_species_to_publication_explorer() {
    let items = vec![
        publication("p1", "Orangutan study", 2020, vec![1], vec![]),
        publication("p2", "Clouded leopard survey", 2022, vec![4], vec![]),
        publication("p3", "Carnivore ecology", 2023, vec![4, 2], vec![]),
    ];

    let results = publications_for_species(&items, 4);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|p| p.species_ids.contains(&4)));
    assert_eq!(results[0].id, "p2");
    assert_eq!(results[1].id, "p3");
}

#[test]
fn scenario_2_research_topic_explorer() {
    let items = vec![
        publication(
            "p1",
            "Ecology paper",
            2020,
            vec![1],
            vec![ResearchTopic::Ecology],
        ),
        publication(
            "p2",
            "Conservation paper 1",
            2021,
            vec![1],
            vec![ResearchTopic::Conservation],
        ),
        publication(
            "p3",
            "Conservation paper 2",
            2022,
            vec![2],
            vec![ResearchTopic::Conservation],
        ),
    ];

    let conservation = publications_for_topic(&items, &ResearchTopic::Conservation);
    assert_eq!(conservation.len(), 2);
    assert!(conservation
        .iter()
        .all(|p| p.topics.contains(&ResearchTopic::Conservation)));
    // Check immutability of items
    assert_eq!(items.len(), 3);
}

#[test]
fn scenario_3_research_location_explorer() {
    let p_barat = publication("p1", "West Borneo study", 2020, vec![1], vec![]);
    let mut p_selatan = publication("p2", "South Borneo study", 2021, vec![1], vec![]);
    p_selatan.locations = vec![ResearchLocation {
        name: String::from("Meratus"),
        province: Some(String::from("Kalimantan Selatan")),
        regency: None,
        location_type: LocationType::Forest,
    }];
    let items = vec![p_barat, p_selatan];

    let results = publications_for_location(&items, "Kalimantan Barat");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, "p1");
}

#[test]
fn scenario_4_coverage_and_understudied_species() {
    let items = vec![
        publication("p1", "Paper 1", 2020, vec![1, 2], vec![]),
        publication("p2", "Paper 2", 2021, vec![1], vec![]),
    ];
    let coverage = calculate_entity_coverage(&items, &[1, 2, 3]);
    assert_eq!(coverage.len(), 3);

    // Species 1 has 2 pubs, Species 2 has 1 pub, Species 3 has 0 pubs.
    // Threshold = 1: species with 0 or 1 publication are understudied.
    let understudied = find_understudied_species(&coverage, 1);
    let names = understudied
        .iter()
        .map(|r| r.entity_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["2", "3"]);
}

#[test]
fn scenario_5_citation_export() {
    let mut item = publication("p_1", "Forest & Habitat in Borneo", 2020, vec![], vec![]);
    item.venue = Some(String::from("Journal of Asian Ecology"));
    item.doi = Some(String::from("10.1234/example"));
    let apa = export_citations(std::slice::from_ref(&item), CitationFormat::Apa);
    let bibtex = export_citations(std::slice::from_ref(&item), CitationFormat::Bibtex);

    assert!(apa.contains("Forest & Habitat in Borneo"));
    assert!(apa.contains("(2020)."));
    assert!(apa.contains("Journal of Asian Ecology."));
    assert!(apa.contains("https://doi.org/10.1234/example"));

    assert!(bibtex.contains("@article{"));
    assert!(bibtex.contains("Forest \\& Habitat in Borneo"));
    assert!(bibtex.contains("year = {2020}"));
    assert!(bibtex.contains("journal = {Journal of Asian Ecology}"));
    assert!(bibtex.contains("doi = {10.1234/example}"));
}

#[test]
fn scenario_6_knowledge_network_and_related_publications() {
    let p1 = publication(
        "p1",
        "Orangutan Diet",
        2020,
        vec![1],
        vec![ResearchTopic::Ecology],
    );
    let p2 = publication(
        "p2",
        "Orangutan Ranging",
        2022,
        vec![1],
        vec![ResearchTopic::Habitat],
    );
    let p3 = publication(
        "p3",
        "Rafflesia Pollination",
        2023,
        vec![5],
        vec![ResearchTopic::Ecology],
    );
    let items = vec![p1, p2, p3];

    let graph = build_knowledge_graph(&items);
    assert!(graph.nodes.iter().any(|node| node.id == "species:1"));
    assert!(graph.nodes.iter().any(|node| node.id == "topic:ecology"));

    // Related to p1 via species:1 is p2; via topic:ecology is p3
    let related_to_p1 = related_publications(&graph, "p1", &items);
    let related_ids = related_to_p1
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>();
    assert!(related_ids.contains(&"p2"));
    assert!(related_ids.contains(&"p3"));
}

#[test]
fn parses_fixture_publications() {
    let json_data = include_str!("../fixtures/publications.json");
    let parsed = parse_publications(json_data).expect("valid publications JSON");
    assert_eq!(parsed.len(), 34);
    assert_eq!(parsed[0].id, "pub-001");
    assert_eq!(parsed[1].id, "pub-002");
}

#[test]
fn filters_and_ranks_text_matches_deterministically() {
    let exact_title = publication("b", "Orangutan habitat study", 2021, vec![3], vec![]);
    let abstract_match = Publication {
        abstract_text: Some(String::from("Orangutan habitat observations")),
        ..publication("a", "Wildlife notes", 2023, vec![3], vec![])
    };
    let items = vec![exact_title, abstract_match];
    let query = PublicationQuery {
        text: Some(String::from("orangutan habitat")),
        ..PublicationQuery::default()
    };

    let recommended = recommend_citations(&items, &query, 1);
    assert_eq!(recommended.len(), 1);
    assert_eq!(recommended[0].id, "b");
}

#[test]
fn matches_locations_by_province_and_deduplicates_records() {
    let duplicate = publication(
        "other-id",
        "Forest ecology",
        2020,
        vec![1],
        vec![ResearchTopic::Ecology],
    );
    let items = vec![
        publication(
            "p1",
            "Forest ecology",
            2020,
            vec![1],
            vec![ResearchTopic::Ecology],
        ),
        duplicate,
    ];
    let query = KnowledgeQuery {
        location: Some(String::from("KALIMANTAN BARAT")),
        ..KnowledgeQuery::default()
    };

    let report = explore_knowledge(&query, &items).expect("valid exploration");
    assert_eq!(report.ranked_publications.len(), 1);
    assert_eq!(report.timeline.values().sum::<usize>(), 1);
}

#[test]
fn rejects_invalid_year_range_and_empty_dataset() {
    let invalid_range = KnowledgeQuery {
        year_from: Some(2024),
        year_to: Some(2020),
        ..KnowledgeQuery::default()
    };
    assert!(matches!(
        explore_knowledge(
            &invalid_range,
            &[publication("p1", "Title", 2021, vec![], vec![])]
        ),
        Err(ModuleError::Validation(_))
    ));
    assert!(matches!(
        explore_knowledge(&KnowledgeQuery::default(), &[]),
        Err(ModuleError::Empty(_))
    ));
}

#[test]
fn citation_exports_preserve_metadata_and_escape_bibtex() {
    let mut item = publication("p_1", "Forest & habitat", 2020, vec![], vec![]);
    item.doi = Some(String::from("10.1234/example"));
    let apa = export_citations(std::slice::from_ref(&item), CitationFormat::Apa);
    let bibtex = export_citations(std::slice::from_ref(&item), CitationFormat::Bibtex);
    assert!(apa.contains("Forest & habitat"));
    assert!(apa.contains("https://doi.org/10.1234/example"));
    assert!(bibtex.contains("Forest \\& habitat"));
    assert!(bibtex.contains("doi = {10.1234/example}"));
}

#[test]
fn explores_knowledge_from_input_struct() {
    let json_data = include_str!("../fixtures/publications.json");
    let input = KnowledgeInput {
        raw_publications: json_data.to_owned(),
        query: KnowledgeQuery {
            species_ids: vec![1],
            ..KnowledgeQuery::default()
        },
    };
    let report = explore_knowledge_from_input(&input).expect("valid pipeline execution");
    assert_eq!(report.ranked_publications.len(), 32);
}

#[tokio::test]
async fn fetch_publications_async_adapter_scenario() {
    async fn fetch_publications(source: &str) -> Result<Vec<Publication>, ModuleError> {
        if source.is_empty() {
            return Err(ModuleError::Validation(String::from(
                "source cannot be empty",
            )));
        }
        let data = include_str!("../fixtures/publications.json");
        parse_publications(data)
    }

    let pubs = fetch_publications("local://fixtures")
        .await
        .expect("async fetch succeeds");
    assert_eq!(pubs.len(), 34);
}

#[test]
fn publications_for_species_entity_matches_shared_species() {
    use kalimantanbio_shared::core::Taxonomy;

    let species = Species {
        id: 1,
        scientific_name: String::from("Pongo pygmaeus"),
        common_name: String::from("Bornean Orangutan"),
        description: String::new(),
        species_type: String::from("Endemic"),
        iucn: String::from("CR"),
        cites: String::from("Appendix I"),
        p106: String::from("Dilindungi"),
        is_verified: true,
        image_url: None,
        taxonomy: Taxonomy {
            kingdom: String::from("Animalia"),
            kingdom_id: 1,
            phylum_division: String::from("Chordata"),
            phylum_division_id: 2,
            class: String::from("Mammalia"),
            class_id: 3,
            order: String::from("Primates"),
            order_id: 4,
            family: String::from("Hominidae"),
            family_id: 5,
            genus: String::from("Pongo"),
            genus_id: 6,
        },
        habitats: std::collections::HashSet::new(),
        characteristics: std::collections::HashSet::new(),
        observation_count: 10,
        recorded_individuals_total: 20,
        latest_observation_year: Some(2024),
        created_at: String::new(),
        updated_at: String::new(),
    };

    let items = vec![
        publication("p1", "Orangutan ecology", 2021, vec![1], vec![]),
        publication("p2", "Clouded leopard", 2022, vec![4], vec![]),
    ];

    let matched = publications_for_species_entity(&items, &species);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].id, "p1");
}

#[test]
fn publication_score_falls_back_to_year_then_id() {
    let items = vec![
        publication("z", "Older title", 2020, vec![], vec![]),
        publication("b", "Beta title", 2022, vec![], vec![]),
        publication("a", "Alpha title", 2022, vec![], vec![]),
    ];
    let query = PublicationQuery::default();
    let recommended = recommend_citations(&items, &query, 3);
    assert_eq!(
        recommended
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b", "z"]
    );
}

fn catalog_species(id: u64, scientific_name: &str) -> Species {
    let fixture = include_str!("../../shared/fixtures/species.json");
    let species = serde_json::from_str::<Vec<Species>>(fixture)
        .expect("valid species fixture")
        .into_iter()
        .next()
        .expect("fixture has species");
    Species {
        id,
        scientific_name: scientific_name.to_owned(),
        ..species
    }
}

#[test]
fn catalog_scope_reports_species_without_publications_by_name() {
    let catalog = [
        catalog_species(70, "Pongo pygmaeus"),
        catalog_species(12, "Cocos nucifera L"),
    ];
    let items = [
        publication("p1", "Diet of Pongo pygmaeus", 2020, vec![70], vec![]),
        publication("p2", "Nests of Pongo pygmaeus", 2021, vec![70], vec![]),
    ];
    let query = KnowledgeQuery {
        text: Some(String::from("nests")),
        coverage_species_ids: vec![70, 12],
        ..KnowledgeQuery::default()
    };

    let report = label_report_species(
        explore_knowledge(&query, &items).expect("valid exploration"),
        &catalog,
    );

    assert_eq!(report.ranked_publications.len(), 1);
    assert_eq!(report.coverage_score, 0.5);
    assert_eq!(report.understudied.len(), 1);
    assert_eq!(report.understudied[0].entity_name, "Cocos nucifera L");
    assert_eq!(report.understudied[0].publication_count, 0);
    // Coverage counts the whole dataset even though the search matched one.
    assert!(report
        .coverage
        .iter()
        .any(|record| record.entity_name == "Pongo pygmaeus" && record.publication_count == 2));
    assert!(report
        .graph
        .nodes
        .iter()
        .any(|node| node.id == "species:70" && node.label == "Pongo pygmaeus"));
}

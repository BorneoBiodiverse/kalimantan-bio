//! Labelling reports with names from the shared species catalog.

use std::collections::HashMap;

use kalimantanbio_shared::core::Species;

use crate::types::{CoverageRecord, KnowledgeNodeKind, KnowledgeReport};

/// Replace species identifiers in a report with scientific names.
///
/// Coverage records, understudied records, and species nodes of the knowledge
/// network are labelled by identifier until a catalog is available.
/// Identifiers missing from `catalog` keep their current label.
///
/// # Arguments
///
/// * `report` - Report produced by [`crate::explore_knowledge`].
/// * `catalog` - Species known to the application.
///
/// # Returns
///
/// The same report with readable species labels.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::label_report_species;
/// use knowledge_citations::types::KnowledgeReport;
///
/// let report = label_report_species(KnowledgeReport::default(), &[]);
/// assert!(report.coverage.is_empty());
/// ```
pub fn label_report_species(report: KnowledgeReport, catalog: &[Species]) -> KnowledgeReport {
    let names = catalog
        .iter()
        .map(|species| (species.id.to_string(), species.scientific_name.as_str()))
        .collect::<HashMap<_, _>>();
    let label = |current: String| {
        names
            .get(&current)
            .map_or(current, |name| (*name).to_owned())
    };
    let label_records = |records: Vec<CoverageRecord>| {
        records
            .into_iter()
            .map(|record| CoverageRecord {
                entity_name: label(record.entity_name),
                ..record
            })
            .collect::<Vec<_>>()
    };
    let mut graph = report.graph;
    for node in &mut graph.nodes {
        if node.kind == KnowledgeNodeKind::Species {
            node.label = label(std::mem::take(&mut node.label));
        }
    }
    KnowledgeReport {
        coverage: label_records(report.coverage),
        understudied: label_records(report.understudied),
        graph,
        ..report
    }
}

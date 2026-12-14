//! Interaction edge assembly for one center species.
//!
//! Edges map one-to-one to active assertions, so every edge keeps the
//! `assertion_id` the revision flow needs. Multiple observations of the same
//! pair/type are ranked, not merged: merging would make retrieval ambiguous.

use std::cmp::Ordering;
use std::collections::HashSet;

use serde::Serialize;

use crate::error::ExplorerError;
use crate::types::{
    AssertionStatus, EvidenceBasis, InteractionAssertion, InteractionConfidence,
    InteractionSnapshot, InteractionType, NetworkNode, RelationshipEdge, RelationshipKind,
    SpeciesId,
};

/// Maximum number of interaction edges returned for one center.
pub(crate) const LIMIT_MAX: usize = 50;

/// Filters for one interaction graph request.
#[derive(Debug, Clone, PartialEq)]
pub struct InteractionQuery {
    /// Maximum number of edges (`1..=50`).
    pub limit: usize,
    /// Optional interaction-type code (`eats`, `mutualist`, ...).
    pub interaction_type: Option<String>,
    /// Optional exact confidence tier.
    pub confidence: Option<InteractionConfidence>,
    /// Include inferred edges/bases (v1 has none; default `false`).
    pub include_inferred: bool,
}

impl Default for InteractionQuery {
    fn default() -> Self {
        Self {
            limit: LIMIT_MAX,
            interaction_type: None,
            confidence: None,
            include_inferred: false,
        }
    }
}

/// Nodes and interaction edges centered on one species.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InteractionGraph {
    /// Center node first, then the counterparties that appear in `edges`.
    pub nodes: Vec<NetworkNode>,
    /// One edge per active assertion, ranked by confidence then strength.
    pub edges: Vec<RelationshipEdge>,
}

/// Build the interaction graph around `center_id`.
///
/// Retracted assertions are excluded; disputed assertions are included with
/// `status = disputed`. Directed assertions keep `source = subject` and
/// `target = object` even when the center is the object, so the arrow always
/// points the way the assertion was stated (never flipped).
///
/// Assertions whose interaction type or counterparty species is missing from
/// the snapshot are skipped rather than failing the whole graph; run
/// [`super::validate_snapshot`] on seeded data to catch that drift early.
///
/// # Arguments
///
/// * `snapshot` - Species, assertions, and interaction types in scope.
/// * `center_id` - Species to center the graph on.
/// * `query` - Limit, type/confidence filters, and inferred-edge policy.
///
/// # Returns
///
/// [`InteractionGraph`] with the center node first, or
/// [`ExplorerError::InvalidQuery`] / [`ExplorerError::SpeciesNotFound`].
///
/// # Example
///
/// ```rust,ignore
/// let graph = build_interaction_graph(&snapshot, 1, &InteractionQuery::default())?;
/// ```
pub fn build_interaction_graph(
    snapshot: &InteractionSnapshot,
    center_id: SpeciesId,
    query: &InteractionQuery,
) -> Result<InteractionGraph, ExplorerError> {
    if !(1..=LIMIT_MAX).contains(&query.limit) {
        return Err(ExplorerError::InvalidQuery(format!(
            "limit must be between 1 and {LIMIT_MAX}"
        )));
    }
    let center = snapshot
        .species
        .iter()
        .find(|species| species.id == center_id)
        .ok_or(ExplorerError::SpeciesNotFound(center_id))?;

    let mut matched: Vec<(&InteractionAssertion, &InteractionType)> = snapshot
        .assertions
        .iter()
        .filter(|assertion| assertion.status != AssertionStatus::Retracted)
        .filter(|assertion| assertion.subject_id == center_id || assertion.object_id == center_id)
        .filter(|assertion| query.include_inferred || !is_inferred(assertion))
        .filter(|assertion| {
            query
                .confidence
                .is_none_or(|confidence| assertion.confidence == confidence)
        })
        .filter_map(|assertion| {
            let interaction_type = snapshot
                .interaction_types
                .iter()
                .find(|interaction_type| interaction_type.id == assertion.interaction_type_id)?;
            if query
                .interaction_type
                .as_ref()
                .is_some_and(|code| code != &interaction_type.code)
            {
                return None;
            }
            Some((assertion, interaction_type))
        })
        .collect();

    matched.sort_by(|(left, _), (right, _)| compare_assertions(left, right));

    let mut nodes = vec![NetworkNode {
        id: center.id,
        label: center.scientific_name.clone(),
        is_center: true,
    }];
    let mut seen = HashSet::from([center.id]);
    let mut edges = Vec::new();

    for (assertion, interaction_type) in matched {
        if edges.len() >= query.limit {
            break;
        }
        let counterparty_id = if assertion.subject_id == center_id {
            assertion.object_id
        } else {
            assertion.subject_id
        };
        let Some(counterparty) = snapshot
            .species
            .iter()
            .find(|species| species.id == counterparty_id)
        else {
            continue;
        };

        if seen.insert(counterparty_id) {
            nodes.push(NetworkNode {
                id: counterparty.id,
                label: counterparty.scientific_name.clone(),
                is_center: false,
            });
        }

        edges.push(RelationshipEdge {
            kind: RelationshipKind::Interaction,
            source: assertion.subject_id,
            target: assertion.object_id,
            taxonomic_score: None,
            assertion_id: Some(assertion.id),
            interaction_type: Some(interaction_type.clone()),
            direction: Some(assertion.direction),
            confidence: Some(assertion.confidence),
            status: Some(assertion.status),
            evidence: vec![assertion.evidence.clone()],
        });
    }

    Ok(InteractionGraph { nodes, edges })
}

/// Rank assertions: confidence tier, then strength, then id.
fn compare_assertions(left: &InteractionAssertion, right: &InteractionAssertion) -> Ordering {
    confidence_rank(right.confidence)
        .cmp(&confidence_rank(left.confidence))
        .then_with(|| strength_key(right).total_cmp(&strength_key(left)))
        .then_with(|| left.id.cmp(&right.id))
}

fn is_inferred(assertion: &InteractionAssertion) -> bool {
    assertion.confidence == InteractionConfidence::Inferred
        || assertion.evidence.basis == EvidenceBasis::Inferred
}

fn confidence_rank(confidence: InteractionConfidence) -> u8 {
    match confidence {
        InteractionConfidence::High => 3,
        InteractionConfidence::Medium => 2,
        InteractionConfidence::Low => 1,
        InteractionConfidence::Inferred => 0,
    }
}

fn strength_key(assertion: &InteractionAssertion) -> f64 {
    assertion
        .evidence
        .strength
        .as_ref()
        .and_then(|strength| strength.value)
        .unwrap_or(f64::NEG_INFINITY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures;

    fn graph(center: SpeciesId, limit: usize) -> InteractionGraph {
        build_interaction_graph(
            &test_fixtures::interaction_scenario(),
            center,
            &InteractionQuery {
                limit,
                ..Default::default()
            },
        )
        .expect("valid center and limit")
    }

    #[test]
    fn sorts_by_confidence_then_strength_then_id() {
        let graph = graph(1, 50);
        let ids: Vec<u64> = graph
            .edges
            .iter()
            .filter_map(|edge| edge.assertion_id)
            .collect();

        // 10 (high) → 14 (medium, strength 2.0) → 11 (medium, no strength) → 12 (low)
        assert_eq!(ids, vec![10, 14, 11, 12]);
    }

    #[test]
    fn keeps_subject_to_object_direction_when_center_is_object() {
        let graph = graph(1, 50);
        let edge = graph
            .edges
            .iter()
            .find(|edge| edge.assertion_id == Some(11))
            .expect("assertion 11 is visible");

        assert_eq!(edge.source, 3);
        assert_eq!(edge.target, 1);
    }

    #[test]
    fn excludes_retracted_and_includes_disputed() {
        let graph = graph(1, 50);
        let ids: Vec<u64> = graph
            .edges
            .iter()
            .filter_map(|edge| edge.assertion_id)
            .collect();

        assert!(!ids.contains(&13));
        assert!(ids.contains(&14));
        let disputed = graph
            .edges
            .iter()
            .find(|edge| edge.assertion_id == Some(14))
            .expect("disputed edge");
        assert_eq!(disputed.status, Some(AssertionStatus::Disputed));
    }

    #[test]
    fn emits_center_node_and_dedupes_counterparties() {
        let graph = graph(1, 50);
        let ids: Vec<SpeciesId> = graph.nodes.iter().map(|node| node.id).collect();

        assert_eq!(ids, vec![1, 2, 3]);
        assert!(graph.nodes[0].is_center);
        assert!(graph.nodes[1..].iter().all(|node| !node.is_center));
    }

    #[test]
    fn limit_truncates_edges_and_hides_unreachable_nodes() {
        let graph = graph(1, 2);

        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.nodes[0].id, 1);
        assert_eq!(graph.nodes[1].id, 2);
    }

    #[test]
    fn rejects_invalid_limit_and_unknown_center() {
        let snapshot = test_fixtures::interaction_scenario();

        assert!(matches!(
            build_interaction_graph(
                &snapshot,
                1,
                &InteractionQuery {
                    limit: 0,
                    ..Default::default()
                }
            ),
            Err(ExplorerError::InvalidQuery(_))
        ));
        assert!(matches!(
            build_interaction_graph(
                &snapshot,
                1,
                &InteractionQuery {
                    limit: LIMIT_MAX + 1,
                    ..Default::default()
                }
            ),
            Err(ExplorerError::InvalidQuery(_))
        ));
        assert_eq!(
            build_interaction_graph(
                &snapshot,
                99,
                &InteractionQuery {
                    limit: 10,
                    ..Default::default()
                }
            ),
            Err(ExplorerError::SpeciesNotFound(99))
        );
    }

    #[test]
    fn skips_assertions_with_missing_counterparty() {
        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot.species.retain(|species| species.id != 3);

        let graph = build_interaction_graph(&snapshot, 1, &InteractionQuery::default())
            .expect("valid center");
        let ids: Vec<u64> = graph
            .edges
            .iter()
            .filter_map(|edge| edge.assertion_id)
            .collect();

        assert_eq!(ids, vec![10, 14]);
        assert_eq!(graph.nodes.len(), 2);
    }

    #[test]
    fn skips_assertions_with_unknown_type() {
        let mut snapshot = test_fixtures::interaction_scenario();
        snapshot
            .interaction_types
            .retain(|interaction_type| interaction_type.code != "mutualist");

        let graph = build_interaction_graph(&snapshot, 1, &InteractionQuery::default())
            .expect("valid center");
        let ids: Vec<u64> = graph
            .edges
            .iter()
            .filter_map(|edge| edge.assertion_id)
            .collect();

        assert!(!ids.contains(&12));
    }

    #[test]
    fn center_can_appear_as_subject_and_object() {
        let graph = graph(2, 50);

        // 10 (1→2, active) and 14 (1→2, active); 13 (2→1) is retracted.
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.nodes[0].id, 2);
        assert_eq!(graph.nodes[1].id, 1);
    }

    #[test]
    fn filters_by_interaction_type_code() {
        let snapshot = test_fixtures::interaction_scenario();
        let graph = build_interaction_graph(
            &snapshot,
            1,
            &InteractionQuery {
                interaction_type: Some("eats".to_string()),
                ..Default::default()
            },
        )
        .expect("valid query");
        let ids: Vec<u64> = graph
            .edges
            .iter()
            .filter_map(|edge| edge.assertion_id)
            .collect();

        assert_eq!(ids, vec![10, 11]);
    }

    #[test]
    fn filters_by_confidence() {
        let snapshot = test_fixtures::interaction_scenario();
        let graph = build_interaction_graph(
            &snapshot,
            1,
            &InteractionQuery {
                confidence: Some(InteractionConfidence::Low),
                ..Default::default()
            },
        )
        .expect("valid query");

        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].assertion_id, Some(12));
    }

    #[test]
    fn inferred_edges_are_hidden_unless_requested() {
        let mut snapshot = test_fixtures::interaction_scenario();
        let mut inferred = snapshot.assertions[0].clone();
        inferred.id = 15;
        inferred.confidence = InteractionConfidence::Inferred;
        inferred.evidence.basis = EvidenceBasis::Inferred;
        inferred.evidence.locality = Some("Inferred site".to_string());
        snapshot.assertions.push(inferred);

        let hidden = build_interaction_graph(&snapshot, 1, &InteractionQuery::default())
            .expect("valid query");
        assert!(!hidden
            .edges
            .iter()
            .any(|edge| edge.assertion_id == Some(15)));

        let shown = build_interaction_graph(
            &snapshot,
            1,
            &InteractionQuery {
                include_inferred: true,
                ..Default::default()
            },
        )
        .expect("valid query");
        assert!(shown.edges.iter().any(|edge| edge.assertion_id == Some(15)));
    }
}

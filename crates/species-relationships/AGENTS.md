# AGENTS.md — species-relationships (Module 2: Species Relationship Explorer)

## Module Overview

**Crate:** `species-relationships`  
**Package:** `species-relationships`  
**Module:** 2 — Species Relationship Explorer  
**Location:** `crates/species-relationships/`  
**Planning Source:** `planning/planning-modul-2-species-relationship-explorer.md` §17

---

## File and Module Structure

Complies with the domain/feature-oriented convention established in root `AGENTS.md`:

```text
crates/species-relationships/
├── Cargo.toml
├── README.md
├── AGENTS.md
├── src/
│   ├── lib.rs              # Crate root, pipeline composition, re-exports
│   ├── types.rs            # Public domain types
│   ├── error.rs            # Public error types (thiserror)
│   ├── validation.rs       # Data sanitization, preparation, and validation
│   ├── evidence.rs         # Multi-attribute similarity evidence extraction
│   ├── scoring.rs          # Weighted evidence scoring and pair calculation
│   ├── discovery.rs        # Candidate filtering, explanations, and ranking
│   ├── network.rs          # Domain species network data structures
│   ├── interaction/
│   │   ├── mod.rs          # Interaction module re-exports
│   │   ├── edges.rs        # Interaction graph assembly and ranking
│   │   ├── revision.rs     # Interaction revision engine (add/update/retract)
│   │   └── validate.rs     # Assertion-graph validation
│   └── revision.rs         # Legacy species-attribute revisions (removed in Phase 6)
└── tests/
    ├── common/             # Integration test fixtures and helpers
    └── pipeline_integration.rs # End-to-end integration test suite
```

---

## Public API (§17.2)

| `pub fn` | Signature | Purpose |
|----------|-----------|---------|
| `explore_relationships` | `fn explore_relationships(input: &[Species], query: &RelationshipQuery, weights: &ScoreWeights) -> Result<ExplorerResult, ExplorerError>` | Main pipeline: validate → evidence → score → rank → network |
| `calculate_similarity` | `fn calculate_similarity(a: &Species, b: &Species, habitats_a: &HashSet<String>, habitats_b: &HashSet<String>, weights: &ScoreWeights) -> Result<TaxonomicScore, ValidationError>` | Pair-wise taxonomic similarity across taxonomy, habitat, characteristics (`calculate_relationship` is a deprecated alias) |
| `build_interaction_graph` | `fn build_interaction_graph(snapshot: &InteractionSnapshot, center_id: SpeciesId, query: &InteractionQuery) -> Result<InteractionGraph, ExplorerError>` | Interaction nodes and one edge per non-retracted assertion, ranked by confidence then id |
| `validate_snapshot` | `fn validate_snapshot(snapshot: &InteractionSnapshot) -> Result<(), ExplorerError>` | Assertion-graph checks: self-loops, unknown refs, direction mismatch, duplicates |
| `interaction::validate_revision` | `fn validate_revision(snapshot: &InteractionSnapshot, proposal: &RevisionProposal) -> Result<RevisionTarget, ExplorerError>` | Validate and resolve an interaction revision |
| `interaction::apply_revision` | `fn apply_revision(snapshot: &InteractionSnapshot, target: &RevisionTarget) -> InteractionSnapshot` | Pure, idempotent add/update/retract application |
| `interaction::apply_approved_revisions` | `fn apply_approved_revisions(snapshot: &InteractionSnapshot, revisions: &[InteractionRevision]) -> InteractionSnapshot` | Deterministic fold of approved interaction revisions |
| `validate_revision` (legacy) | `fn validate_revision(revision: &RelationshipRevision, species: &[Species]) -> Result<(), ExplorerError>` | Legacy species-attribute revision; removed in Phase 6 |
| `apply_revision` (legacy) | `fn apply_revision(input: &[Species], revision: &RelationshipRevision) -> Result<Vec<Species>, ExplorerError>` | Legacy species-attribute application; removed in Phase 6 |
| `apply_approved_revisions` (legacy) | `fn apply_approved_revisions(input: &[Species], revisions: &[RelationshipRevision]) -> Vec<Species>` | Legacy fold; removed in Phase 6 |

---

## Public Types in Signatures (§2.3, §3.2)

| Type | Kind | Location | Description |
|------|------|----------|-------------|
| `AttributeKind` | `enum` | `types.rs` | `Taxonomy`, `Habitat`, `Characteristic` |
| `ScoreWeights` | `struct` | `types.rs` | `taxonomy: f64`, `habitat: f64`, `characteristic: f64` |
| `RelationshipQuery` | `struct` | `types.rs` | `species_id: u64`, `min_score: f64`, `limit: usize`, `required_basis: Option<AttributeKind>` |
| `AttributeEvidence` | `struct` | `types.rs` | `attribute: AttributeKind`, `similarity: Option<f64>`, `shared_values: Vec<String>` |
| `RelationshipScore` | `struct` | `types.rs` | `total: f64`, `coverage: f64`, `evidence: Vec<AttributeEvidence>` |
| `RelatedSpecies` | `struct` | `types.rs` | `species: Species`, `score: RelationshipScore`, `explanations: Vec<String>`, `taxonomic_affinity: Option<String>` |
| `NetworkNode` | `struct` | `types.rs` | `id: u64`, `label: String`, `is_center: bool` |
| `NetworkEdge` | `struct` | `types.rs` | `source: u64`, `target: u64`, `score: RelationshipScore`, `explanations: Vec<String>`, `taxonomic_affinity: Option<String>` |
| `SpeciesNetwork` | `struct` | `types.rs` | `nodes: Vec<NetworkNode>`, `edges: Vec<NetworkEdge>` |
| `ExplorerResult` | `struct` | `types.rs` | `center_id: u64`, `related: Vec<RelatedSpecies>`, `network: SpeciesNetwork`, `weights: ScoreWeights`, `scoring_version: String` |
| `ExplorerError` | `enum` | `error.rs` | `InvalidQuery`, `InvalidWeights`, `InvalidDataset`, `SpeciesNotFound`, `InvalidRevision`, `RevisionNotFound` |
| `RevisionField` | `enum` | `types.rs` | `Habitat`, `Characteristic` |
| `RevisionAction` | `enum` | `types.rs` | `Add`, `Remove` |
| `RevisionStatus` | `enum` | `types.rs` | `Pending`, `Approved`, `Rejected` |
| `RelationshipRevision` | `struct` | `types.rs` | Revision id, species id, field, action, value, reason, citation, status, timestamps, review note |

All public types and fields **must have rustdoc comments**.

---

## Shared Library Dependencies

```rust
use kalimantanbio_shared::{
    core::{Species, Taxonomy},
    text::normalize_text,
    taxonomy::calculate_taxonomy_similarity,
    collections::{jaccard_similarity, set_intersection},
    scoring::combine_weighted_scores,
    validation::validate_weights_sum_to_one,
};
```

---

## Feature Modules & Internal Functions (§17.3)

- **`validation`**: `normalize_species`, `prepare_species`, `validate_query`, `validate_weights`, `find_species`
- **`evidence`**: `taxonomy_evidence`, `set_evidence`, `collect_evidence`
- **`scoring`**: `score_evidence`, `calculate_similarity`
- **`discovery`**: `candidate_species`, `explain_similarity`, `score_candidates`, `rank_related`
- **`network`**: `make_node`, `make_edge`, `build_network`, `assemble_result`
- **`interaction`**: `build_interaction_graph`, `validate_snapshot`, `validate_revision`, `apply_revision`, `apply_approved_revisions`, `default_confidence`
- **`revision`** (legacy, Phase 6 removal): `validate_revision`, `apply_revision`, `apply_approved_revisions`

---

## Inter-Module Communication (§17.4)

### Provider (this module exposes):

| `pub fn` | Consumer | Purpose | Data Sent | Priority |
|----------|----------|---------|-----------|----------|
| `explore_relationships` | Axum handler `/api/v1/species/:id/relationships` | Primary taxonomic similarity API | `ExplorerResult` | **Required** |
| `build_interaction_graph` | Axum handler `?mode=interaction` (Phase 6) | Interaction graph for one center | `InteractionGraph` | **Required** (interaction mode) |
| `interaction::validate_revision` | Axum revision handler `POST /api/v1/species/:id/relationships/revisions` (Phase 6) | Validate and resolve an interaction revision | `RevisionTarget` | **Required** (revision API) |
| `interaction::apply_revision` | Axum approval flow / tests | Apply an approved interaction revision | `InteractionSnapshot` | **Required** (revision API) |
| `interaction::apply_approved_revisions` | Tests and replay verification | Fold approved interaction revisions | `InteractionSnapshot` | Optional |
| `validate_revision` (legacy) | Axum revision handler (until Phase 6) | Legacy species-attribute validation | `Result<(), ExplorerError>` | Deprecated |
| `explore_relationships` | Module 4 | Species IDs for comparison | `species_ids` | Optional |
| `explore_relationships` | Module 5 | Species IDs for publication lookup | `species_ids` | Optional |

### Receiver (this module consumes):

| Provider | `pub fn` | Purpose | Data Received | Priority |
|----------|----------|---------|---------------|----------|
| Module 1 | `search` | Center species from search results | `Species` (one) | Optional |
| Module 3 | Taxonomy interface | Taxonomic info for relationships | `Taxonomy` info | Optional |

---

## Pipeline Composition (§9)

```rust
pub fn explore_relationships(
    input: &[Species],
    query: &RelationshipQuery,
    weights: &ScoreWeights,
) -> Result<ExplorerResult, ExplorerError> {
    validation::validate_query(query)?;
    validation::validate_weights(weights)?;

    let species = validation::prepare_species(input)?;
    let center = validation::find_species(&species, query.species_id)?;
    let candidates = discovery::candidate_species(&species, center.id);
    let scored = discovery::score_candidates(center, &candidates, weights);
    let related = discovery::rank_related(scored, query);

    Ok(network::assemble_result(center, related, weights))
}
```

---

## Verification

```bash
cargo check -p species-relationships
cargo doc -p species-relationships --no-deps
cargo test -p species-relationships
cargo clippy -p species-relationships --no-deps -- -D warnings
```

# species-relationships

Module 2 — Species Relationship Explorer. Discovers and explains taxonomic similarity between species, and models observed species-to-species interactions as a separate edge layer.

> **Status: Implemented (Stages 1–5 complete, Axum API integrated). Interaction edge model in progress (plan Phases 1–2 landed).**

## Features

- **Validation & Normalization** (`validation`): sanitizes species attributes, validates dataset snapshots, query parameters, and scoring weights.
- **Evidence Extraction** (`evidence`): extracts multi-attribute similarity evidence for taxonomy, habitat, and characteristics.
- **Taxonomic Similarity** (`scoring`): computes weighted similarity scores and coverage across attributes (`calculate_similarity`; `calculate_relationship` is a deprecated alias). Weights are a similarity heuristic, not an interaction probability.
- **Discovery & Ranking** (`discovery`): filters peer candidates, generates deterministic explanations, and ranks related species.
- **Species Network** (`network`): builds domain network models (`SpeciesNetwork`) connecting the center species to related neighbors.
- **Interaction Edges** (`interaction`): validates species-to-species assertions, builds one-edge-per-assertion interaction graphs, and runs the interaction revision engine (add/update/retract).
- **Legacy Revisions** (`revision`): species-attribute revision functions, retained only until the API adapter flips to the interaction model (Phase 6).

Public API: `explore_relationships`, `calculate_similarity`, and `interaction::{build_interaction_graph, validate_snapshot, validate_revision, apply_revision, apply_approved_revisions}`. See the generated rustdoc (`cargo doc -p species-relationships`) for full signature details and examples.

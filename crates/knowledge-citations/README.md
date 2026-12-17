# knowledge-citations

Module 5 — Biodiversity Knowledge & Citation Explorer. Connects biodiversity
knowledge with scientific publications, research topics, locations, and
citations.

The crate takes publication records as explicit input, so its analysis and
citation formatting do not make database or network requests.

## Source layout

- `src/ingestion.rs` parses JSON publication records, validates them,
  normalizes metadata, and removes duplicates.
- `src/explorer.rs` implements filtering, relevance ranking, species matching,
  report composition, and knowledge-network queries.
- `src/species.rs` labels report entries with species names.
- `src/timeline.rs` calculates research timelines, topic/location distributions,
  species coverage, and understudied-species results.
- `src/citation.rs` recommends publications and formats APA/BibTeX citations.
- `src/types.rs` defines the public domain types and errors.
- `src/lib.rs` keeps the crate root API stable by re-exporting the public
  functions from their feature modules.
- `src/tests.rs` contains unit tests; `tests/` contains integration tests.

## Publication data

Publications live in PostgreSQL tables owned by the Django `knowledge` app
(`publications`, `researchers`, `publication_authors`, `research_locations`,
`publication_species`, `publication_locations`). The API server reads them on
every request (`crates/api-server/src/publications.rs`), so edits in the Django
admin are visible at once. Load them with `manage.py seed_publications`.
`fixtures/publications.json` is synthetic and used by tests only.

## Public API

- `explore_knowledge(&KnowledgeQuery, &[Publication])` validates and
  normalizes the records, removes duplicates, applies all query filters, then
  returns ranked publications, timeline, topic/location distributions,
  species coverage, understudied species, and a knowledge network.
- `recommend_citations(&[Publication], &PublicationQuery, limit)` returns
  matching publication references in deterministic relevance order.
- `export_citations(&[Publication], CitationFormat)` exports APA or BibTeX.
- `parse_publications(&str)` deserializes publication datasets in JSON format.
- `publications_for_species_entity(&[Publication], &Species)` connects shared species to scientific publications.
- `label_report_species(KnowledgeReport, &[Species])` replaces species IDs in a report with scientific names.
- `related_publications(&KnowledgeGraph, &str, &[Publication])` finds related publications in the knowledge graph.

Relevance uses a normalized weighted mean: free-text match (weight 5), species
match (4), taxon/topic/location (3 each), and year/source type (1 each).
Ties are broken by newest year, highest citation count, then ascending
publication ID.

An empty dataset is an error for `explore_knowledge`; a query with no matching
records returns a report with an empty ranked list. Timeline, distributions and
network describe the matching publications; coverage and understudied species
always use the complete dataset. Set `coverage_species_ids` to the whole catalog
to include species without any publication. Species with publication
counts less than or equal to the supplied `understudied_threshold` are
understudied; the default threshold is `1`. Topic and location distributions
use normalized, case-insensitive keys and deterministic map ordering.

Run focused checks from the workspace root:

```text
cargo test -p knowledge-citations
cargo clippy -p knowledge-citations
cargo doc -p knowledge-citations --no-deps
```

## Rubric evidence (Progress 1)

| Criterion | Module 5 evidence | Scope note |
| --- | --- | --- |
| GitHub repository (15%) | This crate is part of the `BorneoBiodiverse/kalimantan-bio` repository. | Repository access for the evaluator depends on GitHub permissions and must be confirmed separately. |
| Module priority (25%) | The plan stages species-to-publication exploration before topic/location analysis, coverage, citation ranking, and graph integration; the crate tests cover the pipeline scenarios. | Prioritization across the full project is a project-level decision, not something this crate can certify alone. |
| Rustdoc (20%) | Public interfaces and public types have rustdoc; generate with `cargo doc -p knowledge-citations --no-deps`. | Generated documentation must be published or otherwise made accessible to the evaluator. |
| Inter-module communication (40%) | The API server composes `explore_knowledge`, `recommend_citations`, and `export_citations`; the crate also uses shared text, scoring, and statistics utilities. | Cross-module crate dependencies are intentionally prohibited; API composition belongs in `api-server`. |
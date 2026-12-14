# AGENTS.md — species-search (Module 1: Intelligent Species Search)

## Module Overview

**Crate:** `species-search`  
**Package:** `species-search`  
**Module:** 1 — Intelligent Species Search  
**Location:** `crates/species-search/`  
**Planning Source:** `planning/planning-modul1-intelligent-species-search.md` §17

---

## Public API (§17.2)

| `pub fn` | Signature | Purpose |
|----------|-----------|---------|
| `search` | `fn search(raw_query: &str, all_species: &[Species]) -> Vec<(&Species, f64)>` | Main entry point: parse → filter → score → rank |
| `recommend_related_queries` | `fn recommend_related_queries(raw_query: &str, all_species: &[Species]) -> Vec<(String, f64)>` | Optional: recommend follow-up queries |

---

## Public Types in Signatures

- `Species` — from `kalimantanbio_shared::core` (re-exported or used directly)

---

## Shared Library Dependencies

```rust
use kalimantanbio_shared::{
    core::{Species, Taxonomy},
    text::{normalize_text, tokenize},
    taxonomy::calculate_taxonomy_similarity,
    scoring::{combine_weighted_scores, rank_by_score},
    db::{create_pool, fetch_all_species},
};
```

---

## Internal (Private) Functions — Not Exported

Per §17.3, these remain `private` (module-internal helpers):

- `extract_filters`
- `matches_free_text`, `matches_taxonomy`, `matches_conservation`, `matches_species_type`, `filter_species`
- `score_text_match`, `score_taxonomy_match`, `score_conservation_match`, `score_species`
- `extract_common_attributes`, `generate_candidate_queries`, `score_query_candidate`, `rank_related_queries`

---

## Inter-Module Communication (§17.4)

### Provider (this module exposes):

| `pub fn` | Consumer | Purpose | Data Sent | Priority |
|----------|----------|---------|-----------|----------|
| `search` | Axum handler `/api/v1/search` | Primary search API | `Vec<(&Species, f64)>` | **Required** |
| `search` | Module 4 | Candidate species_ids for comparison | `species_ids` | Optional |
| `search` | Module 2 | Center species for relationship exploration | `Species` (one) | Optional |
| `search` | Module 5 | Species scope for publication search | `species_ids` | Optional |

### Receiver (this module consumes):

- **None** — Module 1 does not depend on other module crates

---

## Rustdoc Requirements (§17.6)

- `search` — complete with `# Arguments`, `# Returns`, `# Example`
- `recommend_related_queries` — if exposed, same doc requirements
- Any public type appearing in signatures

```bash
cargo doc -p species-search --no-deps --open
cargo check -p species-search
cargo test -p species-search
```

---

## Module-Specific Types (`src/types.rs`)

```rust
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryFilters {
    pub free_text: Vec<String>,
    pub kingdom_id: Option<u64>,
    pub class_id: Option<u64>,
    pub kingdom: Option<Kingdom>,
    pub class: Option<String>,
    pub order: Option<String>,
    pub family: Option<String>,
    pub genus: Option<String>,
    pub iucn: Option<IucnStatus>,
    pub cites: Option<CitesAppendix>,
    pub p106: Option<ProtectionStatus>,
    pub species_type: Option<SpeciesOrigin>,
    pub is_verified: Option<bool>,
}
```

Closed vocabularies (`IucnStatus`, `CitesAppendix`, `ProtectionStatus`, `SpeciesOrigin`, `Kingdom`) are typed enums; open taxonomic ranks (`class`, `order`, `family`, `genus`) remain `String` because they come from PostgreSQL. Query aliases and phrases live in the external text file `config/vocabulary.txt`, loaded once and cached with `OnceLock`. The file is read at application initialization; changes require an application restart.

---

## Pipeline Composition (§9)

```rust
pub fn search(raw_query: &str, all_species: &[Species]) -> Vec<(&Species, f64)> {
    let normalized = normalize_text(raw_query);
    let tokens = tokenize(&normalized);
    let filters = extract_filters(&tokens);
    let filtered = filter_species(all_species, &filters);
    let scored: Vec<(&Species, f64)> = filtered.into_iter()
        .map(|s| (s, score_species(s, &filters)))
        .collect();
    rank_by_score(scored)
}
```

---

## Verification

```bash
cargo check -p species-search
cargo doc -p species-search --no-deps
cargo test -p species-search
cargo clippy -p species-search
```

---

## Implementation Notes

- Pure functional core: no `mut`, `while`, or imperative `for ... in` loops in `src/`.
- Tests use the in-memory `SpeciesBuilder` in `tests/common/mod.rs` (never JSON species fixtures).
- Live `api-server` loads species from PostgreSQL via `kalimantanbio_shared::db::fetch_all_species`.
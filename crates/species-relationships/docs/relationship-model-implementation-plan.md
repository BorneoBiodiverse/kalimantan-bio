# Relationship Model Redesign — Implementation Plan

**Module:** 2 — Species Relationship Explorer (`crates/species-relationships`)
**Repositories:** `kalimantan-bio` (Rust + Axum) and `biodiversitas_borneo_production` (Django portal)
**Issues:** [#66](https://github.com/BorneoBiodiverse/kalimantan-bio/issues/66), [#67](https://github.com/BorneoBiodiverse/kalimantan-bio/issues/67)
**Status:** draft, revised before implementation (plan review round 2)
**Scope:** replace the node-centric "relationship" model with two separate edge models: **taxonomic relation** and **interaction relation**.

> Local working document. No git operations are performed by this plan.
> The public planning contract remains
> `planning/planning-modul-2-species-relationship-explorer.md`.

**Reviewed against:**

| Repo | Branch | Commit | Working tree |
|---|---|---|---|
| `kalimantan-bio` | `module2/feat/relationship-revision-and-persistence` | `0054e5c` (= `origin/main`) | uncommitted: `dotenvy` dependency, `dotenv()` call, `portal_species.json` growth, untracked `.env.example` and `crates/species-relationships/docs/` |
| `biodiversitas_borneo_production` | `production` | `2737334` | uncommitted: `Species` choice additions (`NE`, `Introduced`), PostGIS base image |

Main moved after the first draft (#72, #73, #75). Those refactors added
`taxonomic_affinity` (genus/family/order) to related species and edges, kept
the kingdom gate inside `discovery::score_candidates`, and made the
scoring/validation helpers pure. This plan keeps those changes: they are
taxonomic-mode behavior and must survive the mode split. The latest Django
migration is `0023_species_introduced_and_ne.py`, so the new migration is
`0024_*`.

**Review corrections applied:** the assertion-id contract, the
species-loading strategy, the response envelope, the removed
kingdom-plausibility gate, the deletion of the orphaned `state.rs`, and the
resolution of every former open decision (§11).

---

## Repository scope

This plan spans two sibling repositories. The Axum JSON API is the only
cross-repo contract; Django never reimplements scoring or revision rules.

| Repository | Path | Owns |
|---|---|---|
| Rust workspace | `kalimantan-bio/` | Domain types, pure taxonomic/interaction scoring, revision validation/application, Axum API, PostgreSQL tables |
| Django portal | `biodiversitas_borneo_production/` | Mode toggle, graph rendering, interaction/revision forms, owner queue, HTTP clients, HTMX partials |

Work is only complete when both sides of the contract are updated and tested.
The Rust side must not assume Django internals; Django must not infer or
recompute scores locally.

---

## 1. Confirmed decisions

| # | Decision |
|---|---|
| D1 | Exactly two modes: `Taxonomic` and `Interaction`. There is **no `Both` mode**. |
| D2 | Taxonomic edges are derived from `Species.taxonomy`; they are undirected, untyped, and not revisionable. |
| D3 | Interaction edges are explicit assertions between two species; they are typed, directed or explicitly undirected, and carry evidence/provenance. |
| D4 | A two-way interaction is represented by separate directed assertions (A→B and B→A) or by an assertion whose type/direction is explicitly undirected. It is never merged with taxonomic edges. |
| D5 | Revision targets interaction assertions only. Habitat/characteristic revisions are rejected or routed to the species-catalogue owner. |
| D6 | Taxonomic score and interaction confidence are separate quantities. They are never summed, compared, or ranked together. |
| D7 | The UI toggle swaps the entire graph layer, ranking, legend, and edge styling. It never overlays both layers. |
| D8 | Taxonomy correction remains in the taxonomy/catalogue module; Module 2 only reads taxonomy. |
| D9 | Django consumes both modes through the Axum API; it does not duplicate scoring, inference, or revision validation. |
| D10 | Django renders exactly one graph layer at a time. Taxonomic edges are undirected; interaction edges are directed (or explicitly undirected by type). |
| D11 | The Django relationship revision form is interaction-only. Habitat/characteristic edits are removed from this flow. |
| D12 | Existing owner review permissions and `x-owner-key` handling stay unchanged; only the reviewed payload changes. |
| D13 | #66 is resolved by intent (species-to-species revisions), not by the issue's simplified undirected `target_species_id` + add/remove design. The richer typed interaction model stays. |
| D14 | PostgreSQL is canonical. Django owns `interaction_types`; Rust `api-server` owns `interaction_assertions` and `relationship_revisions`. |
| D15 | JSON is only a test/seed fixture. There is **no runtime offline fallback**. |
| D16 | Local development uses the **existing Django PostgreSQL database/container**; do not provision a separate Rust database or a second PostgreSQL instance. |
| D17 | `api-server` requires PostgreSQL. Missing or unreachable `DATABASE_URL` aborts startup; mid-request DB failure returns `503`, never stale/empty data. |
| D18 | Interaction types are read from PostgreSQL on each validation/request. No interaction-type cache; admin edits take effect immediately. |
| D19 | Interaction edges expose `assertion_id`. `update`/`retract` revisions target that id; `add` must not carry one. |
| D20 | `mode` defaults to `taxonomic` when omitted. Django always sends it. No `both` value; any other value returns `400 invalid_mode`. |
| D21 | Species are loaded once at startup and are immutable for the process (all modules share that snapshot). Interaction mode resolves only the center plus the counterparties found in its assertions; it never rescans the species table per request. |
| D22 | No kingdom-plausibility gate for interaction types in v1. The curated `interaction_types` vocabulary is the only gate, so cross-kingdom assertions are not blocked. |
| D23 | `crates/api-server/src/state.rs` is orphaned (not declared as a module and references a helper that no longer exists). Delete it; `main.rs` owns `AppState`. |
| D24 | `InteractionType` seed rows are created by a Django data migration (`0024_*`). Fixtures are for tests only. |
| D25 | Legacy habitat/characteristic revisions are archived, not migrated. No `SpeciesProfileRevision` in this plan. |
| D26 | No runtime JSON anywhere: `SPECIES_FIXTURE` and `REVISIONS_LOG` stop being read, and both env vars are removed from `.env.example`. `DATABASE_URL` is mandatory for `api-server`. |
| D27 | The response envelope stays `{"status":"success","data":…}` and keeps the existing `related`/`network`/`weights`/`scoring_version` keys. New keys are additive: `mode`, edge `kind`, edge `assertion_id`, `model`. |
| D28 | Default interaction vocabulary (7 types): `eats` (directed), `pollinates` (directed), `disperses_seed` (directed), `parasitizes` (directed), `hosts` (directed), `mutualist` (undirected), `competes_with` (undirected). |
| D29 | `AppState` holds `Arc<Store>` (enum: `Postgres` / `Memory`), not a bare `PgPool`. Only `main()` can build `Postgres`; route unit tests use `Memory`. |
| D30 | Startup verifies `interaction_types` **before** creating the two Rust-owned tables, because both have FKs to it. |

---

## Issue traceability

### #66 — species-to-species graph relationship revisions

**Issue intent to satisfy:** attribute revisions (`habitats`/`characteristics`) must
be replaced by revisions that connect or disconnect two species on the graph.

**What this plan does instead of the issue's proposed design:**

- The revision target becomes a pair of species, not a `RevisionField`/`value`.
- The richer plan model is kept: typed, directed/undirected interaction
  assertions with evidence and provenance.
- The issue's `target_species_id` + `add/remove` + forced undirected/symmetric
  edge design is **not** adopted. `subject_id`/`object_id`, interaction type,
  direction, evidence, and status are kept.
- Both species still see a revision: queries match assertions where the species
  is subject **or** object. Directed interactions show the inverse role on the
  other species' page; explicitly undirected types show the same edge on both.

**Acceptance mapping:**

| #66 criterion | Plan response |
|---|---|
| No habitat/characteristic revision | `RevisionField`/`value` removed; interaction revision only |
| Self-loop rejected | Validation rejects `subject_species_id == object_species_id` |
| Revision changes the graph | Approved revision adds/updates/retracts an `InteractionAssertion` |
| Both species reflect the change | Subject/object query lookup; inverse role for directed edges |
| Documentation/tests updated | W4, W7, W6.8, file list, verification |

### #67 — PostgreSQL revision persistence

**Issue intent to satisfy:** move revision persistence from
`relationship_revisions.json` to PostgreSQL in the Rust `api-server`, using the
same database as Django.

**Plan changes:**

- `AppState` holds a required `sqlx::PgPool` in production.
- Startup creates the pool once, ensures the Rust-owned tables idempotently,
  verifies that Django's `interaction_types` table exists, and aborts with a
  clear error if the database is missing or unreachable.
- `submit`, `list`, `approve`, and `reject` always use SQLx. There is no
  runtime JSON path.
- Unit tests use an explicit test store/double; integration tests use a test
  PostgreSQL database. JSON fixtures are test/seed input only.
- Local development reuses the existing Django PostgreSQL container/database
  (`DATABASE_URL` from `biodiversitas_borneo_production/.envs/.local/.postgres`),
  not a separate Rust database (D16).
- Stage A is included: remove the stale `todo!()` comment in
  `crates/api-server/src/main.rs` and log `postgresql` storage plus the species
  count.

**Deviation from the issue's example schema:** the issue's `species_id` /
`target_species_id` / `add|remove` example is superseded by the richer model:
`subject_species_id`, `object_species_id`, `interaction_type_id`,
`direction`, `action in (add|update|retract)`, and evidence columns/JSON. The
table name `relationship_revisions` is retained.

**Stricter than #67:** the issue allowed an offline JSON fallback. This plan
rejects that risk: runtime requires PostgreSQL; JSON is test/seed-only.

---

## 2. Target domain model

### 2.1 Mode and edge kinds

```rust
pub enum RelationshipMode {
    Taxonomic,
    Interaction,
}

pub enum RelationshipKind {
    Taxonomic,
    Interaction,
}

pub struct RelationshipEdge {
    pub kind: RelationshipKind,
    pub source: SpeciesId,
    pub target: SpeciesId,

    // Taxonomic only
    pub taxonomic_score: Option<TaxonomicScore>,

    // Interaction only
    pub assertion_id: Option<u64>,
    pub interaction_type: Option<InteractionType>,
    pub direction: Option<Direction>,
    pub confidence: Option<InteractionConfidence>,
    pub status: Option<AssertionStatus>,
    pub evidence: Vec<InteractionEvidence>,
}
```

`status` is additive and always present on interaction edges (`active` /
`disputed`). `retracted` assertions never become edges. v1 has **no endpoint
that writes `disputed`**; the value is read-only and forward-compatible.

Each response contains edges of exactly one kind, selected by `mode`.
`assertion_id` is the only handle the UI has for an update/retract revision;
without it the correction flow cannot name a specific assertion.

### 2.2 Interaction type vocabulary

`InteractionType` is a Django-owned PostgreSQL row, not a Rust enum. It is
read from the database for validation and response rendering; it is never
cached in `api-server`.

```rust
pub struct InteractionType {
    pub id: i64,
    pub code: String,          // "eats", "pollinates"
    pub label: String,         // display label
    pub default_direction: Direction,
    pub description: Option<String>,
    pub is_active: bool,
    pub sort_order: i32,
}
```

### 2.3 Interaction assertion

```rust
pub struct InteractionAssertion {
    pub id: u64,
    pub subject_id: SpeciesId,
    pub object_id: SpeciesId,
    pub interaction_type_id: i64,
    pub direction: Direction,
    pub evidence: InteractionEvidence,
    pub confidence: InteractionConfidence,
    pub status: AssertionStatus,
}
```

Supporting enums:

```rust
pub enum Direction {
    Directed,
    Undirected,
}

pub enum EvidenceBasis {
    PreservedSpecimen,
    HumanObservation,
    MachineObservation,
    Literature,
    LocalKnowledge,
    Inferred,
}

pub enum InteractionConfidence {
    High,
    Medium,
    Low,
    Inferred,
}

pub enum AssertionStatus {
    Active,
    Retracted,
    Disputed,
}
```

### 2.4 Snapshot

```rust
pub struct InteractionSnapshot {
    pub species: Vec<Species>,
    pub assertions: Vec<InteractionAssertion>,
    pub interaction_types: Vec<InteractionType>,
}
```

The snapshot is the pure domain input consumed by validation, revision
application, and exploration. In runtime, `api-server` assembles the pieces
from PostgreSQL per request: the interaction centre's assertions, the
counterparty species for those assertions, and the interaction-type rows.
Only tests may construct the full snapshot from fixtures, and only tests may
use the full species list.

---

## 3. Mode behavior

| Concern | `Taxonomic` mode | `Interaction` mode |
|---|---|---|
| Edge source | Derived from `Species.taxonomy`, `habitats`, `characteristics` | Explicit `InteractionAssertion` records |
| Direction | Undirected | `Directed` or `Undirected` |
| Score | Taxonomic similarity / affinity | Evidence confidence |
| Revision | Not revisionable in Module 2 | Revisionable via interaction revision queue |
| Kingdom filter | Allowed as a similarity heuristic | Must not block legitimate cross-kingdom interactions |
| Graph style | Undirected edges | Directed edges; two-way shown as two edges or one undirected edge |
| Ranking | Taxonomic affinity, then score | Evidence tier/confidence, then id |
| Missing data | Coverage of similarity dimensions | `Unknown`, never interpreted as "no interaction" |
| `related` list | Populated and grouped by affinity | Always present but empty; the graph comes from `network.edges` |
| Kingdom gate | Applied to candidate filtering | Never applied |
| Envelope | Same envelope, `mode=taxonomic` | Same envelope, `mode=interaction` |

No response contains both edge kinds.

---

## 4. API contract

### 4.1 Query

```text
GET /api/v1/species/:id/relationships?mode=taxonomic&min_score=0.4&limit=50&required_basis=habitat
GET /api/v1/species/:id/relationships?mode=interaction&interaction_type=eats&confidence=high&include_inferred=false&limit=50
```

- `mode` is optional in the API and defaults to `taxonomic` (D20); Django
  always sends it.
- Any other `mode` value, including `both`, returns `400 invalid_mode`.
- Taxonomic-only parameters: `min_score`, `limit` (`1..=50`),
  `required_basis`. Interaction-only parameters: `interaction_type` (code),
  `confidence`, `include_inferred` (default `false`), `limit`.
- `include_inferred` is accepted and is a no-op in v1: no inference model
  exists yet, and the response advertises `model.inference: "none"`. Django
  hides the filter until that field changes.
- A parameter belonging to the other mode returns a 400 (`invalid_query`,
  `invalid_basis`, or `invalid_mode` as appropriate) instead of being silently
  ignored, so a stale form cannot render a misleading graph.
- The envelope is unchanged: `{"status":"success","data":{…}}`. Only the
  `data` object is described below and it always keeps the existing keys
  (D27).

### 4.2 Taxonomic response

The shape is the current one plus `mode`, edge `kind`, and `model`. Key names
(`related`, `score`, `network`, `weights`, `scoring_version`) are **not**
renamed in v1, so the Django client keeps working; the Rust semantic rename
to `TaxonomicScore` stays internal.

```json
{
  "status": "success",
  "data": {
    "mode": "taxonomic",
    "center_id": 1,
    "related": [
      {
        "species": { "id": 3, "scientific_name": "Pongo abelii" },
        "score": { "total": 0.85, "coverage": 1.0, "evidence": [] },
        "explanations": ["Same genus: Pongo"],
        "taxonomic_affinity": "genus"
      }
    ],
    "network": {
      "nodes": [
        { "id": 1, "label": "Pongo pygmaeus", "is_center": true },
        { "id": 3, "label": "Pongo abelii", "is_center": false }
      ],
      "edges": [
        {
          "kind": "taxonomic",
          "source": 1,
          "target": 3,
          "score": { "total": 0.85, "coverage": 1.0, "evidence": [] },
          "explanations": ["Same genus: Pongo"],
          "taxonomic_affinity": "genus"
        }
      ]
    },
    "weights": { "taxonomy": 0.5, "habitat": 0.3, "characteristic": 0.2 },
    "scoring_version": "relationship-v1",
    "model": { "name": "taxonomic-similarity", "version": "v1" }
  }
}
```

### 4.3 Interaction response

```json
{
  "status": "success",
  "data": {
    "mode": "interaction",
    "center_id": 1,
    "related": [],
    "network": {
      "nodes": [
        { "id": 1, "label": "Pongo pygmaeus", "is_center": true },
        { "id": 42, "label": "Ficus obscura", "is_center": false }
      ],
      "edges": [
        {
          "kind": "interaction",
          "assertion_id": 91,
          "source": 1,
          "target": 42,
          "score": null,
          "explanations": [],
          "interaction_type": {
            "id": 3,
            "code": "eats",
            "label": "Eats",
            "default_direction": "directed"
          },
          "direction": "directed",
          "confidence": "high",
          "status": "active",
          "evidence": [
            {
              "basis": "literature",
              "source": "https://doi.org/10.0000/example",
              "locality": null,
              "observed_at": null
            }
          ]
        }
      ]
    },
    "weights": null,
    "scoring_version": "interaction-evidence-v1",
    "model": {
      "name": "interaction-evidence",
      "version": "v1",
      "calibration": "none",
      "inference": "none"
    }
  }
}
```

`related` is always present (empty in interaction mode) so existing callers
that read it do not break. Interaction edges are center-relative: when the
center is the assertion object, the edge is still rendered `subject → object`
(so it points **into** the center) and `direction`/type are never flipped.
Retracted assertions never appear; disputed assertions appear with
`status: "disputed"` when present.

Response invariants enforced by tests:

- All `network.edges` share the `kind` implied by `data.mode`.
- Taxonomic edges never carry `assertion_id`; interaction edges always do.
- Interaction responses never carry a `score`; taxonomic ones never carry
  `interaction_type`/`evidence`.
- `data.mode` matches the request, and `network`/`related` are never merged
  across modes.

---

## 5. Revision contract

### 5.1 Payload

```json
{
  "subject_species_id": 1,
  "object_species_id": 42,
  "interaction_type_id": 3,
  "direction": "directed",
  "action": "add",
  "evidence": {
    "basis": "literature",
    "source": "https://doi.org/...",
    "locality": null,
    "observed_at": null
  },
  "reason": "Published record of Pongo pygmaeus feeding on Ficus obscura.",
  "citation_url": "https://..."
}
```

Update/retract form (`action` is `update` or `retract`):

```json
{
  "assertion_id": 91,
  "action": "retract",
  "reason": "The original record was a misidentification.",
  "citation_url": "https://..."
}
```

- `add` requires `subject_species_id`, `object_species_id`,
  `interaction_type_id`, `direction`, and `evidence`. `assertion_id` must be
  absent (`400 invalid_revision`).
- `update` and `retract` require `assertion_id`. The server resolves
  `subject_species_id`, `object_species_id`, `interaction_type_id`, and
  `direction` from that assertion and stores them on the revision row for
  audit. Fields that are also sent must match the assertion, otherwise
  `400 invalid_revision`.
- `update` may replace evidence, `locality`, `observed_at`, and `confidence`;
  omitted fields keep their current value.
- `retract` affects exactly one assertion and never cascades to other rows.

### 5.2 Validation

`validate_revision` checks:

- both species exist, and the `:id` path parameter matches: it must be the
  subject for `add`, and either the subject or the object for
  `update`/`retract`;
- `subject_id != object_id`;
- interaction type exists, is active, and is direction-compatible;
- `add` requires evidence and source, and must not carry `assertion_id`;
- `update`/`retract` require `assertion_id`; that assertion must exist, be
  `active`, and be reachable from both species in the revision;
- no kingdom-plausibility gate exists in v1 (D22): the curated
  `interaction_types` vocabulary is the only gate, so cross-kingdom
  assertions are never rejected by a hardcoded kingdom map;
- no duplicate active assertion for the same subject/object/type/locality,
  excluding the assertion being updated;
- reason and citation URL contracts.

### 5.3 Application

`apply_revision`:

- accepts `&InteractionSnapshot`;
- returns a new `InteractionSnapshot`;
- adds, updates, or retracts exactly one assertion, keyed by `assertion_id`
  for update/retract;
- never mutates `Species.habitats` or `Species.characteristics`;
- is idempotent for replay;
- skips vanished species/assertions in the approved fold;
- folds approved revisions sorted by id for determinism.

`apply_revision` / `apply_approved_revisions` remain the pure reference
implementation, used for tests, fixtures, and replay verification. Runtime
approval applies the change directly inside the SQL transaction (W5.1);
`api-server` no longer folds approved revisions over the species snapshot at
startup, because interaction edges live in `interaction_assertions`.

### 5.4 Legacy log

`relationship_revisions.json` currently contains habitat/characteristic edits.

- In PostgreSQL mode, the file is neither read nor written; revisions live in
  `relationship_revisions`.
- Archive it as legacy (keep it at `crates/species-relationships/fixtures/legacy/relationship_revisions.json`)
  and do not replay it into the interaction snapshot (D25).
- Keep it out of runtime entirely; no runtime offline fallback (D26).
- Reject new `field: habitats|characteristics` payloads with a clear error.
- If those corrections are still wanted, implement a separate
  `SpeciesProfileRevision` in the catalogue/portal owner, not Module 2.

---

## 6. Scoring

### 6.1 Taxonomic mode

Reuse the existing evidence pipeline, but rename it as similarity:

- `AttributeKind` → `SimilarityBasis` (or keep as an internal alias);
- `RelationshipScore` → `TaxonomicScore`;
- `calculate_relationship` → `calculate_similarity` (keep a deprecated alias for compatibility);
- weights remain configurable and documented as a **similarity heuristic**, not interaction probability.

**Status (Phase 3): done.** The three renames above landed with deprecated
aliases; formulas and thresholds are unchanged. Improvements 1–4 remain
separate changes.

Recommended improvements, in order:

1. Replace Jaccard with Sørensen–Dice for habitat presence/absence.
2. Replace the genus/family/order step function with a documented normalized
   taxonomic path distance, or a patristic distance when a tree is available.
3. Replace characteristic Jaccard with Gower similarity once structured traits
   (numeric values/units) are available. Until then keep `HashSet<String>`
   labels (resolved decision 5, §11).
4. Keep `coverage` as a data-availability measure, not as confidence.

Preserve the main-branch additions: `taxonomic_affinity` (`genus`/`family`/
`order`) stays on `RelatedSpecies`/`NetworkEdge`, and the kingdom gate stays in
`discovery::score_candidates`. Renaming is semantic (Rust) only; the JSON keys
`score`, `related`, and `network` do not change (D27).

If improvement 2 or 3 is attempted, it is a separate change with its own
tests. Do not bundle a scoring-formula change into the mode split: the mode
split must be behavior-preserving for taxonomic mode.

### 6.2 Interaction mode

Return observed assertions first, with evidence and confidence. For inferred
edges, use interaction-type-specific evidence:

- trait matching (body size, gape, flower/proboscis, phenology);
- phylogenetic proximity as a prior;
- spatial/niche overlap as an opportunity filter;
- co-occurrence residual only after detection/abundance correction;
- optional interaction-profile similarity.

For v1, output an ordinal confidence (`High`, `Medium`, `Low`, `Inferred`) and
set `calibration: "none"`. Do not output a probability until the model is
calibrated against held-out interactions.

A future calibrated model can use:

```text
logit P(I_ijt = 1) = α_t + β_t · x_ijt + u_i + v_j
```

with interaction-type-specific intercepts, species random effects, and
hierarchical priors. Training happens offline; Rust only applies the exported,
versioned model.

---

## Cross-repo contract

```mermaid
sequenceDiagram
    participant B as Browser
    participant D as Django portal
    participant A as Axum API

    B->>D: GET /repository/species/1/?mode=interaction
    D->>A: GET /api/v1/species/1/relationships?mode=interaction
    A-->>D: ExplorerResult (interaction edges only)
    D-->>B: HTML partial + graph JSON

    B->>D: POST /repository/species/1/revisions/submit/
    D->>A: POST /api/v1/species/1/relationships/revisions
    A-->>D: 201 pending interaction revision
    D-->>B: updated revision panel
```

| Rust/Axum contract | Django consumer | Django rendering |
|---|---|---|
| `mode=taxonomic` / `mode=interaction` | `relationships_client.fetch_relationships(..., mode=...)` | Toggle state, filter form, graph layer |
| `ExplorerResult.mode` | `views.species_read_view` | Title, legend, ranking label |
| `ExplorerResult.edges` with `kind=taxonomic` | `_relationship_graph` | Undirected Cytoscape edges |
| `ExplorerResult.edges` with `kind=interaction` | `_relationship_graph` | Directed edges, type colors, evidence tooltips |
| `InteractionRevision` payload | `revision_client.submit_revision` | Revision form fields |
| Error codes (`invalid_revision`, `species_not_found`, etc.) | `RevisionServiceError` / `RelationshipServiceError` | Banner/message mapping |

---

## 7. Workstreams

### W1 — Domain types and mode

- Add `RelationshipMode`, `RelationshipKind`, `RelationshipEdge`.
- Add `InteractionType`, `Direction`, `EvidenceBasis`, `InteractionConfidence`,
  `AssertionStatus`, `InteractionAssertion`, `InteractionSnapshot`.
- Add `mode` to `ExplorerResult`; `weights` becomes `Option<ScoreWeights>`.
  Interaction results carry `related: []` and `weights: None`. Every edge
  carries `kind`; interaction edges carry `assertion_id`.
- Keep `RelationshipRevision` name, but replace its fields with interaction
  target/action/evidence fields (including `assertion_id`).

### W2 — Taxonomic mode

- Preserve current behavior behind `mode = Taxonomic`.
- Rename types/functions to similarity terminology (Phase 3):
  `SimilarityBasis`, `TaxonomicScore`, `calculate_similarity`,
  `explain_similarity`. Deprecated aliases stay for compatibility:
  `AttributeKind`, `RelationshipScore`, `calculate_relationship`.
- Weights are documented as a **similarity heuristic**, not an interaction
  probability. JSON keys (`score`, `related`, `network`, `weights`) and
  `scoring_version = "relationship-v1"` are unchanged (D27).
- Keep the kingdom gate only for taxonomic similarity.
- Keep taxonomic edges undirected and non-revisionable.

### W3 — Interaction mode

- Load/seed interaction assertions. Phase 2 ships a synthetic
  `test_fixtures::interaction_scenario`; the curated Borneo
  GloBI/literature fixture lands with the Phase 6 seed loader (no fabricated
  citations are committed as demo data).
- Validate the assertion graph in `interaction::validate::validate_snapshot`:
  self-loops, unknown species/types, direction mismatches, and duplicate
  active assertions. Deactivated types stay valid for historical assertions;
  only new revisions reject them. Type/kingdom plausibility is intentionally
  not checked (D22).
- Build interaction edges in `interaction::edges::build_interaction_graph`.
  Edges map one-to-one to non-retracted assertions and keep `assertion_id`;
  disputed assertions are included with `status = disputed`. Directed edges
  stay `source = subject`, `target = object` even when the center is the
  object.
- Rank edges by confidence tier, then assertion id. This is
  the "confidence aggregation" for v1: observations are ranked, not merged,
  because merging would make the retract/update target ambiguous (D19).
- `limit` is `1..=50`; assertions whose interaction type or counterparty
  species is missing are skipped so one stale row cannot blank the graph.
- Add v1 inferred-edge rules behind a feature flag or `include_inferred` query
  parameter (Phase 4; no inference exists in Phase 2).

### W4 — Revision

- Add the interaction engine in `interaction::revision` (`validate_revision`,
  `apply_revision`, `apply_approved_revisions`, `default_confidence`). This is
  additive in Phase 1 so the workspace keeps compiling.
- The legacy species-attribute `validate_revision`/`apply_revision`/
  `apply_approved_revisions` and `RelationshipRevision` are deleted in Phase 6,
  when the API flips to `InteractionRevision` and `Store`.
- Update the API revision payload and Django form.
- Migrate/archive the legacy revision log.
- Reject new habitat/characteristic payloads at the API boundary (the
  interaction engine has no field/value concept at all).

### W5 — Network and API

- `network.rs` builds nodes plus one edge kind selected by mode.
- `explore_relationships` accepts `RelationshipMode`.
- API route adds `mode`; the response contains only the selected edge list and
  keeps the existing envelope/keys (D27).
- Species are loaded once at startup into `AppState`. That list serves search,
  taxonomy, comparison, and the taxonomic candidate set. Interaction mode does
  **not** rescan it per request: it resolves the center plus only the
  counterparties returned by `WHERE subject_species_id = $1 OR
  object_species_id = $1`, using the existing
  `kalimantanbio_shared::db::fetch_species_by_id`.
- Assertions, revisions, and interaction types are read from PostgreSQL on
  every request; there is no startup cache for them and no in-memory canonical
  revision store.
- `AppState.species` becomes immutable (`Arc<Result<Vec<Species>, String>>`),
  because approval no longer mutates species. Remove the `RwLock` and the
  startup `apply_approved_revisions` fold from `main.rs`.
- Delete the orphaned `crates/api-server/src/state.rs` (D23). It is not
  declared as a module, references the removed
  `taxonomy::dummy_synonym_records`, and would not compile if added.

#### W5.1 PostgreSQL persistence (#67)

- Add a required `db_pool: sqlx::PgPool` to production `AppState`; create the
  pool once at startup. If `DATABASE_URL` is missing, invalid, or unreachable,
  abort startup with a clear error. There is no fixture path (D26).
- `ensure_schema()` runs idempotently at startup for the Rust-owned tables. It
  also verifies that Django's `interaction_types` table exists; if not, abort
  with "run Django migrations first".
- Use runtime `sqlx::query` (not compile-time query macros) so builds do not
  require a live database.
- Keep the pool in `AppState`; do not create/drop it per request.
- Read interaction types, assertions, and revisions from PostgreSQL per
  request. No interaction-type cache.
- Unit tests use an explicit test store/double; integration tests use a test
  PostgreSQL database. JSON is seed/test input only.
- Startup log states `storage=postgresql` plus the species count and removes
  the stale `todo!()` comment in `main.rs` (the shared db helpers are already
  implemented; only the comment is stale).

**Species data:** load the full species table once with
`kalimantanbio_shared::db::fetch_all_species`. That is required by taxonomic
mode, whose candidate set is every other species, and by the other module
routes sharing `AppState`. Interaction mode never needs the full table: it
fetches only the center plus the assertion counterparties by id. Do not reload
all species per request, and do not fold interaction revisions into the
species snapshot; edges come from `interaction_assertions`.

**Connection handling:** one pool, created once. A mid-request DB error maps to
`503 data_unavailable`; the handler never retries against a stale/empty
in-memory copy.

**Startup order (matters):** `ensure_schema` must run in this order, otherwise
the FK creation fails with a confusing error:

1. `SELECT to_regclass('interaction_types')`; if `NULL`, abort with "run
   Django migrations first".
2. `CREATE TABLE IF NOT EXISTS interaction_assertions …` (FK now resolvable).
3. `CREATE TABLE IF NOT EXISTS relationship_revisions …`.
4. `CREATE INDEX IF NOT EXISTS …`.
5. Log `storage=postgresql`, species count, and interaction-type count.

**Testability / `AppState` shape (do not put a bare `PgPool` in `AppState`):**
five route test modules build `AppState` directly today
(`routes/{relationship,revision,search,comparison,taxonomy}.rs`, plus
`knowledge.rs`); a concrete `PgPool` field would make every unit test require a
live database and break the plan's own "unit tests use a test store/double"
rule. Use a store enum instead:

```rust
pub enum Store {
    Postgres(PgStore),   // created in main() from the required pool
    Memory(MemoryStore), // unit/route tests and contract fixtures
}

pub struct AppState {
    pub species: Arc<Result<Vec<Species>, String>>,
    pub store: Arc<Store>,
    pub owner_key: Option<String>,
}
```

`Store` exposes the revision/assertion/type operations (submit, list_species,
list_queue, approve, reject, assertions_for_species, species_by_id,
interaction_types); each method `match`es the variant, so no `async-trait`
dependency and no dyn dispatch are needed. `MemoryStore` is small and always
compiled; do not gate it behind `#[cfg(test)]`, because the integration tests
live in `crates/api-server/tests/` and would not see it.

Move the repeated test constructors into one helper in `routes/mod.rs`
(`test_state(species)`, `fixture_state()`, `unavailable_state()`) and update
all six route test modules. This is required work, not incidental cleanup.

`PgStore` is the only variant `main()` can construct: it exits if
`DATABASE_URL` is missing or the pool fails, so production cannot reach
`MemoryStore` by accident.

Schema (same database as Django):

`interaction_types` is created and owned by Django; the Rust `api-server` only
reads it. The other two tables are created by `api-server`.

```sql
CREATE TABLE IF NOT EXISTS interaction_assertions (
    id BIGSERIAL PRIMARY KEY,
    subject_species_id BIGINT NOT NULL,
    object_species_id BIGINT NOT NULL,
    interaction_type_id BIGINT NOT NULL REFERENCES interaction_types (id),
    direction TEXT NOT NULL CHECK (direction IN ('directed', 'undirected')),
    evidence_basis TEXT NOT NULL,
    source_url TEXT,
    locality TEXT,
    observed_at TEXT,
    confidence TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('active', 'retracted', 'disputed')),
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    CHECK (subject_species_id <> object_species_id)
);

CREATE TABLE IF NOT EXISTS relationship_revisions (
    id BIGSERIAL PRIMARY KEY,
    subject_species_id BIGINT NOT NULL,
    object_species_id BIGINT NOT NULL,
    assertion_id BIGINT REFERENCES interaction_assertions (id),
    interaction_type_id BIGINT NOT NULL REFERENCES interaction_types (id),
    direction TEXT NOT NULL CHECK (direction IN ('directed', 'undirected')),
    action TEXT NOT NULL CHECK (action IN ('add', 'update', 'retract')),
    evidence JSONB,
    confidence TEXT,
    reason TEXT NOT NULL,
    citation_url TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
    submitted_at BIGINT,
    reviewed_at BIGINT,
    review_note TEXT,
    CHECK (subject_species_id <> object_species_id),
    CHECK ((action = 'add') = (assertion_id IS NULL))
);

CREATE INDEX IF NOT EXISTS idx_interaction_subject
    ON interaction_assertions (subject_species_id);
CREATE INDEX IF NOT EXISTS idx_interaction_object
    ON interaction_assertions (object_species_id);
CREATE INDEX IF NOT EXISTS idx_revision_pair
    ON relationship_revisions (subject_species_id, object_species_id);
CREATE INDEX IF NOT EXISTS idx_revision_status
    ON relationship_revisions (status);
CREATE INDEX IF NOT EXISTS idx_revision_assertion
    ON relationship_revisions (assertion_id);
```

SQL operations:

- `submit` (`add`): load the interaction type from PostgreSQL, validate it is
  active and direction-compatible, reject a duplicate pending revision for the
  same pair/type/action, then `INSERT ... RETURNING` with `assertion_id = NULL`.
- `submit` (`update`/`retract`): load the target assertion, verify it is
  `active` and reachable from both species, copy its
  `subject`/`object`/`type`/`direction` into the revision row, set
  `assertion_id`, then insert.
- `list_species`: `WHERE subject_species_id = $1 OR object_species_id = $1`
  ordered by id.
- `list_queue`: filter by status, ordered by id.
- `approve`/`reject`: `UPDATE ... WHERE id = $1 AND status = 'pending'
  RETURNING`; approval also inserts, updates, or retracts the corresponding
  assertion in the same transaction. For `update`/`retract`, the assertion is
  selected by `assertion_id` under the same transaction, so a concurrent
  delete yields `409 invalid_revision`, not a partial apply.
- Interaction-type lookups join `interaction_types` per request; no cache.

**Local development database (important):**

- Reuse the existing Django local PostgreSQL container/database
  (`borneo_biodiversity_portal_local_postgres`, exposed on local port `5432`),
  not a new database or container (D16).
- Point `api-server` `DATABASE_URL` at the **same database name/user** as
  Django's local `DATABASE_URL` from
  `biodiversitas_borneo_production/.envs/.local/.postgres`, but at host
  `localhost` for a process on the host. `.envs/.local/.postgres` uses host
  `postgres`, which only resolves inside the Compose network.
- `interaction_types` is created by Django migrations and edited in Django
  admin. `interaction_assertions` and `relationship_revisions` are created by
  `api-server`; Django does not migrate them.
- Run `python manage.py migrate` before starting `api-server`.
- If `api-server` points at a different database, revisions will appear to
  work in Axum but will not be the same data Django sees. Keep both URLs in
  sync.
- Do not commit the local `.env` or database credentials. Remove
  `SPECIES_FIXTURE` and `REVISIONS_LOG` from `.env.example` (D26).

### W6 — Django portal

**Status (Phase 7): done.** Clients, views, forms, templates, graph script,
tests, and the `en_US`/`id` catalogs are updated.

#### W6.0 Data ownership

PostgreSQL is canonical. Ownership is split by table:

| Table | Owner | Edited via |
|---|---|---|
| `interaction_types` | Django `repository` model + migration | Django admin |
| `interaction_assertions` | Rust `api-server` | Axum/owner workflow |
| `relationship_revisions` | Rust `api-server` | Axum/owner queue |

`relationship_revisions.assertion_id` is nullable: `NULL` for `add`, set for
`update`/`retract`. Django displays it read-only so the owner can see which
assertion a correction targets; it never invents or rewrites one.

Django's `InteractionType` model fields:

- `code` (unique slug, e.g. `eats`)
- `label`
- `default_direction` (`directed` / `undirected`)
- `description`
- `is_active`
- `sort_order`
- `created_at`, `updated_at`

**Status: implemented** in `models.py`, with `InteractionTypeAdmin` and the
`0024_interactiontype.py` migration (schema + seven default rows + reverse).
`Meta.db_table = "interaction_types"` is part of the cross-repo contract: the
Rust store reads that exact table name.

No `ro_iri` field. No Django model for assertions or revisions. Django only
adds the `InteractionType` model/admin/migration and seeds it with a **data
migration** (D24, `0024_interactiontype.py` plus the seven default rows).
JSON fixtures are tests-only. `InteractionType` edits take effect on the next
`api-server` query; there is no cross-process cache. Prefer deactivating a
type (`is_active = false`) over deleting it, so historical
assertions/revisions keep a valid reference.

#### W6.1 HTTP clients (`apps/repository/`)

- `relationships_client.py`
  - add `mode` to `fetch_relationships`; send it as a query parameter.
  - validate that the response `mode` matches the request; reject mixed edge
    kinds as `invalid_response`.
  - map new error codes (`invalid_mode`, `invalid_query`, `invalid_basis`,
    `invalid_revision`) to actionable messages.
- `revision_client.py`
  - replace the habitat/characteristic payload with subject/object species,
    interaction type, direction, evidence, locality/date, reason, and
    citation URL.
  - send `add`, `update`, and `retract` actions.
  - keep owner-key handling and existing HTTP error mapping.
- Both clients stay thin: no scoring, inference, or validation duplication.

#### W6.2 Views and URLs (`views.py`, `urls.py`)

- `species_read_view`
  - read `mode` from `GET`; default to `taxonomic` (D20).
  - pass `mode` to `fetch_relationships`.
  - build context separately for taxonomic and interaction responses; never
    merge the two edge lists. `grouped_related` is emptied in interaction
    mode; interaction context is built from `network.edges`.
  - show the revision panel only in interaction mode.
  - preserve `mode` across HTMX swaps and filter submissions; every `hx-get`
    URL carries `mode`.
  - `_relationship_graph()` must stop gating on `related` (today it returns
    `None` when `related` is empty, which would blank every interaction graph).
    Build nodes/edges from `data.network` in both modes.
- `species_revision_submit_view`
  - parse the new interaction fields; for `add`, the page species is the
    subject; for `update`/`retract`, the subject/object/type come from the
    posted `assertion_id` and are re-validated by Axum.
  - keep honeypot, throttle, and CSRF behavior.
  - call `submit_revision`; render the interaction revision panel.
- `revision_queue_view`
  - render subject → object, interaction type, direction, evidence, source,
    and action.
  - keep staff/DLH permission checks unchanged.
- URL paths stay as-is; the mode is a query parameter, not a new route.

#### W6.3 Forms (`forms.py`)

- Replace `RevisionProposalForm` fields:
  - `object_species` (species picker; subject comes from the page/URL),
  - `interaction_type` (`ModelChoiceField` over active `InteractionType` rows,
    ordered by `sort_order`, `label`),
  - `direction` (defaulted from the selected type; the API rejects a mismatch),
  - `evidence_basis`,
  - `source_url` / `doi`,
  - `locality`,
  - `observed_at`,
  - `reason`,
  - `citation_url`,
  - honeypot.
- Add a correction form (update/retract) with a hidden `assertion_id` plus
  `action`, `reason`, and `citation_url`; the retract control lives next to the
  edge in the interaction panel. One form class with an `action` discriminator
  is enough; do not add a second template hierarchy.
- Validation mirrors the Axum contract but remains user-facing; the API is
  still authoritative. Do not re-implement type/kingdom plausibility (D22).
- Remove `field`, `value`, and habitat/characteristic choices.
- For large species tables, use a searchable picker instead of loading every
  species into a plain `<select>`. Implemented with an Alpine
  `searchableSelect` component for object species and interaction type; no new
  frontend dependency. Required fields carry the existing `*` marker.
- Strength value/unit was removed from the form, API, domain, and database.
- Do not hardcode interaction-type choices in Python or JavaScript; read them
  from `InteractionType` (form) and the API response (display).

#### W6.4 Templates

- `templates/repository/species/_relationships.html`
  - add a two-state toggle: Taxonomic / Interaction.
  - taxonomic filters: min score, limit, required basis.
  - interaction filters: interaction type, confidence, include inferred,
    limit. Render “include inferred” only when `data.model.inference` is not
    `"none"`; in v1 it stays hidden and the parameter stays a no-op.
  - update heading, count badge, and explanatory copy per mode.
  - interaction panel shows evidence/source metadata and a per-edge
    “Correct / Retract” control carrying `assertion_id`; taxonomic panel shows
    similarity evidence only and no correction controls.
  - render `interaction_type.label`/`code` from the API; do not hardcode a
    label map in the template.
  - render nothing (with a neutral “no recorded interactions” message) when
    `network.edges` is empty in interaction mode; never fall back to
    taxonomic edges.
- `templates/repository/species/_revision_form.html`
  - interaction fields only; remove habitat/characteristic inputs.
  - explain that the proposal targets a relationship between two species.
- `templates/repository/species/_revision_list.html`
  - show “Subject → Object”, type, action, evidence, source; remove
    `field`/`value` references.
  - for update/retract, show the target assertion id so the owner can trace it.
- `templates/repository/revisions/queue.html`
  - show pair, type, direction, evidence, source, reason; approve/reject
    unchanged. Show `assertion_id` for update/retract rows.
- `templates/repository/species/read.html`
  - include the toggle and ensure HTMX targets remain stable.

#### W6.5 Graph script (`static/js/relationships_graph.js`)

**Status (Phase 8): implemented.** Interaction edges are coloured per type,
A→B and B→A use opposite `unbundled-bezier` control points, inferred edges
are dashed, disputed edges dotted, and the type legend is built from the
rendered edges. The Playwright smoke check remains manual; there is no
browser-test runner in the repo.

- Make the widget mode-aware (`data-mode` on the graph element).
- Taxonomic mode: undirected edges, similarity styling, no arrowheads.
- Interaction mode: directed edges with arrowheads; edge color by interaction
  type; dashed style for inferred.
- Two-way interactions: render A→B and B→A as distinct directed edges with
  slight curvature/offset, or as one undirected edge only when the interaction
  type is explicitly undirected. Never collapse a two-way pair into a
  self-loop or a single arrow.
- Preserve zoom/fit behavior; no server-provided layout coordinates.
- Tooltips include type, direction, evidence basis, source, locality/date.
- Do not render both modes in one canvas.

#### W6.6 Permissions, settings, and localization

**Status (Phase 8): implemented** for the new UI: the toggle exposes
`role="tab"`/`aria-selected`/`aria-controls`, the graph is a labelled image,
interaction edges render as a labelled text list, the retract reason has a
label, and the `id` catalog translates the toggle, interaction form, evidence
labels, retract flow, and empty states.

- `permissions.py`: retain `can_review_revisions` / staff-DLH checks.
- `config/settings/base.py`: reuse `AXUM_RELATIONSHIPS_URL` and
  `AXUM_OWNER_KEY`; optionally add `AXUM_RELATIONSHIP_DEFAULT_MODE`.
- Add Indonesian/English strings for the toggle, interaction labels, evidence
  fields, and error messages; update locale files.
- Ensure the toggle is keyboard-accessible and does not rely on color alone.
- Dynamic enum words (basis, direction, confidence, action, status) go through
  the `interaction_term` template filter, so UI chrome translates while the
  Django-owned vocabulary labels stay canonical English.

#### W6.7 Seed/demo data

- Seed the seven default `InteractionType` rows in a Django **data migration**
  (D24, D28), not in a fixture and not in `seed_relationship_demo`.
- Seed interaction assertions through the `api-server` fixture/SQL path, not a
  Django assertion model. Reference interaction types by **`code`**, never by
  numeric id, so a fresh database with different sequence values still seeds
  correctly.
- Keep species seeding separate from interaction seeding so the Axum fixture,
  PostgreSQL, and Django demo agree on IDs. Species IDs must come from
  `repository_species`; never renumber them.
- `management/commands/seed_relationship_demo.py` only seeds species; add a
  companion command only if it posts interactions through the API.

#### W6.8 Django tests

Update and extend:

- `apps/repository/tests/test_interaction_type_admin.py` (new)
- `apps/repository/tests/test_relationships_client.py`
- `apps/repository/tests/test_relationships_view.py`
- `apps/repository/tests/test_revision_client.py`
- `apps/repository/tests/test_revision_views.py`

Add cases for mode propagation, one-layer rendering, two-way interaction
rendering, new revision fields, removed habitat/characteristic fields,
`assertion_id` capture on the retract control, `_relationship_graph` working
from `network.edges` with an empty `related`, and error mapping. Use mocked
Axum responses; do not require a live server.

### W7 — Rust tests and documentation

Django tests are specified in W6.8.

- Unit tests for types, validation, revision, mode separation, edge direction.
- Integration tests for both API modes and revision approval/rejection.
- PostgreSQL integration tests for revision/assertion persistence and restart.
  `postgres_roundtrip_survives_restart` creates a schema-scoped database, runs
  `ensure_schema` twice, submits/approves/retracts, and re-reads through a new
  store. It skips when `TEST_DATABASE_URL` is unset.
- Update `crates/species-relationships/AGENTS.md`,
  `crates/api-server/AGENTS.md`,
  `planning/planning-modul-2-species-relationship-explorer.md` §17/§20,
  and `MASTERPLAN.md` where the public contract changes.
- Add a seeded Borneo interaction fixture (GloBI/literature) for demos.

---

## 8. File-by-file change list

| File | Change |
|---|---|
| `crates/species-relationships/src/types.rs` | Interaction types, mode/kind/edge, assertion/snapshot |
| `crates/species-relationships/src/interaction/edges.rs` | `build_interaction_graph`, ranking, limit |
| `crates/species-relationships/src/interaction/validate.rs` | `validate_snapshot` assertion-graph checks |
| `crates/species-relationships/src/interaction/revision.rs` | `validate_revision`, `apply_revision`, `apply_approved_revisions` |
| `crates/species-relationships/src/scoring.rs` | Rename to taxonomic similarity; keep deprecated alias |
| `crates/species-relationships/src/evidence.rs` | Taxonomic evidence only; add trait/niche evidence later |
| `crates/species-relationships/src/discovery.rs` | Branch by mode; kingdom gate only for taxonomic mode |
| `crates/species-relationships/src/network.rs` | Build typed edges; one kind per response |
| `crates/species-relationships/src/revision.rs` | Legacy species-attribute revision functions; deleted in Phase 6 |
| `crates/species-relationships/src/lib.rs` | Mode parameter; new re-exports |
| `crates/species-relationships/src/interaction/` | Assertion edges, graph validation, revision engine (inference lands in Phase 4) |
| `crates/species-relationships/src/test_fixtures.rs` | Synthetic interaction scenario (types, active/disputed/retracted assertions) |
| `crates/species-relationships/tests/` | Mode, revision, and interaction integration tests |
| `crates/species-relationships/docs/` | This plan and follow-up notes |
| `crates/api-server/src/routes/relationship.rs` | `mode` query; response shape; unit tests use the shared `test_state` helper |
| `crates/api-server/src/routes/revision.rs` | Interaction revision payload/validation; store-backed handlers; tests use `Memory` store |
| `crates/api-server/src/routes/mod.rs` | New shared `test_state` / `fixture_state` / `unavailable_state` helpers (D29) |
| `crates/api-server/src/routes/{search,comparison,taxonomy,knowledge}.rs` | Mechanical update to the new `AppState` shape in their tests |
| `crates/api-server/src/store.rs` | New: `Store { Postgres(PgStore), Memory(MemoryStore) }`, `MemoryStore`; no JSON runtime path (D29) |
| `crates/api-server/src/main.rs` | Required `db_pool`, startup schema/preflight/logs, immutable species `Arc`, remove `RwLock` and revision fold, remove stale `todo!()` comment |
| `crates/api-server/src/state.rs` | **Delete**: orphaned duplicate `AppState`, not declared as a module, references removed `taxonomy::dummy_synonym_records` (D23) |
| `crates/api-server/src/revision_store.rs` | New: `ensure_schema` (ordered per D30), revision SQL CRUD; no JSON runtime path |
| `crates/api-server/src/interaction_store.rs` | New: assertion schema/load/upsert/retract, type lookup join, `assertion_id` resolution |
| `crates/api-server/Cargo.toml` | `sqlx` dependency (keep the current WIP `dotenvy` addition) |
| `crates/api-server/fixtures/interactions.json` | Seed/test-only interaction assertions |
| `kalimantan-bio/.env.example` | Remove `SPECIES_FIXTURE` and `REVISIONS_LOG`; document required `DATABASE_URL` (D26) |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/models.py` | `InteractionType` model only |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/admin.py` | Register `InteractionType` |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/migrations/` | `0024_interactiontype.py` plus a data migration seeding the seven defaults (D24, D28) |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/fixtures/interaction_types.json` | Tests-only vocabulary fixture; never a runtime fallback |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/relationships_client.py` | `mode` query, response/error validation |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/revision_client.py` | Interaction revision payload/actions |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/forms.py` | Interaction revision form; remove habitat/characteristic fields |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/views.py` | Mode propagation, interaction context, `_relationship_graph` from `network.edges`, revision submit/queue |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/urls.py` | Keep paths; mode is a query parameter |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/permissions.py` | Verify unchanged staff/DLH review permissions |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/management/commands/seed_relationship_demo.py` | Species seed only; interactions seed through Axum/PostgreSQL |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/tests/test_interaction_type_admin.py` | InteractionType admin/model tests |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/templates/repository/species/_relationships.html` | Taxonomic/interaction toggle, filters, panels |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/templates/repository/species/_revision_form.html` | Interaction-only revision form |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/templates/repository/species/_revision_list.html` | Pair/type/evidence display |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/templates/repository/revisions/queue.html` | Owner queue for pair/type/evidence |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/templates/repository/species/read.html` | Toggle/HTMX integration |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/static/js/relationships_graph.js` | Mode-aware directed/undirected rendering |
| `biodiversitas_borneo_production/config/settings/base.py` | Optional default mode setting; reuse Axum URL/key |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/locale/` | New UI strings |
| `biodiversitas_borneo_production/borneo_biodiversity_portal/apps/repository/tests/` | Client/view/template/revision tests |
| `crates/shared/src/db.rs` | No change expected; `fetch_species_by_id` already exists. Add `fetch_species_by_ids` only if counterparty count per request exceeds ~20 |
| `relationship_revisions.json` | Legacy/test fixture only; archived under `crates/species-relationships/fixtures/legacy/`; not read in runtime |

---

## 9. Test plan

### Domain

- Taxonomic mode produces only `kind = taxonomic` edges; all edges undirected.
- Interaction mode produces only `kind = interaction` edges.
- No response contains both kinds.
- Two-way interaction: A→B and B→A remain distinct; an undirected assertion
  remains undirected.
- Habitat/characteristic revision payload is rejected.
- Revision add/update/retract is idempotent and deterministic.
- `apply_revision` never changes `Species.habitats` or `.characteristics`.
- Missing species/assertion during fold is skipped.
- Cross-kingdom interaction (e.g. animal pollinates plant) is accepted when the
  interaction type permits it. No kingdom-plausibility gate exists (D22).
- Taxonomic kingdom gate does not leak into interaction mode.
- Duplicate active assertion is rejected.
- Self-loop is rejected.
- Invalid or inactive `interaction_type_id` is rejected.
- Update/retract resolve subject/object/type/direction from the assertion;
  a mismatching field is rejected.
- `assertion_id` is required for update/retract and forbidden for add.
- No interaction type is hardcoded in Rust validation; it is looked up from
  PostgreSQL.

### API

- `GET ...?mode=taxonomic` returns taxonomic edges only.
- `GET ...?mode=interaction` returns interaction edges only.
- `mode=both` returns `400 invalid_mode`.
- Missing `mode` defaults to `taxonomic`; no error is returned for a missing
  parameter.
- A taxonomic-only parameter with `mode=interaction` (and vice versa) returns
  `400 invalid_query`.
- `related`/`network`/`weights`/`scoring_version`/`model` are always present;
  `weights` is `null` in interaction mode. `ExplorerResult.weights` becomes
  `Option<ScoreWeights>` and `ExplorerResult` gains `mode`.
- Every interaction edge carries `assertion_id`; no taxonomic edge does.
- Approve revision → next GET includes the new interaction.
- Reject revision → graph unchanged.
- Restart → approved interaction revisions persist because the assertion row
  already exists (no replay fold required).

### PostgreSQL / api-server

- Startup with `DATABASE_URL` creates `interaction_assertions` and
  `relationship_revisions` idempotently, verifies `interaction_types` exists,
  and logs `storage=postgresql` plus the species count.
- `submit` writes a pending row; `list_species` finds it from both subject and
  object sides; `list_queue` filters by status.
- Approve/reject updates the revision row and, on approval, applies the
  assertion in the same transaction.
- A retract revision with no `interaction_type_id` in the payload still stores
  a complete row (copied from the assertion).
- `CHECK ((action = 'add') = (assertion_id IS NULL))` rejects malformed rows.
- Interaction mode issues no `fetch_all_species` call: it queries only the
  center and the assertion counterparties.
- Startup makes no `apply_approved_revisions` call over the species snapshot.
- Restart retains pending, approved, and rejected revisions without reading
  `relationship_revisions.json`.
- Missing or unreachable `DATABASE_URL` aborts startup with a non-zero exit;
  no server starts, no fixture fallback (D26).
- Missing `interaction_types` table aborts startup with a "run Django
  migrations first" error.
- Mid-request PostgreSQL failure returns `503 data_unavailable`; no stale or
  empty fallback data.
- Updating an `InteractionType` row is visible on the next request; there is
  no cache to invalidate.
- Unit tests use `MemoryStore`; integration tests use a test PostgreSQL database.
  The same store contract test suite runs against both variants.
- `ensure_schema` against a database without `interaction_types` aborts with
  the "run Django migrations first" message and does not leave a half-created
  schema (D30).
- Duplicate pending revision for the same pair/type/action is rejected.
- Stale `todo!()` comment in `main.rs` is gone.
- `cargo test -p api-server -j 2`, `cargo clippy -p api-server --no-deps --
  -D warnings`, and `cargo doc -p api-server --no-deps` pass.

### Django

- `test_relationships_client.py`: `mode` is sent; response with mismatched
  `mode` or mixed edge kinds is rejected; error codes map correctly.
- `test_relationships_view.py`: toggle renders taxonomic or interaction panel;
  no response/page contains both layers; query params and HTMX swaps preserve
  `mode`; filters differ by mode; `_relationship_graph` renders when `related`
  is empty but `network.edges` is not.
- `test_interaction_type_admin.py` (new): create/edit/deactivate an
  `InteractionType`; unique `code`; no `ro_iri` field; inactive types are not
  offered in the revision form; the data migration seeds the seven defaults.
- `test_revision_client.py`: new payload is serialized correctly; `add`,
  `update`, and `retract` actions; `interaction_type_id` is sent; owner
  key/header behavior unchanged.
- `test_revision_views.py`: interaction-only form fields; habitat/characteristic
  fields absent; submit success/failure; retract control posts `assertion_id`;
  queue shows subject → object, type, direction, evidence, source; approve/reject
  flow.
- Assert Django has an `InteractionType` model/admin/migration but no
  assertion/revision model; the Axum API is the only writer for edges.
- Assert an edited `InteractionType` label/active flag is visible on the next
  Axum response (no cache).
- Template assertions: interaction graph JSON includes directed edges and
  two-way pairs; taxonomic graph JSON has no arrowheads.
- Manual/Playwright smoke test: toggle does not leave stale edges; two-way
  A→B/B→A edges are distinguishable; graph fit/zoom still works.

---

## 10. Rollout

1. **Phase 0 — Contract:** update planning docs and agree on interaction
   vocabulary, storage location, and legacy revision handling. Freeze the
   Axum request/response and revision payload schemas.
2. **Phase 1 — Rust types/revision:** add domain types; add the interaction
   revision engine with tests (additive: `interaction/` module; the legacy
   revision API stays untouched until Phase 6); keep taxonomic behavior
   unchanged. **Status: done** — `types.rs` interaction types and
   `src/interaction/revision.rs` (+19 tests).
3. **Phase 2 — Rust observed interactions:** add the synthetic interaction
   scenario; build and validate observed interaction edges with provenance;
   keep inference disabled. **Status: done** — `interaction::edges` (+9
   tests) and `interaction::validate` (+7 tests). The curated Borneo seed
   fixture is deferred to Phase 6; fabricated interaction records are not
   committed as demo data.
4. **Phase 3 — Rust taxonomic cleanup:** rename scoring to similarity; keep
   current weights as a documented heuristic; remove interaction claims from
   taxonomic explanations. **Status: done** — behavior-preserving rename plus
   deprecated aliases; crate README/AGENTS updated.
5. **Phase 4 — Rust interaction inference v1:** type-specific rules; ordinal
   confidence; feature flag for inferred edges.
6. **Phase 5 — Django InteractionType vocabulary:** model, admin,
   `0024_*` schema + data migration for the seven defaults; Django admin
   becomes the editing surface. **Status: done** — `InteractionType` model,
   `InteractionTypeAdmin`, `0024_interactiontype.py` (CreateModel + seeded
   defaults + reverse), tests-only fixture, and 7 tests.
7. **Phase 6 — Axum API + PostgreSQL (#67):** `mode` query, typed edge
   responses with `assertion_id`, interaction revision payload, required
   `db_pool`, idempotent Rust-owned schema (including the
   `(action = 'add') = (assertion_id IS NULL)` check), SQL-backed stores,
   immutable species snapshot, startup preflight/logs, deletion of
   `src/state.rs`. JSON only for tests/seed. **Status: done** — `Store`
   (`Postgres`/`Memory`), `PgStore::ensure_schema`, `mode` dispatch,
   interaction revision routes, startup `storage=postgresql` preflight,
   `state.rs` deleted, and a schema-scoped PostgreSQL integration test.
8. **Phase 7 — Django clients/views/forms:** `mode` propagation, interaction
   panel, revision form (`ModelChoiceField` over active types), owner queue;
   update existing tests. **Status: done** — mode-aware clients, interaction
   form/retract form, mode context and filters, interaction edge list, queue
   pair/type display, and four updated test modules (54 tests).
9. **Phase 8 — Django graph/UI:** mode-aware graph, directed/two-way edges,
   evidence tooltips, localization, accessibility. **Status: done** —
   per-type edge colours, curved two-way edges, type legend, ARIA labels,
   Indonesian translations, and four regression tests. Playwright smoke test
   remains manual (no browser runner configured).
10. **Phase 9 — Optional calibration:** offline hierarchical/logistic model,
    versioned coefficients, PR-AUC/Brier/calibration evaluation.

---

## 11. Risks and resolved decisions

| Risk / decision | Mitigation |
|---|---|
| Interaction data is sparse | Seed a small curated Borneo set; show `Unknown`, not `0.0` |
| Taxonomic names differ across sources | Reconcile via COL/GBIF IDs; store original source IDs |
| Legacy revision log changes species traits | Archive it; route trait edits to the catalogue owner |
| Backward compatibility | `mode` defaults to `taxonomic`; response keys `related`/`score`/`network`/`weights`/`scoring_version` are unchanged; new keys are additive (D27) |
| Two-way interaction clutter | Separate directed edges or explicit undirected type; no mixed layer |
| Performance O(n²) | Taxonomic candidate pre-filter by taxonomy; interaction mode queries assertions by species id (indexed), no full-table species scan, no cached derived edges (D18) |
| Sensitive localities | Generalize coordinates for threatened species in API/UI |
| ML scope creep | v1 uses observed edges + ordinal rules; calibrated model is v2; no training step in this plan |
| Django toggle/HTMX state loss | Keep `mode` in query strings and every `hx-get`; test partial swaps |
| Two-way graph overlap | Offset/curve paired directed edges; verify arrow directions in Cytoscape |
| Django/Axum contract drift | Shared fixtures and contract tests on both sides; version the response |
| Large species picker | Autocomplete/search endpoint; avoid full-table `<select>` |
| Legacy revision templates/tests | Remove habitat/characteristic fields and update all revision tests |
| Django error mapping mismatch | Map new Axum error codes explicitly; test each branch |
| Table ownership drift | Django owns `interaction_types`; Rust owns `interaction_assertions`/`relationship_revisions`; document and test each boundary |
| Runtime DB unavailable | Fail fast at startup; no server without PostgreSQL; mid-request failure returns `503` |
| Stale interaction-type data | No cache; query PostgreSQL on each validation/response |
| SQLx compile-time macros need a DB | Use runtime `sqlx::query` so builds/tests do not require PostgreSQL |
| Approval partially applies | Update revision + assertion inside one transaction |
| #66 acceptance mismatch | Document the intentional deviation; test the issue intent (pair revision + both-side visibility) |
| Interaction type edited in Django | Next API request sees it; add integration test; never cache |
| Deactivating a type used by old assertions | Keep historical assertion rows readable; reject only new revisions with inactive types |
| Assertion-id contract drift | `assertion_id` is emitted on every interaction edge; schema check forbids `add` with an id; contract test asserts both |
| Retract payload omits type/action fields | Server resolves them from the assertion and stores them for audit; revisit only if a real audit need appears |
| Stale species snapshot | Documented: species are read at startup. Restart `api-server` after bulk species edits; no per-request reload |
| Orphaned `state.rs` resurfaces | Delete it in Phase 6; CI clippy/build would not catch it because it is not a module |
| Route unit tests need a live DB | `AppState` holds `Arc<Store>`, not `PgPool`; six route test modules switch to the shared `Memory` helper (D29) |
| FK created before Django table | `ensure_schema` checks `interaction_types` first, then creates its own tables (D30) |
| No writer for `disputed` | v1 only reads it; document that no endpoint writes it, so the UI branch cannot silently rot |

### Resolved decisions

1. **InteractionType seed:** Django **data migration** (`0024_*`), seven
   defaults (D24, D28). Fixtures are tests-only.
2. **Default mode:** `taxonomic` (D20).
3. **Borneo vocabulary (v1):** `eats`, `pollinates`, `disperses_seed`,
   `parasitizes`, `hosts` (directed); `mutualist`, `competes_with`
   (undirected) (D28). Adding a type is a Django admin action, not a Rust
   change.
4. **Legacy habitat/characteristic revisions:** archive and reject; no
   profile queue in this plan (D25).
5. **Structured traits:** none available yet. Keep `HashSet<String>` labels;
   defer Gower/patristic formulas to a separate scoring change.
6. **Offline training for v2:** not part of this plan. No Python/R training
   step, no coefficients, `calibration: "none"` (§6.2).

---

## 12. Verification

```bash
cargo fmt --all --check
cargo check --workspace
cargo test --workspace
cargo test -p api-server -j 2
cargo doc --workspace --no-deps
cargo clippy --workspace
cargo clippy -p api-server --no-deps -- -D warnings
cargo doc -p api-server --no-deps
```

Live PostgreSQL check (manual):

```bash
# 0. Start the existing Django local database (do not create a new one).
cd biodiversitas_borneo_production
docker compose -f docker-compose.local.yml up -d postgres

# 1. Create interaction_types and apply Django migrations first.
python manage.py migrate

# 2. Start api-server against the same database, host-local URL.
cd ../kalimantan-bio
DATABASE_URL=postgres://debug:debug@localhost:5432/borneo_biodiversity_portal \
  cargo run -p api-server
# expect: storage=postgresql, species count, interaction_types count, no JSON fallback

# 2b. Schema-scoped persistence test (creates and drops its own schema).
TEST_DATABASE_URL=postgres://debug:debug@localhost:5432/borneo_biodiversity_portal \
  cargo test -p api-server postgres_roundtrip -- --nocapture

# 3. Verify persistence.
# SELECT * FROM interaction_types;          -- 7 seeded defaults
# SELECT * FROM interaction_assertions;
# SELECT * FROM relationship_revisions;    -- assertion_id set for update/retract
# restart api-server and confirm revisions/graph survive without the JSON log

# 4. Negative checks:
#    a) without DATABASE_URL, startup must fail
#    b) drop interaction_types, startup must fail with "run Django migrations first"
#    c) stop postgres mid-run, requests must return 503 data_unavailable
```

```bash
cd biodiversitas_borneo_production
python manage.py check
python manage.py makemigrations --check --dry-run
pytest borneo_biodiversity_portal/apps/repository/tests/test_interaction_type_admin.py \
  borneo_biodiversity_portal/apps/repository/tests/test_relationships_client.py \
  borneo_biodiversity_portal/apps/repository/tests/test_relationships_view.py \
  borneo_biodiversity_portal/apps/repository/tests/test_revision_client.py \
  borneo_biodiversity_portal/apps/repository/tests/test_revision_views.py
```

Plus:

- API integration tests for both modes and revision flow.
- Django tests for `InteractionType` admin, toggle, interaction panel, and
  revision form.
- Manual/Playwright graph check: interaction mode shows directed edges only;
  taxonomic mode shows undirected edges only; no overlay; two-way pairs are
  distinguishable.

---

## 13. Scientific references

- Poelen et al. (2014). Global Biotic Interactions. *Ecological Informatics* 24, 148–159. <https://doi.org/10.1016/j.ecoinf.2014.08.005>
- Poisot et al. (2015). mangal — making ecological network analysis simple. *Ecography* 39, 384–390. <https://doi.org/10.1111/ecog.00976>
- Blanchet et al. (2020). Co-occurrence is not evidence of ecological interactions. *Ecology Letters* 23, 1050–1063. <https://doi.org/10.1111/ele.13525>
- Terry & Lewis (2020). Finding missing links in interaction networks. *Ecology* 101, e03047. <https://doi.org/10.1002/ecy.3047>
- Elmasri et al. (2020). A hierarchical Bayesian model for predicting ecological interactions using scaled evolutionary relationships. *Annals of Applied Statistics* 14, 221–240. <https://doi.org/10.1214/19-AOAS1296>
- Pichler et al. (2020). Machine learning algorithms to infer trait-matching and predict species interactions. *Methods in Ecology and Evolution* 11, 281–293. <https://doi.org/10.1111/2041-210X.13329>
- Caron et al. (2022). Addressing the Eltonian shortfall with trait-based interaction models. *Ecology Letters* 25, 889–899. <https://doi.org/10.1111/ele.13966>
- Caron et al. (2024). Trait-matching models predict pairwise interactions across regions, not food web properties. *Global Ecology and Biogeography* 33, e13807. <https://doi.org/10.1111/geb.13807>
- Blüthgen & Staab (2024). A critical evaluation of network approaches for studying species interactions. *Annual Review of Ecology, Evolution, and Systematics* 55, 65–88. <https://doi.org/10.1146/annurev-ecolsys-102722-021904>
- Strydom et al. (2021). A roadmap towards predicting species interaction networks. *Philosophical Transactions of the Royal Society B* 376, 20210063. <https://doi.org/10.1098/rstb.2021.0063>
- Biton et al. (2025). Inductive link prediction in ecological networks. *Nature Ecology & Evolution* 9, 1214–1223. <https://doi.org/10.1038/s41559-025-02715-6>

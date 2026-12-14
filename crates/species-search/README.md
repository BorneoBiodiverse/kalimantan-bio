# species-search

Module 1 — Intelligent Species Search. Discovers species using natural-language queries and structured biodiversity attributes.

> **Status: implemented (pure functional pipeline + domain enums + external runtime-loaded `config/vocabulary.txt`).**

Public API: `search`, `recommend_related_queries`, `parse_query`, plus domain enums (`IucnStatus`, `CitesAppendix`, `ProtectionStatus`, `SpeciesOrigin`, `Kingdom`, `QueryFilters`).
Data species comes from PostgreSQL (`kalimantanbio_shared::db`) in `api-server` and from in-memory `SpeciesBuilder` in tests (no JSON species database). See the generated rustdoc for details.
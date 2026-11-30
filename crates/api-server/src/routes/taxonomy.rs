//! Module 3 routes — Taxonomy & Classification Explorer.
//!
//! The four planned routes (MASTERPLAN §8.2) compose the three public
//! functions of the `taxonomy` crate: `generate_taxonomy_report`,
//! `calculate_diversity` and `analyze_taxonomic_gap`. Database ids restart at
//! 1 for every rank, while the pipeline expects one id space, so the species
//! snapshot is converted with rank-qualified ids (see [`taxon_key`]).
//!
//! Grouping species into a tree is plain data shaping done here with private
//! helpers, because the taxonomy crate may not export extra functions
//! (planning §17.2).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use kalimantanbio_shared::core::{Species, TaxonomicRank};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use taxonomy::types::{BioDataInput, ExplorationReport, RawSpeciesRecord, RawTaxonRecord, TaxonId};
use taxonomy::{analyze_taxonomic_gap, calculate_diversity, generate_taxonomy_report};

use crate::AppState;

type ApiError = (StatusCode, Json<Value>);

/// All ranks from the highest to the lowest; the position is the tree depth.
const RANKS: [TaxonomicRank; 7] = [
    TaxonomicRank::Kingdom,
    TaxonomicRank::Phylum,
    TaxonomicRank::Class,
    TaxonomicRank::Order,
    TaxonomicRank::Family,
    TaxonomicRank::Genus,
    TaxonomicRank::Species,
];

/// Multiplier that keeps ids of different ranks apart in [`taxon_key`].
const RANK_STRIDE: u64 = 1_000_000_000_000;

/// Query parameters of `GET /api/v1/taxonomy/tree`.
#[derive(Debug, Clone, Deserialize)]
pub struct TreeParams {
    /// Optional taxon name (any rank, case-insensitive); returns only its subtree.
    pub taxon: Option<String>,
    /// Deepest rank to return: `kingdom` … `species` (default `genus`).
    pub max_rank: Option<String>,
}

/// Query parameters of `GET /api/v1/taxonomy/diversity`.
#[derive(Debug, Clone, Deserialize)]
pub struct DiversityParams {
    /// Optional taxon name (any rank, case-insensitive); default is the whole dataset.
    pub taxon: Option<String>,
}

/// Query parameters of `GET /api/v1/taxonomy/gaps`.
#[derive(Debug, Clone, Deserialize)]
pub struct GapParams {
    /// Rank checked for under-representation: `family` or `genus` (default `genus`).
    pub rank: Option<String>,
    /// Highest species count still reported as under-represented (default `1`).
    pub max_species: Option<usize>,
}

/// A node of the nested taxonomic tree.
#[derive(Debug, Serialize)]
struct TreeNode {
    rank: TaxonomicRank,
    id: u64,
    name: String,
    species_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    species_type: Option<String>,
    children: Vec<TreeNode>,
}

fn error(status: StatusCode, code: &str, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(json!({ "status": "error", "code": code, "message": message.into() })),
    )
}

fn snapshot(state: &AppState) -> Result<&Vec<Species>, ApiError> {
    state.species.as_ref().as_ref().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })
}

fn parse_rank(raw: &str) -> Option<TaxonomicRank> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "kingdom" => Some(TaxonomicRank::Kingdom),
        "phylum" | "division" => Some(TaxonomicRank::Phylum),
        "class" => Some(TaxonomicRank::Class),
        "order" => Some(TaxonomicRank::Order),
        "family" => Some(TaxonomicRank::Family),
        "genus" => Some(TaxonomicRank::Genus),
        "species" => Some(TaxonomicRank::Species),
        _ => None,
    }
}

fn invalid_rank(message: &str) -> ApiError {
    error(StatusCode::BAD_REQUEST, "invalid_rank", message)
}

fn blank_taxon() -> ApiError {
    error(
        StatusCode::BAD_REQUEST,
        "invalid_query",
        "taxon must not be empty",
    )
}

fn taxon_not_found(name: &str) -> ApiError {
    error(
        StatusCode::NOT_FOUND,
        "taxon_not_found",
        format!("no species recorded for taxon '{}'", name.trim()),
    )
}

/// The `(id, name)` of the taxon of `rank` that `sp` belongs to.
fn taxon_at(sp: &Species, rank: TaxonomicRank) -> (u64, &str) {
    let t = &sp.taxonomy;
    match rank {
        TaxonomicRank::Kingdom => (t.kingdom_id, &t.kingdom),
        TaxonomicRank::Phylum => (t.phylum_division_id, &t.phylum_division),
        TaxonomicRank::Class => (t.class_id, &t.class),
        TaxonomicRank::Order => (t.order_id, &t.order),
        TaxonomicRank::Family => (t.family_id, &t.family),
        TaxonomicRank::Genus => (t.genus_id, &t.genus),
        TaxonomicRank::Species => (sp.id, &sp.scientific_name),
    }
}

/// Pipeline id that is unique across ranks: `rank * 10^12 + database id`.
fn taxon_key(rank: TaxonomicRank, id: u64) -> TaxonId {
    TaxonId(rank as u64 * RANK_STRIDE + id)
}

/// Database id (within its rank) of a [`taxon_key`].
fn decode_id(key: TaxonId) -> u64 {
    key.0 % RANK_STRIDE
}

fn name_matches(name: &str, query: &str) -> bool {
    name.trim().eq_ignore_ascii_case(query.trim())
}

/// Converts the species snapshot into the pipeline input (taxa + species).
fn build_input(species: &[Species], reference_genera: HashSet<String>) -> BioDataInput {
    let mut taxa: BTreeMap<u64, RawTaxonRecord> = BTreeMap::new();
    let mut raw_species = Vec::with_capacity(species.len());
    for sp in species {
        for (depth, rank) in RANKS[..6].iter().enumerate() {
            let (id, name) = taxon_at(sp, *rank);
            let key = taxon_key(*rank, id);
            taxa.entry(key.0).or_insert_with(|| RawTaxonRecord {
                id: key,
                name: name.to_string(),
                rank: *rank,
                parent_id: (depth > 0)
                    .then(|| taxon_key(RANKS[depth - 1], taxon_at(sp, RANKS[depth - 1]).0)),
            });
        }
        raw_species.push(RawSpeciesRecord {
            id: sp.id,
            scientific_name: sp.scientific_name.clone(),
            genus_id: taxon_key(TaxonomicRank::Genus, sp.taxonomy.genus_id),
            species_type: sp.species_type.clone(),
        });
    }
    BioDataInput {
        raw_taxons: taxa.into_values().collect(),
        raw_species,
        reference_genera,
    }
}

/// Runs the official pipeline; its errors become `500 invalid_dataset`.
fn run_report(input: &BioDataInput) -> Result<ExplorationReport, ApiError> {
    generate_taxonomy_report(input).map_err(|err| {
        eprintln!("[api-server] taxonomy pipeline error: {err:?}");
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invalid_dataset",
            "species data is invalid",
        )
    })
}

fn group_by_rank<'a>(
    members: &[&'a Species],
    rank: TaxonomicRank,
) -> BTreeMap<(String, u64), Vec<&'a Species>> {
    let mut groups: BTreeMap<(String, u64), Vec<&Species>> = BTreeMap::new();
    for sp in members {
        let (id, name) = taxon_at(sp, rank);
        groups.entry((name.to_string(), id)).or_default().push(sp);
    }
    groups
}

fn make_node(
    level: usize,
    id: u64,
    name: String,
    members: &[&Species],
    max_level: usize,
) -> TreeNode {
    let is_leaf = level == RANKS.len() - 1;
    TreeNode {
        rank: RANKS[level],
        id,
        name,
        species_count: members.len(),
        species_type: members
            .first()
            .filter(|_| is_leaf)
            .map(|sp| sp.species_type.clone()),
        children: if level < max_level {
            children_of(members, level + 1, max_level)
        } else {
            Vec::new()
        },
    }
}

fn children_of(members: &[&Species], level: usize, max_level: usize) -> Vec<TreeNode> {
    group_by_rank(members, RANKS[level])
        .into_iter()
        .map(|((name, id), group)| make_node(level, id, name, &group, max_level))
        .collect()
}

/// Whole tree, or the subtrees of every taxon called `taxon` (any rank).
fn build_tree(species: &[Species], taxon: Option<&str>, max_level: usize) -> Vec<TreeNode> {
    let all: Vec<&Species> = species.iter().collect();
    let Some(query) = taxon else {
        return children_of(&all, 0, max_level);
    };
    RANKS
        .iter()
        .enumerate()
        .flat_map(|(level, rank)| {
            group_by_rank(&all, *rank)
                .into_iter()
                .filter(|((name, _), _)| name_matches(name, query))
                .map(|((name, id), group)| make_node(level, id, name, &group, max_level))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Species that belong to any taxon called `taxon` (any rank).
fn species_of_taxon(species: &[Species], taxon: &str) -> Vec<Species> {
    species
        .iter()
        .filter(|sp| {
            RANKS
                .iter()
                .any(|rank| name_matches(taxon_at(sp, *rank).1, taxon))
        })
        .cloned()
        .collect()
}

/// `GET /api/v1/taxonomy/tree`
///
/// Nested taxonomic tree with species counts. With `taxon` it returns only the
/// subtree of that taxon, which is also how a family or genus is explored down
/// to its species (`?taxon=Hominidae&max_rank=species`).
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 data_unavailable`.
/// * `params` - Optional `taxon` name and `max_rank` (default `genus`).
///
/// # Returns
///
/// `200` with `{"status":"success","data":[<node>, ...]}` where a node has
/// `rank`, `id`, `name`, `species_count`, `children` (and `species_type` on
/// species leaves). Errors: `400 invalid_rank` / `invalid_query`,
/// `404 taxon_not_found`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_tree(State(state), Query(params)).await;
/// ```
pub async fn get_tree(
    State(state): State<AppState>,
    Query(params): Query<TreeParams>,
) -> Result<Json<Value>, ApiError> {
    let max_rank = match params.max_rank.as_deref() {
        None => TaxonomicRank::Genus,
        Some(text) => parse_rank(text).ok_or_else(|| {
            invalid_rank("max_rank must be kingdom, phylum, class, order, family, genus or species")
        })?,
    };
    let max_level = RANKS.iter().position(|r| *r == max_rank).unwrap_or(5);
    let taxon = params.taxon.as_deref();
    if taxon.is_some_and(|t| t.trim().is_empty()) {
        return Err(blank_taxon());
    }

    let tree = build_tree(snapshot(&state)?, taxon, max_level);
    match (taxon, tree.is_empty()) {
        (Some(name), true) => Err(taxon_not_found(name)),
        _ => Ok(Json(json!({ "status": "success", "data": tree }))),
    }
}

/// `GET /api/v1/taxonomy/diversity`
///
/// Number of families, genera, species and endemic species of the whole
/// dataset, or of one taxon. Composes `taxonomy::calculate_diversity`.
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 data_unavailable`.
/// * `params` - Optional `taxon` name (any rank, case-insensitive).
///
/// # Returns
///
/// `200` with `{"status":"success","data":<DiversityStats>}`. Errors:
/// `400 invalid_query`, `404 taxon_not_found`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_diversity(State(state), Query(params)).await;
/// ```
pub async fn get_diversity(
    State(state): State<AppState>,
    Query(params): Query<DiversityParams>,
) -> Result<Json<Value>, ApiError> {
    let species = snapshot(&state)?;
    let stats = match params.taxon.as_deref() {
        None => calculate_diversity(species),
        Some(taxon) if taxon.trim().is_empty() => return Err(blank_taxon()),
        Some(taxon) => {
            let subset = species_of_taxon(species, taxon);
            if subset.is_empty() {
                return Err(taxon_not_found(taxon));
            }
            calculate_diversity(&subset)
        }
    };
    Ok(Json(json!({ "status": "success", "data": stats })))
}

/// `GET /api/v1/taxonomy/endemic`
///
/// Genera (and the families containing them) that have endemic species.
/// Composes `taxonomy::generate_taxonomy_report` for the endemic genera and
/// `taxonomy::calculate_diversity` for the per-genus counts. "Endemic" is the
/// species type `Endemic` of the data, which does not say which region it is
/// endemic to.
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 data_unavailable`.
///
/// # Returns
///
/// `200` with `{"status":"success","data":{"endemic_genera":[...],
/// "endemic_families":[...]}}`; errors `500 invalid_dataset` and
/// `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_endemic(State(state)).await;
/// ```
pub async fn get_endemic(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let species = snapshot(&state)?;
    if species.is_empty() {
        return Ok(Json(json!({
            "status": "success",
            "data": { "endemic_genera": [], "endemic_families": [] },
        })));
    }
    let input = build_input(species, HashSet::new());
    let report = run_report(&input)?;
    let taxa: HashMap<TaxonId, &RawTaxonRecord> =
        input.raw_taxons.iter().map(|t| (t.id, t)).collect();

    let mut by_genus: HashMap<u64, Vec<Species>> = HashMap::new();
    for sp in species {
        by_genus
            .entry(sp.taxonomy.genus_id)
            .or_default()
            .push(sp.clone());
    }

    // family id -> (name, endemic genera, endemic species)
    let mut families: BTreeMap<u64, (String, usize, usize)> = BTreeMap::new();
    let mut genera: Vec<(usize, Value)> = Vec::new();
    for genus in &report.endemic_genera {
        let id = decode_id(genus.id);
        let stats = by_genus
            .get(&id)
            .map(|members| calculate_diversity(members))
            .unwrap_or_default();
        let family = genus.parent_id.and_then(|parent| taxa.get(&parent));
        if let Some(family) = family {
            let entry = families
                .entry(decode_id(family.id))
                .or_insert_with(|| (family.name.clone(), 0, 0));
            entry.1 += 1;
            entry.2 += stats.endemic_species_count;
        }
        genera.push((
            stats.endemic_species_count,
            json!({
                "rank": genus.rank,
                "id": id,
                "name": genus.name,
                "family": family.map(|f| json!({ "id": decode_id(f.id), "name": f.name })),
                "species_count": stats.total_species,
                "endemic_species_count": stats.endemic_species_count,
            }),
        ));
    }
    genera.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1["name"].as_str().cmp(&b.1["name"].as_str()))
    });

    let mut family_rows: Vec<(u64, (String, usize, usize))> = families.into_iter().collect();
    family_rows.sort_by(|a, b| b.1 .2.cmp(&a.1 .2).then_with(|| a.1 .0.cmp(&b.1 .0)));
    let endemic_families: Vec<Value> = family_rows
        .into_iter()
        .map(|(id, (name, genera_count, species_count))| {
            json!({
                "rank": TaxonomicRank::Family,
                "id": id,
                "name": name,
                "endemic_genera_count": genera_count,
                "endemic_species_count": species_count,
            })
        })
        .collect();
    let endemic_genera: Vec<Value> = genera.into_iter().map(|(_, row)| row).collect();

    Ok(Json(json!({
        "status": "success",
        "data": { "endemic_genera": endemic_genera, "endemic_families": endemic_families },
    })))
}

/// Reads the reference genus checklist: a JSON array of names at `REFERENCE_GENERA_FILE`.
async fn load_reference_genera() -> Result<HashSet<String>, String> {
    let path = std::env::var("REFERENCE_GENERA_FILE")
        .map_err(|_| "REFERENCE_GENERA_FILE is not set".to_string())?;
    let raw = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| format!("checklist unreadable ({path}): {e}"))?;
    let names: Vec<String> =
        serde_json::from_str(&raw).map_err(|e| format!("checklist invalid ({path}): {e}"))?;
    Ok(names.into_iter().collect())
}

/// Coverage of `reference` by the genera of `species`.
///
/// `missing_taxa` and `coverage_score` come from `taxonomy::analyze_taxonomic_gap`.
fn coverage(species: &[Species], reference: &HashSet<String>) -> Value {
    let ours: HashSet<String> = species
        .iter()
        .map(|sp| sp.taxonomy.genus.trim().to_string())
        .filter(|genus| !genus.is_empty())
        .collect();
    let gap = analyze_taxonomic_gap(&ours, reference);
    let represented: BTreeSet<String> = reference
        .iter()
        .map(|genus| genus.trim().to_string())
        .filter(|genus| ours.contains(genus))
        .collect();
    json!({
        "represented": represented,
        "missing_taxa": gap.missing_taxa,
        "coverage_score": gap.coverage_score,
    })
}

/// Families or genera with at most `max_species` species, fewest first.
fn underrepresented(
    species: &[Species],
    rank: TaxonomicRank,
    max_species: usize,
) -> Result<Vec<Value>, ApiError> {
    if species.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows: Vec<(String, u64, usize)> = if rank == TaxonomicRank::Family {
        // Tahap 3 of the official pipeline already counts species per family.
        let report = run_report(&build_input(species, HashSet::new()))?;
        report
            .richness_rank
            .iter()
            .map(|(taxon, count)| (taxon.name.clone(), decode_id(taxon.id), *count))
            .collect()
    } else {
        let all: Vec<&Species> = species.iter().collect();
        group_by_rank(&all, rank)
            .into_iter()
            .map(|((name, id), members)| (name, id, members.len()))
            .collect()
    };
    rows.retain(|row| row.2 <= max_species);
    rows.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    Ok(rows
        .into_iter()
        .map(|(name, id, count)| {
            json!({ "rank": rank, "id": id, "name": name, "species_count": count })
        })
        .collect())
}

/// `GET /api/v1/taxonomy/gaps`
///
/// Two views of what the data still lacks: `coverage` compares the genera with
/// a reference checklist (`taxonomy::analyze_taxonomic_gap`), and
/// `underrepresented` lists families or genera with few species. `coverage` is
/// `null` until a checklist file is configured in `REFERENCE_GENERA_FILE`; a
/// checklist is a JSON array of genus names. "Few" is relative to this
/// dataset, not to the real number of species in Borneo.
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 data_unavailable`.
/// * `params` - Optional `rank` (`family` or `genus`) and `max_species`.
///
/// # Returns
///
/// `200` with `{"status":"success","data":{"coverage":{...}|null,
/// "coverage_note":..., "underrepresented":[...]}}`. Errors:
/// `400 invalid_rank`, `500 invalid_dataset`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_gaps(State(state), Query(params)).await;
/// ```
pub async fn get_gaps(
    State(state): State<AppState>,
    Query(params): Query<GapParams>,
) -> Result<Json<Value>, ApiError> {
    let rank = match params.rank.as_deref().map(parse_rank) {
        None => TaxonomicRank::Genus,
        Some(Some(r @ (TaxonomicRank::Family | TaxonomicRank::Genus))) => r,
        Some(_) => return Err(invalid_rank("rank must be family or genus")),
    };
    let species = snapshot(&state)?;
    let few = underrepresented(species, rank, params.max_species.unwrap_or(1))?;

    let (coverage, note) = match load_reference_genera().await {
        Ok(reference) => (Some(coverage(species, &reference)), Value::Null),
        Err(reason) => {
            eprintln!("[api-server] reference checklist unavailable: {reason}");
            (
                None,
                json!("reference checklist is not configured or unreadable"),
            )
        }
    };
    Ok(Json(json!({
        "status": "success",
        "data": { "coverage": coverage, "coverage_note": note, "underrepresented": few },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use kalimantanbio_shared::core::Taxonomy;
    use std::sync::Arc;
    use tower::ServiceExt;

    /// Shared fixture: 5 species; families 5 (Hominidae ×2), 8 (Felidae ×2), 15.
    fn fixture_state() -> AppState {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../shared/fixtures/species.json"
        );
        let raw = std::fs::read_to_string(path).expect("fixture must exist");
        let species: Vec<Species> = serde_json::from_str(&raw).expect("fixture must parse");
        AppState {
            species: Arc::new(Ok(species)),
        }
    }

    async fn get_with(state: AppState, uri: &str) -> (StatusCode, Value) {
        let response = build_router(state)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(uri: &str) -> (StatusCode, Value) {
        get_with(fixture_state(), uri).await
    }

    fn names(rows: &Value) -> Vec<&str> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap())
            .collect()
    }

    /// Species whose ids collide across ranks on purpose (as in the real database).
    fn sp(id: u64, name: &str, ty: &str, family: (u64, &str), genus: (u64, &str)) -> Species {
        Species {
            id,
            scientific_name: name.to_string(),
            common_name: String::new(),
            description: String::new(),
            species_type: ty.to_string(),
            iucn: String::new(),
            cites: String::new(),
            p106: String::new(),
            is_verified: false,
            image_url: None,
            taxonomy: Taxonomy {
                kingdom: "Plantae".into(),
                kingdom_id: 1,
                phylum_division: "Tracheophyta".into(),
                phylum_division_id: 1,
                class: "Magnoliopsida".into(),
                class_id: 1,
                order: "Malvales".into(),
                order_id: 1,
                family: family.1.into(),
                family_id: family.0,
                genus: genus.1.into(),
                genus_id: genus.0,
            },
            habitats: HashSet::new(),
            characteristics: HashSet::new(),
            observation_count: 0,
            recorded_individuals_total: 0,
            latest_observation_year: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn colliding() -> Vec<Species> {
        let dip = (1, "Dipterocarpaceae");
        vec![
            sp(1, "Shorea leprosula", "Endemic", dip, (1, "Shorea")),
            sp(2, "Shorea parvifolia", "Native", dip, (1, "Shorea")),
            sp(3, "Hopea dryobalanoides", "Endemic", dip, (2, "Hopea")),
            sp(4, "Litsea firma", "Native", (2, "Lauraceae"), (3, "Litsea")),
        ]
    }

    #[test]
    fn official_pipeline_accepts_ids_that_collide_across_ranks() {
        let input = build_input(&colliding(), HashSet::new());
        let report = generate_taxonomy_report(&input).expect("pipeline must accept the input");
        let genera: BTreeSet<&str> = report
            .endemic_genera
            .iter()
            .map(|g| g.name.as_str())
            .collect();
        assert_eq!(genera, BTreeSet::from(["Hopea", "Shorea"]));
        let (top, count) = &report.richness_rank[0];
        assert_eq!((top.name.as_str(), *count), ("Dipterocarpaceae", 3));
    }

    #[test]
    fn tree_keeps_equal_ids_of_different_ranks_apart() {
        let data = colliding();
        let tree = build_tree(&data, Some("Dipterocarpaceae"), 5);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].species_count, 3);
        let genera: Vec<&str> = tree[0].children.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(genera, vec!["Hopea", "Shorea"]);

        let lauraceae = build_tree(&data, Some("lauraceae"), 5);
        assert_eq!(lauraceae[0].species_count, 1);
    }

    #[test]
    fn coverage_reports_represented_and_missing_genera() {
        let reference: HashSet<String> =
            ["Shorea", "Vatica"].into_iter().map(String::from).collect();
        let report = coverage(&colliding(), &reference);
        assert_eq!(report["represented"], json!(["Shorea"]));
        assert_eq!(report["missing_taxa"], json!(["Vatica"]));
        assert_eq!(report["coverage_score"], json!(0.5));
    }

    #[tokio::test]
    async fn tree_returns_nested_kingdoms() {
        let (status, body) = get("/api/v1/taxonomy/tree").await;
        assert_eq!(status, StatusCode::OK);
        let kingdoms = body["data"].as_array().unwrap();
        assert_eq!(kingdoms.len(), 2);
        let total: u64 = kingdoms
            .iter()
            .map(|k| k["species_count"].as_u64().unwrap())
            .sum();
        assert_eq!(total, 5);
    }

    #[tokio::test]
    async fn tree_of_a_family_reaches_its_species() {
        let (status, body) = get("/api/v1/taxonomy/tree?taxon=hominidae&max_rank=species").await;
        assert_eq!(status, StatusCode::OK);
        let family = &body["data"][0];
        assert_eq!(
            (family["rank"].as_str(), family["species_count"].as_u64()),
            (Some("Family"), Some(2))
        );
        let genus = &family["children"][0];
        assert_eq!(genus["name"], "Pongo");
        assert_eq!(
            names(&genus["children"]),
            vec!["Pongo abelii", "Pongo pygmaeus"]
        );
        assert_eq!(genus["children"][1]["species_type"], "Endemic");
    }

    #[tokio::test]
    async fn tree_rejects_bad_input_and_unknown_taxon() {
        let (status, body) = get("/api/v1/taxonomy/tree?max_rank=tribe").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_rank"))
        );
        let (status, body) = get("/api/v1/taxonomy/tree?taxon=%20").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_query"))
        );
        let (status, body) = get("/api/v1/taxonomy/tree?taxon=Nothing").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("taxon_not_found"))
        );
    }

    #[tokio::test]
    async fn diversity_for_dataset_and_for_taxon() {
        let (_, all) = get("/api/v1/taxonomy/diversity").await;
        assert_eq!(all["data"]["total_species"], 5);
        let (_, family) = get("/api/v1/taxonomy/diversity?taxon=Hominidae").await;
        assert_eq!(family["data"]["total_species"], 2);
        assert_eq!(family["data"]["endemic_species_count"], 1);
        let (_, genus) = get("/api/v1/taxonomy/diversity?taxon=pongo").await;
        assert_eq!(genus["data"]["total_genera"], 1);
        let (status, _) = get("/api/v1/taxonomy/diversity?taxon=Nothing").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn endemic_lists_genera_and_their_families() {
        let (status, body) = get("/api/v1/taxonomy/endemic").await;
        assert_eq!(status, StatusCode::OK);
        let genera = &body["data"]["endemic_genera"];
        assert_eq!(names(genera), vec!["Pongo", "Rafflesia"]);
        assert_eq!(genera[0]["species_count"], 2);
        assert_eq!(genera[0]["endemic_species_count"], 1);
        assert_eq!(genera[0]["family"]["name"], "Hominidae");
        assert_eq!(
            names(&body["data"]["endemic_families"]),
            vec!["Hominidae", "Rafflesiaceae"]
        );
    }

    #[tokio::test]
    async fn gaps_list_underrepresented_taxa_and_hide_coverage_without_checklist() {
        let (status, body) = get("/api/v1/taxonomy/gaps").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["data"]["coverage"].is_null());
        assert!(body["data"]["coverage_note"].is_string());
        assert_eq!(
            names(&body["data"]["underrepresented"]),
            vec!["Neofelis", "Panthera", "Rafflesia"]
        );

        let (_, families) = get("/api/v1/taxonomy/gaps?rank=family").await;
        assert_eq!(
            names(&families["data"]["underrepresented"]),
            vec!["Rafflesiaceae"]
        );
        let (_, wide) = get("/api/v1/taxonomy/gaps?rank=genus&max_species=2").await;
        assert_eq!(names(&wide["data"]["underrepresented"]).len(), 4);
    }

    #[tokio::test]
    async fn gaps_reject_ranks_other_than_family_and_genus() {
        let (status, body) = get("/api/v1/taxonomy/gaps?rank=order").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_rank"))
        );
    }

    #[tokio::test]
    async fn data_source_outage_returns_503() {
        let state = AppState {
            species: Arc::new(Err("database unreachable".to_string())),
        };
        for uri in ["tree", "diversity", "endemic", "gaps"] {
            let (status, body) = get_with(state.clone(), &format!("/api/v1/taxonomy/{uri}")).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(body["code"], "data_unavailable");
        }
    }
}

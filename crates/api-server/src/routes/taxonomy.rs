//! Module 3 routes — Taxonomy & Classification Explorer.
//!
//! Exposes the taxonomy API endpoints by composing the public functions of the
//! `taxonomy` crate: `build_taxonomy_tree`, `explore_taxon`,
//! `calculate_diversity`, `generate_taxonomy_report`, `analyze_taxonomic_gap`,
//! and `find_underrepresented_taxa`. Database ids restart at 1 for every rank,
//! while the taxonomy tree and pipeline expect one id space, so the species
//! snapshot is converted with rank-qualified ids (see [`taxon_key`]) and
//! decoded back to database ids on output.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use kalimantanbio_shared::core::{Observation, Species, TaxonomicRank};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use taxonomy::types::{
    BioDataInput, ExplorationReport, RawSpeciesRecord, RawTaxonRecord, SynonymRecord, Taxon,
    TaxonId, TaxonNode,
};
use taxonomy::{
    analyze_taxonomic_gap, build_taxonomy_tree, calculate_diversity, explore_taxon,
    find_underrepresented_taxa, generate_taxonomy_report, resolve_scientific_name,
    summarize_taxonomic_distribution,
};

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

/// Query parameters of `GET /api/v1/taxonomy/explore`.
#[derive(Debug, Clone, Deserialize)]
pub struct ExploreParams {
    /// Taxon name to explore (any rank from kingdom to genus, case-insensitive).
    pub taxon: String,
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

/// Query parameters of `GET /api/v1/taxonomy/distribution`.
#[derive(Debug, Clone, Deserialize)]
pub struct DistributionParams {
    /// Optional taxon name (any rank, case-insensitive); default is the whole dataset.
    pub taxon: Option<String>,
}

/// Query parameters of `GET /api/v1/taxonomy/synonyms`.
#[derive(Debug, Clone, Deserialize)]
pub struct SynonymParams {
    /// Scientific name (synonym or accepted name) to resolve.
    pub name: String,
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

async fn snapshot(state: &AppState) -> Result<Vec<Species>, ApiError> {
    let guard = state.species.read().await;
    guard.as_ref().as_ref().cloned().map_err(|reason| {
        eprintln!("[api-server] data source unavailable: {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "species data source is temporarily unavailable",
        )
    })
}

fn load_observations() -> Result<Vec<Observation>, ApiError> {
    let default_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../shared/fixtures/observations.json"
    );
    let path = std::env::var("OBSERVATIONS_FIXTURE").unwrap_or_else(|_| default_path.to_string());
    let raw = std::fs::read_to_string(&path).map_err(|reason| {
        eprintln!("[api-server] observation data source unavailable ({path}): {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "observation data source is temporarily unavailable",
        )
    })?;
    serde_json::from_str(&raw).map_err(|reason| {
        eprintln!("[api-server] observation fixture invalid ({path}): {reason}");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "data_unavailable",
            "observation data source is temporarily unavailable",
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

/// Converts the species snapshot into rank-qualified domain `Taxon` nodes and
/// remapped `Species` records so `taxonomy::build_taxonomy_tree` and
/// `taxonomy::explore_taxon` keep colliding database IDs across ranks apart.
fn build_domain_taxons_and_species(species: &[Species]) -> (Vec<Taxon>, Vec<Species>) {
    let mut taxa: BTreeMap<u64, Taxon> = BTreeMap::new();
    let mut remapped = Vec::with_capacity(species.len());
    for sp in species {
        for (depth, rank) in RANKS[..6].iter().enumerate() {
            let (id, name) = taxon_at(sp, *rank);
            let key = taxon_key(*rank, id);
            taxa.entry(key.0).or_insert_with(|| Taxon {
                id: key,
                name: name.to_string(),
                rank: *rank,
                parent_id: (depth > 0)
                    .then(|| taxon_key(RANKS[depth - 1], taxon_at(sp, RANKS[depth - 1]).0)),
            });
        }
        let mut cloned = sp.clone();
        cloned.taxonomy.genus_id = taxon_key(TaxonomicRank::Genus, sp.taxonomy.genus_id).0;
        remapped.push(cloned);
    }
    (taxa.into_values().collect(), remapped)
}

fn rank_level(rank: TaxonomicRank) -> usize {
    RANKS.iter().position(|r| *r == rank).unwrap_or(5)
}

fn species_grouped_by_genus(species: &[Species]) -> HashMap<TaxonId, Vec<&Species>> {
    let mut grouped: HashMap<TaxonId, Vec<&Species>> = HashMap::new();
    for sp in species {
        grouped
            .entry(taxon_key(TaxonomicRank::Genus, sp.taxonomy.genus_id))
            .or_default()
            .push(sp);
    }
    for members in grouped.values_mut() {
        members.sort_by(|a, b| {
            a.scientific_name
                .cmp(&b.scientific_name)
                .then_with(|| a.id.cmp(&b.id))
        });
    }
    grouped
}

fn to_tree_node(
    node: &TaxonNode,
    max_level: usize,
    species_by_genus: &HashMap<TaxonId, Vec<&Species>>,
) -> TreeNode {
    let level = rank_level(node.taxon.rank);
    let children = if level >= max_level {
        Vec::new()
    } else if node.taxon.rank == TaxonomicRank::Genus {
        species_by_genus
            .get(&node.taxon.id)
            .into_iter()
            .flatten()
            .map(|sp| TreeNode {
                rank: TaxonomicRank::Species,
                id: sp.id,
                name: sp.scientific_name.clone(),
                species_count: 1,
                species_type: Some(sp.species_type.clone()),
                children: Vec::new(),
            })
            .collect()
    } else {
        node.children
            .iter()
            .map(|child| to_tree_node(child, max_level, species_by_genus))
            .collect()
    };

    TreeNode {
        rank: node.taxon.rank,
        id: decode_id(node.taxon.id),
        name: node.taxon.name.clone(),
        species_count: node.species_count,
        species_type: None,
        children,
    }
}

fn collect_matching_nodes<'a>(nodes: &'a [TaxonNode], query: &str, out: &mut Vec<&'a TaxonNode>) {
    for node in nodes {
        if name_matches(&node.taxon.name, query) {
            out.push(node);
        }
        collect_matching_nodes(&node.children, query, out);
    }
}

/// Whole tree, or the subtrees of every taxon called `taxon` (any rank).
///
/// Composes `taxonomy::build_taxonomy_tree` for the Kingdom..Genus hierarchy
/// and attaches species leaves when `max_level` reaches `TaxonomicRank::Species`.
fn build_tree(species: &[Species], taxon: Option<&str>, max_level: usize) -> Vec<TreeNode> {
    let (taxons, remapped) = build_domain_taxons_and_species(species);
    let roots = build_taxonomy_tree(&taxons, &remapped);
    let species_by_genus = species_grouped_by_genus(species);

    let Some(query) = taxon else {
        return roots
            .iter()
            .map(|root| to_tree_node(root, max_level, &species_by_genus))
            .collect();
    };

    let mut matched_nodes = Vec::new();
    collect_matching_nodes(&roots, query, &mut matched_nodes);
    let mut results: Vec<TreeNode> = matched_nodes
        .into_iter()
        .map(|node| to_tree_node(node, max_level, &species_by_genus))
        .collect();

    let mut matched_species: Vec<&Species> = species
        .iter()
        .filter(|sp| name_matches(&sp.scientific_name, query))
        .collect();
    matched_species.sort_by(|a, b| {
        a.scientific_name
            .cmp(&b.scientific_name)
            .then_with(|| a.id.cmp(&b.id))
    });
    results.extend(matched_species.into_iter().map(|sp| TreeNode {
        rank: TaxonomicRank::Species,
        id: sp.id,
        name: sp.scientific_name.clone(),
        species_count: 1,
        species_type: Some(sp.species_type.clone()),
        children: Vec::new(),
    }));

    results
}

fn taxon_json(taxon: &Taxon) -> Value {
    json!({
        "id": decode_id(taxon.id),
        "name": taxon.name,
        "rank": taxon.rank,
        "parent_id": taxon.parent_id.map(decode_id),
    })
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

    let species = snapshot(&state).await?;
    let tree = build_tree(&species, taxon, max_level);
    match (taxon, tree.is_empty()) {
        (Some(name), true) => Err(taxon_not_found(name)),
        _ => Ok(Json(json!({ "status": "success", "data": tree }))),
    }
}

/// `GET /api/v1/taxonomy/explore`
///
/// Explores a single taxon (kingdom through genus): returns its metadata,
/// upward lineage to root, direct children, descendant species, and subtree
/// diversity statistics. Composes `taxonomy::explore_taxon`.
///
/// # Arguments
///
/// * `state` - Shared species snapshot; `Err` yields `503 data_unavailable`.
/// * `params` - Required `taxon` name (case-insensitive).
///
/// # Returns
///
/// `200` with `{"status":"success","data":{"taxon":...,"lineage":[...],
/// "children":[...],"species":[...],"diversity":{...}}}`. Errors:
/// `400 invalid_query`, `404 taxon_not_found`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_explore(State(state), Query(params)).await;
/// ```
pub async fn get_explore(
    State(state): State<AppState>,
    Query(params): Query<ExploreParams>,
) -> Result<Json<Value>, ApiError> {
    if params.taxon.trim().is_empty() {
        return Err(blank_taxon());
    }
    let species = snapshot(&state).await?;
    let (taxons, remapped) = build_domain_taxons_and_species(&species);
    let target = taxons
        .iter()
        .find(|taxon| name_matches(&taxon.name, &params.taxon))
        .ok_or_else(|| taxon_not_found(&params.taxon))?;

    let view = explore_taxon(&target.id, &taxons, &remapped)
        .ok_or_else(|| taxon_not_found(&params.taxon))?;

    let decoded_species: Vec<Species> = view
        .species
        .into_iter()
        .map(|mut sp| {
            sp.taxonomy.genus_id = decode_id(TaxonId(sp.taxonomy.genus_id));
            sp
        })
        .collect();

    Ok(Json(json!({
        "status": "success",
        "data": {
            "taxon": taxon_json(&view.taxon),
            "lineage": view.lineage.iter().map(taxon_json).collect::<Vec<_>>(),
            "children": view.children.iter().map(taxon_json).collect::<Vec<_>>(),
            "species": decoded_species,
            "diversity": view.diversity,
        },
    })))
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
    let species = snapshot(&state).await?;
    let stats = match params.taxon.as_deref() {
        None => calculate_diversity(&species),
        Some(taxon) if taxon.trim().is_empty() => return Err(blank_taxon()),
        Some(taxon) => {
            let subset = species_of_taxon(&species, taxon);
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
    let species = snapshot(&state).await?;
    if species.is_empty() {
        return Ok(Json(json!({
            "status": "success",
            "data": { "endemic_genera": [], "endemic_families": [] },
        })));
    }
    let input = build_input(&species, HashSet::new());
    let report = run_report(&input)?;
    let taxa: HashMap<TaxonId, &RawTaxonRecord> =
        input.raw_taxons.iter().map(|t| (t.id, t)).collect();

    let mut by_genus: HashMap<u64, Vec<Species>> = HashMap::new();
    for sp in &species {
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
    let set: HashSet<String> = names
        .into_iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    if set.is_empty() {
        return Err(format!("checklist is empty ({path})"));
    }
    Ok(set)
}

/// Coverage of `reference` by the genera of `species`.
///
/// `missing_taxa` and `coverage_score` come from `taxonomy::analyze_taxonomic_gap`.
/// `represented` uses the same case-insensitive normalization so both lists
/// partition the normalized reference checklist consistently.
fn coverage(species: &[Species], reference: &HashSet<String>) -> Value {
    let ours: HashSet<String> = species
        .iter()
        .map(|sp| sp.taxonomy.genus.trim().to_string())
        .filter(|genus| !genus.is_empty())
        .collect();
    let gap = analyze_taxonomic_gap(&ours, reference);

    let our_keys: HashSet<String> = ours.iter().map(|genus| genus.to_lowercase()).collect();
    let mut ref_names: Vec<&str> = reference
        .iter()
        .map(|genus| genus.trim())
        .filter(|genus| !genus.is_empty())
        .collect();
    ref_names.sort_unstable();
    let mut spelling_of: BTreeMap<String, &str> = BTreeMap::new();
    for name in ref_names {
        spelling_of.entry(name.to_lowercase()).or_insert(name);
    }
    let represented: BTreeSet<String> = spelling_of
        .into_iter()
        .filter(|(key, _)| our_keys.contains(key))
        .map(|(_, name)| name.to_string())
        .collect();

    json!({
        "represented": represented,
        "missing_taxa": gap.missing_taxa,
        "coverage_score": gap.coverage_score,
    })
}

/// Families or genera with at most `max_species` species, fewest first.
///
/// Composes `taxonomy::find_underrepresented_taxa`.
fn underrepresented(species: &[Species], rank: TaxonomicRank, max_species: usize) -> Vec<Value> {
    find_underrepresented_taxa(species, max_species)
        .into_iter()
        .filter(|entry| entry.taxon.rank == rank)
        .map(|entry| {
            json!({
                "rank": entry.taxon.rank,
                "id": entry.taxon.id.0,
                "name": entry.taxon.name,
                "species_count": entry.species_count,
            })
        })
        .collect()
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
    let species = snapshot(&state).await?;
    let few = underrepresented(&species, rank, params.max_species.unwrap_or(1));

    let (coverage, note) = match load_reference_genera().await {
        Ok(reference) => (Some(coverage(&species, &reference)), Value::Null),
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

/// `GET /api/v1/taxonomy/distribution`
///
/// Geographic distribution summary of a selected taxonomic group (or the full
/// dataset) across provinces and regencies. Composes
/// `taxonomy::summarize_taxonomic_distribution`.
///
/// # Arguments
///
/// * `state` - Shared species and observations snapshots; `Err` yields `503 data_unavailable`.
/// * `params` - Optional `taxon` name (any rank, case-insensitive).
///
/// # Returns
///
/// `200` with `{"status":"success","data":<TaxonomicDistribution>}`. Errors:
/// `400 invalid_query`, `404 taxon_not_found`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_distribution(State(state), Query(params)).await;
/// ```
pub async fn get_distribution(
    State(state): State<AppState>,
    Query(params): Query<DistributionParams>,
) -> Result<Json<Value>, ApiError> {
    let species = snapshot(&state).await?;
    let observations = load_observations()?;
    if params.taxon.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(blank_taxon());
    }
    let summary =
        summarize_taxonomic_distribution(params.taxon.as_deref(), &species, &observations);
    if let Some(name) = params.taxon.as_deref() {
        if summary.total_species == 0 {
            return Err(taxon_not_found(name));
        }
    }
    Ok(Json(json!({ "status": "success", "data": summary })))
}

/// Demo synonym mappings used until a production nomenclature source is wired.
fn demo_synonym_records() -> Vec<SynonymRecord> {
    let record = |synonym: &str, accepted: &str, note: &str| SynonymRecord {
        synonym_name: synonym.to_string(),
        accepted_name: accepted.to_string(),
        source_note: Some(note.to_string()),
    };
    vec![
        record(
            "Simia pygmaeus",
            "Pongo pygmaeus",
            "Linnaeus, 1760 (dummy fixture)",
        ),
        record(
            "Simia satyrus",
            "Pongo pygmaeus",
            "Historical synonym (dummy fixture)",
        ),
        record(
            "Pongo pygmaeus abelii",
            "Pongo abelii",
            "Former subspecies rank (dummy fixture)",
        ),
        record(
            "Felis tigris",
            "Panthera tigris",
            "Linnaeus, 1758 (dummy fixture)",
        ),
        record(
            "Neofelis nebulosa diardi",
            "Neofelis diardi",
            "Former subspecies rank (dummy fixture)",
        ),
        record(
            "Rafflesia titan",
            "Rafflesia arnoldii",
            "Historical synonym (dummy fixture)",
        ),
    ]
}

/// `GET /api/v1/taxonomy/synonyms`
///
/// Resolves a scientific name (historical synonym or accepted name) to its
/// currently accepted name, known synonyms, and matching platform species.
/// Composes `taxonomy::resolve_scientific_name` using the configured synonym
/// mapping (dummy fixture until a production nomenclature source is wired).
///
/// # Arguments
///
/// * `state` - Shared species snapshot and synonym mappings.
/// * `params` - Required `name` query parameter.
///
/// # Returns
///
/// `200` with `{"status":"success","data":<NameResolution>,"synonym_source":"dummy"}`.
/// Errors: `400 invalid_query`, `404 name_not_found`, `503 data_unavailable`.
///
/// # Example
///
/// ```rust,ignore
/// let response = get_synonyms(State(state), Query(params)).await;
/// ```
pub async fn get_synonyms(
    State(state): State<AppState>,
    Query(params): Query<SynonymParams>,
) -> Result<Json<Value>, ApiError> {
    if params.name.trim().is_empty() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "name must not be empty",
        ));
    }
    let species = snapshot(&state).await?;
    let synonyms = demo_synonym_records();
    let resolved = resolve_scientific_name(&params.name, &species, &synonyms).ok_or_else(|| {
        error(
            StatusCode::NOT_FOUND,
            "name_not_found",
            format!(
                "no accepted name or synonym recorded for '{}'",
                params.name.trim()
            ),
        )
    })?;
    Ok(Json(json!({
        "status": "success",
        "data": resolved,
        "synonym_source": "dummy",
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
        let species_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../shared/fixtures/species.json"
        );
        let raw_species =
            std::fs::read_to_string(species_path).expect("species fixture must exist");
        let species: Vec<Species> =
            serde_json::from_str(&raw_species).expect("species fixture must parse");
        AppState {
            species: Arc::new(tokio::sync::RwLock::new(Arc::new(Ok(species)))),
            revisions: Arc::new(tokio::sync::RwLock::new(crate::RevisionStore::default())),
            owner_key: None,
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

    #[test]
    fn coverage_matches_represented_case_insensitively() {
        let data = vec![sp(
            1,
            "shorea leprosula",
            "Endemic",
            (1, "Dipterocarpaceae"),
            (1, "shorea"),
        )];
        let reference: HashSet<String> = ["Shorea", "Vatica", "  "]
            .into_iter()
            .map(String::from)
            .collect();
        let report = coverage(&data, &reference);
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
    async fn explore_returns_lineage_children_species_and_diversity() {
        let (status, body) = get("/api/v1/taxonomy/explore?taxon=hominidae").await;
        assert_eq!(status, StatusCode::OK);
        let data = &body["data"];
        assert_eq!(data["taxon"]["name"], "Hominidae");
        assert_eq!(data["taxon"]["id"], 5);
        assert_eq!(
            names(&data["lineage"]),
            vec!["Hominidae", "Primates", "Mammalia", "Chordata", "Animalia"]
        );
        assert_eq!(names(&data["children"]), vec!["Pongo"]);
        assert_eq!(data["species"].as_array().unwrap().len(), 2);
        assert_eq!(data["species"][0]["taxonomy"]["genus_id"], 6);
        assert_eq!(data["diversity"]["total_species"], 2);
        assert_eq!(data["diversity"]["endemic_species_count"], 1);

        let (status, body) = get("/api/v1/taxonomy/explore?taxon=%20").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_query"))
        );
        let (status, body) = get("/api/v1/taxonomy/explore?taxon=Nothing").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("taxon_not_found"))
        );
    }

    #[tokio::test]
    async fn distribution_summarizes_regions_for_dataset_and_taxon() {
        let (status, all) = get("/api/v1/taxonomy/distribution").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(all["data"]["taxon_name"], "All");
        assert_eq!(all["data"]["total_species"], 5);
        assert_eq!(all["data"]["observed_species_count"], 4);
        assert_eq!(all["data"]["regions"].as_array().unwrap().len(), 2);

        let (status, fam) = get("/api/v1/taxonomy/distribution?taxon=Hominidae").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(fam["data"]["total_species"], 2);
        assert_eq!(
            fam["data"]["regions"][0]["province_name"],
            "Kalimantan Tengah"
        );
        assert_eq!(fam["data"]["regions"][0]["observation_count"], 4);

        let (status, body) = get("/api/v1/taxonomy/distribution?taxon=%20").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_query"))
        );
        let (status, body) = get("/api/v1/taxonomy/distribution?taxon=Nothing").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("taxon_not_found"))
        );
    }

    #[tokio::test]
    async fn synonyms_resolve_historical_and_accepted_names() {
        let (status, body) = get("/api/v1/taxonomy/synonyms?name=Simia%20pygmaeus").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["accepted_name"], "Pongo pygmaeus");
        assert_eq!(body["data"]["matched_as_synonym"], true);
        assert_eq!(body["data"]["species"]["id"], 1);
        assert_eq!(body["synonym_source"], "dummy");

        let (status, body) = get("/api/v1/taxonomy/synonyms?name=Panthera%20tigris").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["accepted_name"], "Panthera tigris");
        assert_eq!(body["data"]["matched_as_synonym"], false);
        assert_eq!(body["data"]["synonyms"], json!(["Felis tigris"]));

        let (status, body) = get("/api/v1/taxonomy/synonyms?name=%20").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_query"))
        );
        let (status, body) = get("/api/v1/taxonomy/synonyms?name=Unknown").await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("name_not_found"))
        );
    }

    #[tokio::test]
    async fn data_source_outage_returns_503() {
        let state = AppState {
            species: Arc::new(tokio::sync::RwLock::new(Arc::new(Err(
                "database unreachable".to_string(),
            )))),
            revisions: Arc::new(tokio::sync::RwLock::new(crate::RevisionStore::default())),
            owner_key: None,
        };
        for uri in [
            "tree",
            "explore?taxon=Hominidae",
            "diversity",
            "endemic",
            "gaps",
            "distribution",
            "synonyms?name=Pongo%20pygmaeus",
        ] {
            let (status, body) = get_with(state.clone(), &format!("/api/v1/taxonomy/{uri}")).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(body["code"], "data_unavailable");
        }
    }
}

//! Module 5 routes — Biodiversity Knowledge & Citation Explorer.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use kalimantanbio_shared::core::Species;
use knowledge_citations::types::{
    CitationFormat, KnowledgeQuery, ModuleError, Publication, PublicationQuery, ResearchTopic,
    SourceType,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::AppState;

const DEFAULT_PUBLICATIONS_LIMIT: usize = 50;
const MAX_PUBLICATIONS_LIMIT: usize = 50;
const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 10;

type ApiError = (StatusCode, Json<Value>);

/// Unwrap query parameters, reporting malformed values in the error envelope.
fn accept_params<T>(params: Result<Query<T>, QueryRejection>) -> Result<T, ApiError> {
    params
        .map(|Query(params)| params)
        .map_err(|rejection| map_error(ModuleError::Validation(rejection.body_text())))
}

/// Species known to the catalog, checking the database for `species_id` when
/// the startup snapshot does not hold it.
async fn catalog_with(
    state: &AppState,
    species_id: Option<u64>,
) -> Result<Cow<'_, [Species]>, ApiError> {
    let snapshot = state.species.as_ref().as_deref().unwrap_or_default();
    let missing = species_id.filter(|id| snapshot.iter().all(|species| species.id != *id));
    let Some(id) = missing else {
        return Ok(Cow::Borrowed(snapshot));
    };
    match state.store.species_by_id(id).await {
        Ok(Some(species)) => Ok(Cow::Owned([snapshot, &[species]].concat())),
        Ok(None) => Err(map_error(ModuleError::NotFound(format!(
            "species {id} not found"
        )))),
        Err(error) => {
            eprintln!("[api-server] species lookup failed: {error}");
            Err(map_error(ModuleError::Empty(String::from(
                "species catalog is unavailable",
            ))))
        }
    }
}

/// Load the publication catalog, hiding database details from the client.
async fn load_publications(state: &AppState) -> Result<Vec<Publication>, ApiError> {
    state.store.publications().await.map_err(|error| {
        eprintln!("[api-server] publications unavailable: {error}");
        map_error(ModuleError::Empty(String::from(
            "publication catalog is unavailable",
        )))
    })
}

/// Query parameters for the publications endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct PublicationParams {
    /// Free-text search across titles, abstracts, authors, and venues.
    #[serde(alias = "text")]
    pub q: Option<String>,
    /// Species identifier filter.
    pub species_id: Option<u64>,
    /// Taxon name filter.
    pub taxon_name: Option<String>,
    /// Research topic filter.
    pub topic: Option<String>,
    /// Study location filter.
    pub location: Option<String>,
    /// Earliest publication year.
    pub year_from: Option<u16>,
    /// Latest publication year.
    pub year_to: Option<u16>,
    /// Publication source type.
    pub source_type: Option<String>,
    /// Maximum number of returned publications.
    pub limit: Option<usize>,
}

/// Query parameters for the citations export endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct CitationParams {
    /// Citation format: `apa` or `bibtex`.
    pub format: Option<String>,
    /// Comma-separated publication identifiers. When omitted, the most relevant
    /// publications for the search filters are recommended instead.
    pub publication_ids: Option<String>,
}

/// Map knowledge-module errors to the HTTP response used by these routes.
fn map_error(error: ModuleError) -> (StatusCode, Json<Value>) {
    let (status, code, message) = match error {
        ModuleError::Parse(message) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", message)
        }
        ModuleError::Validation(message) => (StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message),
        ModuleError::Empty(message) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "SERVICE_UNAVAILABLE",
            message,
        ),
        ModuleError::NotFound(message) => (StatusCode::NOT_FOUND, "NOT_FOUND", message),
    };
    (
        status,
        Json(json!({
            "status": "error",
            "error": {
                "code": code,
                "message": message,
                "details": {},
            },
        })),
    )
}

fn parse_topic(topic: String) -> ResearchTopic {
    match topic.to_lowercase().as_str() {
        "taxonomy" => ResearchTopic::Taxonomy,
        "ecology" => ResearchTopic::Ecology,
        "conservation" => ResearchTopic::Conservation,
        "ethnobotany" => ResearchTopic::Ethnobotany,
        "habitat" => ResearchTopic::Habitat,
        "speciesidentification" | "species_identification" | "species identification" => {
            ResearchTopic::SpeciesIdentification
        }
        _ => ResearchTopic::Other(topic),
    }
}

fn utc_timestamp() -> String {
    let unix_seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i128::from(duration.as_secs()),
        Err(error) => {
            let duration = error.duration();
            -i128::from(duration.as_secs()) - i128::from(duration.subsec_nanos() != 0)
        }
    };
    let days = unix_seconds.div_euclid(86_400);
    let seconds_of_day = unix_seconds.rem_euclid(86_400);

    let shifted_days = days + 719_468;
    let era = if shifted_days >= 0 {
        shifted_days
    } else {
        shifted_days - 146_096
    }
    .div_euclid(146_097);
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    let year = year + i128::from(month <= 2);
    let hour = seconds_of_day / 3_600;
    let minute = seconds_of_day % 3_600 / 60;
    let second = seconds_of_day % 60;

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn parse_source_type(source_type: &str) -> Option<SourceType> {
    match source_type.to_lowercase().as_str() {
        "journal_article" | "journalarticle" => Some(SourceType::JournalArticle),
        "conference_paper" | "conferencepaper" => Some(SourceType::ConferencePaper),
        "thesis" => Some(SourceType::Thesis),
        "report" => Some(SourceType::Report),
        "book_chapter" | "bookchapter" => Some(SourceType::BookChapter),
        "dataset" => Some(SourceType::Dataset),
        _ => None,
    }
}

fn format_report(report: &knowledge_citations::types::KnowledgeReport, limit: usize) -> Value {
    let ranked_publications: Vec<Value> = report
        .ranked_publications
        .iter()
        .take(limit)
        .map(|ranked| json!({ "publication": ranked.publication, "score": ranked.score }))
        .collect();
    json!({
        "ranked_publications": ranked_publications,
        "timeline": report.timeline,
        "topic_distribution": report.topic_distribution,
        "location_distribution": report.location_distribution,
        "coverage": report.coverage,
        "coverage_score": report.coverage_score,
        "understudied": report.understudied,
        "graph": report.graph,
    })
}

/// `GET /api/v1/publications`
///
/// Composes `knowledge_citations::explore_knowledge` and returns the report
/// shape consumed by the Django Knowledge Explorer.
///
/// `species_id` is the identifier used by Django. The species snapshot supplies
/// the coverage scope and names; without it publications stay searchable.
pub async fn get_publications(
    State(state): State<AppState>,
    params: Result<Query<PublicationParams>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let params = accept_params(params)?;
    let publications = load_publications(&state).await?;
    let species = catalog_with(&state, params.species_id).await?;
    publications_response(params, &publications, &species)
}

/// Validate the requested result size and cap it at the maximum.
fn parse_limit(limit: Option<usize>, default: usize) -> Result<usize, ApiError> {
    match limit.unwrap_or(default).min(MAX_PUBLICATIONS_LIMIT) {
        0 => Err(map_error(ModuleError::Validation(
            "limit must be greater than zero".to_string(),
        ))),
        limit => Ok(limit),
    }
}

/// Translate the filters shared by both endpoints into a publication query.
fn parse_filters(params: PublicationParams) -> Result<PublicationQuery, ApiError> {
    if let (Some(year_from), Some(year_to)) = (params.year_from, params.year_to) {
        if year_from > year_to {
            return Err(map_error(ModuleError::Validation(
                "year_from cannot be greater than year_to".to_string(),
            )));
        }
    }
    let source_type = match params.source_type.as_deref() {
        Some(value) => Some(parse_source_type(value).ok_or_else(|| {
            map_error(ModuleError::Validation(format!(
                "unsupported source_type: {value}"
            )))
        })?),
        None => None,
    };
    Ok(PublicationQuery {
        text: params
            .q
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        species_id: params.species_id,
        taxon_name: params.taxon_name,
        topic: params.topic.map(parse_topic),
        location: params.location,
        year_from: params.year_from,
        year_to: params.year_to,
        source_type,
    })
}

fn publications_response(
    params: PublicationParams,
    publications: &[Publication],
    species: &[Species],
) -> Result<Json<Value>, ApiError> {
    let limit = parse_limit(params.limit, DEFAULT_PUBLICATIONS_LIMIT)?;
    let filters = parse_filters(params)?;
    let query = KnowledgeQuery {
        text: filters.text,
        species_ids: filters.species_id.into_iter().collect(),
        taxon_name: filters.taxon_name,
        topic: filters.topic,
        location: filters.location,
        year_from: filters.year_from,
        year_to: filters.year_to,
        source_type: filters.source_type,
        coverage_species_ids: species.iter().map(|item| item.id).collect(),
        ..Default::default()
    };
    match knowledge_citations::explore_knowledge(&query, publications) {
        Ok(report) => {
            let report = knowledge_citations::label_report_species(report, species);
            let displayed = report.ranked_publications.len().min(limit);
            let data = format_report(&report, limit);
            Ok(Json(json!({
                "status": "success",
                "data": data,
                "metadata": {
                    "count": displayed,
                    "timestamp": utc_timestamp(),
                },
            })))
        }
        Err(error) => Err(map_error(error)),
    }
}

/// `GET /api/v1/citations`
///
/// Returns APA or BibTeX text inside the success envelope. With
/// `publication_ids` it exports exactly those records; otherwise it composes
/// `knowledge_citations::recommend_citations` with the filters of
/// `/api/v1/publications` and exports the most relevant references.
pub async fn export_citations(
    State(state): State<AppState>,
    params: Result<Query<CitationParams>, QueryRejection>,
    filters: Result<Query<PublicationParams>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let params = accept_params(params)?;
    let filters = accept_params(filters)?;
    let publications = load_publications(&state).await?;
    if params.publication_ids.is_none() {
        catalog_with(&state, filters.species_id).await?;
    }
    citations_response(params, filters, &publications)
}

fn citations_response(
    params: CitationParams,
    filters: PublicationParams,
    all_publications: &[Publication],
) -> Result<Json<Value>, ApiError> {
    let format = match params
        .format
        .as_deref()
        .unwrap_or("apa")
        .to_lowercase()
        .as_str()
    {
        "apa" => CitationFormat::Apa,
        "bibtex" => CitationFormat::Bibtex,
        value => {
            return Err(map_error(ModuleError::Validation(format!(
                "unsupported citation format: {value}"
            ))));
        }
    };
    let publications: Vec<Publication> = if let Some(ref ids_str) = params.publication_ids {
        let requested_ids: HashSet<&str> = ids_str
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .collect();
        if requested_ids.is_empty() {
            return Err(map_error(ModuleError::Validation(
                "publication_ids must include at least one valid identifier".to_string(),
            )));
        }
        let selected = all_publications
            .iter()
            .filter(|publication| requested_ids.contains(publication.id.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return Err(map_error(ModuleError::NotFound(
                "No matching publication IDs were found. Please verify the IDs before exporting citations.".to_string(),
            )));
        }
        selected
    } else {
        let limit = parse_limit(filters.limit, DEFAULT_RECOMMENDATIONS_LIMIT)?;
        let query = parse_filters(filters)?;
        let recommended = knowledge_citations::recommend_citations(all_publications, &query, limit);
        if recommended.is_empty() {
            return Err(map_error(ModuleError::NotFound(
                "No publications match these filters.".to_string(),
            )));
        }
        recommended.into_iter().cloned().collect()
    };
    let citations = knowledge_citations::export_citations(&publications, format);
    Ok(Json(json!({
        "status": "success",
        "data": citations,
        "metadata": {
            "count": publications.len(),
            "timestamp": utc_timestamp(),
        },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::test_support::{fixture_species, test_state};
    use crate::store::{MemoryStore, Store};
    use std::sync::Arc;

    fn fixture() -> Vec<Publication> {
        knowledge_citations::parse_publications(include_str!(
            "../../../knowledge-citations/fixtures/publications.json"
        ))
        .expect("valid publication fixture")
    }

    fn explore(params: PublicationParams) -> Result<Json<Value>, ApiError> {
        publications_response(params, &fixture(), &fixture_species())
    }

    fn no_filters() -> PublicationParams {
        serde_json::from_value(json!({})).expect("all filters are optional")
    }

    fn cite(params: CitationParams) -> Result<Json<Value>, ApiError> {
        citations_response(params, no_filters(), &fixture())
    }

    #[test]
    fn species_identification_underscore_topic_is_accepted() {
        assert_eq!(
            parse_topic(String::from("species_identification")),
            ResearchTopic::SpeciesIdentification
        );
    }

    #[test]
    fn parse_error_maps_to_internal_server_error() {
        let (status, body) = map_error(ModuleError::Parse(String::from("invalid JSON")));

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.0["status"], "error");
        assert_eq!(body.0["error"]["code"], "INTERNAL_ERROR");
        assert_eq!(body.0["error"]["message"], "invalid JSON");
        assert!(body.0["error"]["details"].is_object());
    }

    #[test]
    fn module_errors_use_contract_status_codes_and_envelope() {
        let cases = [
            (
                ModuleError::Validation(String::from("invalid query")),
                StatusCode::BAD_REQUEST,
                "VALIDATION_ERROR",
            ),
            (
                ModuleError::NotFound(String::from("missing record")),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                ModuleError::Empty(String::from("no data")),
                StatusCode::SERVICE_UNAVAILABLE,
                "SERVICE_UNAVAILABLE",
            ),
        ];

        for (error, expected_status, expected_code) in cases {
            let (status, body) = map_error(error);

            assert_eq!(status, expected_status);
            assert_eq!(body.0["status"], "error");
            assert_eq!(body.0["error"]["code"], expected_code);
            assert!(body.0["error"]["message"].is_string());
            assert!(body.0["error"]["details"].is_object());
            assert!(body.0["error"].get("frontend_message").is_none());
        }
    }

    #[test]
    fn publications_returns_django_explorer_report_shape() {
        let result = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: None,
            year_to: None,
            source_type: None,
            limit: Some(50),
        })
        .expect("fixture query succeeds");
        let body = result.0;
        let data = &body["data"];

        assert_eq!(body["status"], "success");
        assert!(data["ranked_publications"].is_array());
        assert!(data["topic_distribution"].is_object());
        assert!(data["topic_distribution"]["Ecology"].is_number());
        assert!(data["location_distribution"].is_object());
        assert!(data["location_distribution"]["gunung palung"].is_number());
        assert!(data["coverage"][0]["entity_name"].is_string());
        assert!(data["understudied"].is_array());
        assert!(data["understudied"][0]["publication_count"].is_number());
        assert!(data["timeline"].is_object());
        assert!(data["graph"]["nodes"].is_array());
        assert!(data["graph"]["edges"].is_array());
        assert!(data["ranked_publications"][0]["score"].is_number());
        assert!(data["ranked_publications"][0]["publication"]["id"].is_string());
        assert_eq!(data.as_object().unwrap().len(), 8);
        assert_eq!(
            body["metadata"]["count"].as_u64(),
            Some(data["ranked_publications"].as_array().unwrap().len() as u64)
        );
        assert!(body["metadata"]["timestamp"]
            .as_str()
            .unwrap()
            .ends_with('Z'));
    }

    #[test]
    fn publications_applies_filters_and_rejects_bad_source_type() {
        let filtered = explore(PublicationParams {
            q: Some("orangutan".to_string()),
            species_id: Some(1),
            taxon_name: None,
            topic: Some("ecology".to_string()),
            location: None,
            year_from: Some(2020),
            year_to: Some(2025),
            source_type: Some("journal_article".to_string()),
            limit: Some(10),
        })
        .expect("valid filters succeed");
        assert_eq!(
            filtered.0["data"]["ranked_publications"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            filtered.0["data"]["ranked_publications"][0]["publication"]["id"],
            "pub-001"
        );

        let invalid = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: None,
            year_to: None,
            source_type: Some("magazine".to_string()),
            limit: None,
        })
        .expect_err("unknown source type is rejected");
        assert_eq!(invalid.0, StatusCode::BAD_REQUEST);
        assert_eq!(invalid.1 .0["error"]["code"], "VALIDATION_ERROR");
        assert!(invalid.1 .0["error"]["details"].is_object());
    }

    #[test]
    fn publications_reject_invalid_year_range_with_validation_error() {
        let result = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: Some(2028),
            year_to: Some(2020),
            source_type: None,
            limit: Some(10),
        })
        .expect_err("year range is rejected");
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert_eq!(result.1 .0["error"]["code"], "VALIDATION_ERROR");
        assert!(result.1 .0["error"]["details"].is_object());
    }

    #[test]
    fn publications_preserves_default_and_clamped_limit_rules() {
        let default_limit = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: None,
            year_to: None,
            source_type: None,
            limit: None,
        })
        .expect("default limit succeeds");
        let over_max_limit = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: None,
            year_to: None,
            source_type: None,
            limit: Some(usize::MAX),
        })
        .expect("over-maximum limit is capped");
        assert_eq!(
            default_limit.0["metadata"]["count"],
            over_max_limit.0["metadata"]["count"]
        );
        assert!(over_max_limit.0["metadata"]["count"].as_u64().unwrap() <= 50);

        let zero_limit = explore(PublicationParams {
            q: None,
            species_id: None,
            taxon_name: None,
            topic: None,
            location: None,
            year_from: None,
            year_to: None,
            source_type: None,
            limit: Some(0),
        })
        .expect_err("zero limit is rejected");
        assert_eq!(zero_limit.0, StatusCode::BAD_REQUEST);
        assert_eq!(zero_limit.1 .0["error"]["code"], "VALIDATION_ERROR");
    }

    #[test]
    fn citation_export_returns_text_in_success_envelope() {
        let result = cite(CitationParams {
            format: Some("apa".to_string()),
            publication_ids: Some("pub-001".to_string()),
        })
        .expect("known publication exports");
        assert_eq!(result.0["status"], "success");
        assert_eq!(result.0["metadata"]["count"], 1);
        assert!(result.0["metadata"]["timestamp"]
            .as_str()
            .unwrap()
            .ends_with('Z'));
        assert!(result.0["data"].is_string());
        assert!(result.0["data"]
            .as_str()
            .unwrap()
            .contains("Population dynamics"));
        assert_eq!(result.0["metadata"].as_object().unwrap().len(), 2);
    }

    #[test]
    fn citation_export_rejects_unknown_format() {
        let result = cite(CitationParams {
            format: Some("ris".to_string()),
            publication_ids: None,
        })
        .expect_err("unknown format is rejected");
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert_eq!(result.1 .0["error"]["code"], "VALIDATION_ERROR");
    }

    #[test]
    fn citation_export_rejects_unknown_publication_id() {
        let result = cite(CitationParams {
            format: Some("apa".to_string()),
            publication_ids: Some("pub-does-not-exist".to_string()),
        })
        .expect_err("unknown publication id is rejected");
        assert_eq!(result.0, StatusCode::NOT_FOUND);
        assert_eq!(result.1 .0["error"]["code"], "NOT_FOUND");
        assert!(result.1 .0["error"]["details"].is_object());
    }

    fn state_with(species: Result<Vec<Species>, String>) -> AppState {
        AppState {
            store: Arc::new(Store::Memory(MemoryStore::with_publications(fixture()))),
            ..test_state(species)
        }
    }

    #[tokio::test]
    async fn handlers_read_publications_from_the_store() {
        let state = state_with(Ok(fixture_species()));
        let params = serde_json::from_value(json!({ "species_id": 4 })).unwrap();
        let body = get_publications(State(state.clone()), Ok(Query(params)))
            .await
            .expect("stored publications load")
            .0;
        assert_eq!(body["metadata"]["count"], 1);
        assert_eq!(
            body["data"]["coverage"][0]["entity_name"],
            "Neofelis diardi"
        );

        let params = serde_json::from_value(json!({ "publication_ids": "pub-002" })).unwrap();
        let body = export_citations(State(state), Ok(Query(params)), Ok(Query(no_filters())))
            .await
            .expect("stored publication exports")
            .0;
        assert!(body["data"].as_str().unwrap().contains("Neofelis"));
    }

    #[tokio::test]
    async fn publications_stay_searchable_without_a_species_snapshot() {
        let params = serde_json::from_value(json!({ "taxon_name": "Pongo" })).unwrap();
        let body = get_publications(
            State(state_with(Err(String::from("offline")))),
            Ok(Query(params)),
        )
        .await
        .expect("publications stay available")
        .0;
        assert!(body["metadata"]["count"].as_u64().unwrap() > 0);
    }

    #[tokio::test]
    async fn empty_catalog_is_reported_as_unavailable() {
        let params = serde_json::from_value(json!({})).unwrap();
        let error = get_publications(State(test_state(Ok(fixture_species()))), Ok(Query(params)))
            .await
            .expect_err("no publications were seeded");
        assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
    }

    /// Send a request through the real router and decode the JSON body.
    async fn request(uri: &str) -> (StatusCode, Value) {
        use tower::ServiceExt;
        let response = crate::build_router(state_with(Ok(fixture_species())))
            .oneshot(
                axum::http::Request::get(uri)
                    .body(axum::body::Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("router responds");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("readable body");
        (status, serde_json::from_slice(&bytes).expect("JSON body"))
    }

    #[tokio::test]
    async fn citations_without_ids_recommend_the_most_relevant_publications() {
        let (status, body) = request("/api/v1/citations?species_id=4&format=bibtex&limit=1").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["metadata"]["count"], 1);
        assert!(body["data"].as_str().unwrap().contains("Neofelis"));

        let (status, body) = request("/api/v1/citations").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["metadata"]["count"], DEFAULT_RECOMMENDATIONS_LIMIT);

        let (status, _) = request("/api/v1/citations?q=zzzz").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_species_is_not_found() {
        for path in ["publications", "citations"] {
            let (status, body) = request(&format!("/api/v1/{path}?species_id=999999")).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["error"]["code"], "NOT_FOUND");
        }
    }

    #[tokio::test]
    async fn malformed_parameters_use_the_error_envelope() {
        for uri in [
            "/api/v1/publications?species_id=abc",
            "/api/v1/publications?year_from=-1",
            "/api/v1/citations?limit=abc",
        ] {
            let (status, body) = request(uri).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert_eq!(body["error"]["code"], "VALIDATION_ERROR");
        }
    }
}

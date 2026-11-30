//! Parsing, validation, normalization, and deduplication of publication records.

use std::collections::HashSet;

use kalimantanbio_shared::text::normalize_text;

use crate::types::{LocationType, ModuleError, Publication, ResearchLocation, ResearchTopic};

/// Parse a JSON or YAML string into a vector of publications.
///
/// Supports an array or a single publication in either format. JSON is tried
/// first, followed by YAML.
///
/// # Arguments
///
/// * `raw` - JSON or YAML string containing publication data.
///
/// # Errors
///
/// Returns [`ModuleError::Parse`] if the input is invalid in both formats.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::parse_publications;
///
/// let json = r#"[{"id":"p1","title":"Forest Study","publication_year":2020,"authors":[],"source_type":"JournalArticle","species_ids":[],"taxon_names":[],"topics":[],"locations":[]}]"#;
/// let publications = parse_publications(json).unwrap();
/// assert_eq!(publications.len(), 1);
/// ```
pub fn parse_publications(raw: &str) -> Result<Vec<Publication>, ModuleError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let json_result = serde_json::from_str::<Vec<Publication>>(trimmed).or_else(|_| {
        serde_json::from_str::<Publication>(trimmed).map(|publication| vec![publication])
    });
    let json_error = match json_result {
        Ok(publications) => return Ok(publications),
        Err(error) => error.to_string(),
    };

    let yaml_result = serde_yaml::from_str::<Vec<Publication>>(trimmed).or_else(|_| {
        serde_yaml::from_str::<Publication>(trimmed).map(|publication| vec![publication])
    });
    yaml_result.map_err(|error| {
        ModuleError::Parse(format!(
            "JSON parse error: {json_error}; YAML parse error: {error}"
        ))
    })
}

pub(crate) fn validate_publication(publication: &Publication) -> Result<(), ModuleError> {
    if publication.id.trim().is_empty() {
        return Err(ModuleError::Validation(String::from(
            "publication ID must not be blank",
        )));
    }
    if publication.title.trim().is_empty() {
        return Err(ModuleError::Validation(format!(
            "publication {} has a blank title",
            publication.id
        )));
    }
    if publication.publication_year == 0 {
        return Err(ModuleError::Validation(format!(
            "publication {} has an invalid year",
            publication.id
        )));
    }
    if publication
        .authors
        .iter()
        .any(|author| author.name.trim().is_empty())
    {
        return Err(ModuleError::Validation(format!(
            "publication {} has an author with a blank name",
            publication.id
        )));
    }
    Ok(())
}

pub(crate) fn normalize_publication(mut publication: Publication) -> Publication {
    publication.id = clean_text(&publication.id);
    publication.title = clean_text(&publication.title);
    publication.abstract_text = clean_optional(publication.abstract_text);
    publication.venue = clean_optional(publication.venue);
    publication.doi = publication.doi.map(|doi| {
        let cleaned = clean_text(&doi).to_lowercase();
        cleaned
            .strip_prefix("https://doi.org/")
            .or_else(|| cleaned.strip_prefix("http://doi.org/"))
            .or_else(|| cleaned.strip_prefix("doi:"))
            .unwrap_or(&cleaned)
            .trim()
            .to_owned()
    });
    publication.url = publication
        .url
        .map(|url| url.trim().to_owned())
        .filter(|url| !url.is_empty());
    for author in &mut publication.authors {
        author.id = clean_optional(author.id.take());
        author.name = clean_text(&author.name);
        author.affiliation = clean_optional(author.affiliation.take());
    }
    publication.taxon_names = deduplicate_strings(
        publication
            .taxon_names
            .into_iter()
            .map(|name| clean_text(&name)),
    );
    publication.species_ids.sort_unstable();
    publication.species_ids.dedup();
    for topic in &mut publication.topics {
        if let ResearchTopic::Other(value) = topic {
            *value = clean_text(value);
        }
    }
    let mut seen_topics = HashSet::new();
    publication
        .topics
        .retain(|topic| seen_topics.insert(normalized_topic(topic)));
    let mut seen_locations = HashSet::new();
    publication.locations = publication
        .locations
        .into_iter()
        .map(normalize_location)
        .filter(|location| seen_locations.insert(location_key(location)))
        .collect();
    publication
}

fn normalize_location(mut location: ResearchLocation) -> ResearchLocation {
    location.name = clean_text(&location.name);
    location.province = clean_optional(location.province);
    location.regency = clean_optional(location.regency);
    if let LocationType::Other(value) = &mut location.location_type {
        *value = clean_text(value);
    }
    location
}

fn deduplicate_strings(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .filter(|value| !value.is_empty() && seen.insert(normalize_text(value)))
        .collect()
}

pub(crate) fn deduplicate_publications(items: &[Publication]) -> Vec<Publication> {
    deduplicate_references(&items.iter().collect::<Vec<_>>())
        .into_iter()
        .cloned()
        .collect()
}

pub(crate) fn deduplicate_references<'a>(items: &[&'a Publication]) -> Vec<&'a Publication> {
    let mut ids = HashSet::new();
    let mut dois = HashSet::new();
    let mut fingerprints = HashSet::new();
    items
        .iter()
        .copied()
        .filter(|publication| {
            let id = normalized_id(publication);
            let doi = publication
                .doi
                .as_deref()
                .map(normalize_text)
                .filter(|value| !value.is_empty());
            let fingerprint = (
                normalize_text(&publication.title),
                publication.publication_year,
            );
            if ids.contains(&id)
                || doi.as_ref().is_some_and(|doi| dois.contains(doi))
                || fingerprints.contains(&fingerprint)
            {
                return false;
            }
            ids.insert(id);
            if let Some(doi) = doi {
                dois.insert(doi);
            }
            fingerprints.insert(fingerprint);
            true
        })
        .collect()
}

pub(crate) fn normalized_id(publication: &Publication) -> String {
    normalize_text(&publication.id)
}

pub(crate) fn topic_label(topic: &ResearchTopic) -> String {
    match topic {
        ResearchTopic::Taxonomy => String::from("Taxonomy"),
        ResearchTopic::Ecology => String::from("Ecology"),
        ResearchTopic::Conservation => String::from("Conservation"),
        ResearchTopic::Ethnobotany => String::from("Ethnobotany"),
        ResearchTopic::Habitat => String::from("Habitat"),
        ResearchTopic::SpeciesIdentification => String::from("Species identification"),
        ResearchTopic::Other(value) => clean_text(value),
    }
}

pub(crate) fn normalized_topic(topic: &ResearchTopic) -> String {
    normalize_text(&topic_label(topic))
}

fn location_key(location: &ResearchLocation) -> String {
    format!(
        "{}|{}|{}|{}",
        normalize_text(&location.name),
        location
            .province
            .as_deref()
            .map(normalize_text)
            .unwrap_or_default(),
        location
            .regency
            .as_deref()
            .map(normalize_text)
            .unwrap_or_default(),
        match &location.location_type {
            LocationType::Province => String::from("province"),
            LocationType::Regency => String::from("regency"),
            LocationType::Forest => String::from("forest"),
            LocationType::ConservationArea => String::from("conservation-area"),
            LocationType::Other(value) => normalize_text(value),
        }
    )
}

pub(crate) fn clean_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| clean_text(&value))
        .filter(|value| !value.is_empty())
}

//! Citation recommendation and APA/BibTeX formatting.

use std::collections::HashMap;

use kalimantanbio_shared::scoring::top_n;

use crate::explorer::{publication_matches, rank_publications};
use crate::ingestion::{clean_text, deduplicate_references, normalize_publication, normalized_id};
use crate::types::{CitationFormat, Publication, PublicationQuery, SourceType};

/// Recommend the most relevant publications for citation.
///
/// All specified query filters are combined with AND semantics. Text and
/// species matches contribute relevance scores; matching publications are
/// then ordered deterministically by score, publication year, citation count,
/// and publication ID.
///
/// # Arguments
///
/// * `items` - The publication dataset.
/// * `query` - The recommendation criteria.
/// * `limit` - Maximum number of recommendations.
///
/// # Returns
///
/// Up to `limit` references ordered by relevance.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::recommend_citations;
/// use knowledge_citations::types::{Publication, PublicationQuery, SourceType};
///
/// let query = PublicationQuery::default();
/// let publication = Publication {
///     id: String::from("pub-1"),
///     title: String::from("Borneo Flora"),
///     abstract_text: None,
///     publication_year: 2021,
///     authors: vec![],
///     venue: None,
///     doi: None,
///     url: None,
///     source_type: SourceType::JournalArticle,
///     species_ids: vec![1],
///     taxon_names: vec![],
///     topics: vec![],
///     locations: vec![],
///     citation_count: None,
/// };
/// let publications = vec![publication];
/// let recommended = recommend_citations(&publications, &query, 5);
/// assert_eq!(recommended.len(), 1);
/// ```
pub fn recommend_citations<'a>(
    items: &'a [Publication],
    query: &PublicationQuery,
    limit: usize,
) -> Vec<&'a Publication> {
    let normalized = items
        .iter()
        .cloned()
        .map(normalize_publication)
        .collect::<Vec<_>>();
    let references = normalized.iter().collect::<Vec<_>>();
    let deduplicated = deduplicate_references(&references);
    let matched = deduplicated
        .into_iter()
        .filter(|publication| publication_matches(publication, query))
        .collect::<Vec<_>>();
    let ranked = rank_publications(&matched, query);
    let ranked = top_n(ranked, limit);
    let normalized_to_original = items
        .iter()
        .map(|publication| (normalized_id(publication), publication))
        .collect::<HashMap<_, _>>();

    ranked
        .into_iter()
        .filter_map(|(publication, _)| normalized_to_original.get(&publication.id).copied())
        .collect()
}

/// Export publications as citations in APA or BibTeX format.
///
/// Missing bibliographic fields are omitted rather than fabricated. Entries
/// are separated by a blank line; an empty input produces an empty string.
///
/// # Arguments
///
/// * `items` - The publications to export.
/// * `format` - Target citation format (APA or BibTeX).
///
/// # Returns
///
/// A citation string for all provided publications.
///
/// # Example
///
/// ```rust
/// use knowledge_citations::export_citations;
/// use knowledge_citations::types::{CitationFormat, Publication, SourceType};
///
/// let publication = Publication {
///     id: String::from("pub-1"),
///     title: String::from("Borneo Flora"),
///     abstract_text: None,
///     publication_year: 2021,
///     authors: vec![],
///     venue: None,
///     doi: None,
///     url: None,
///     source_type: SourceType::JournalArticle,
///     species_ids: vec![1],
///     taxon_names: vec![],
///     topics: vec![],
///     locations: vec![],
///     citation_count: None,
/// };
/// let apa = export_citations(&[publication], CitationFormat::Apa);
/// assert!(apa.contains("Borneo Flora"));
/// ```
pub fn export_citations(items: &[Publication], format: CitationFormat) -> String {
    items
        .iter()
        .map(|publication| match format {
            CitationFormat::Apa => format_apa(publication),
            CitationFormat::Bibtex => format_bibtex(publication),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn format_apa(publication: &Publication) -> String {
    let authors = publication
        .authors
        .iter()
        .map(|author| clean_text(&author.name))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let mut parts = Vec::new();
    if !authors.is_empty() {
        parts.push(authors);
    }
    parts.push(format!("({}).", publication.publication_year));
    parts.push(format!("{}.", clean_text(&publication.title)));
    if let Some(venue) = publication
        .venue
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("{venue}."));
    }
    if let Some(doi) = publication
        .doi
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("https://doi.org/{doi}"));
    }
    if let Some(url) = publication
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(url.to_owned());
    }
    parts.join(" ")
}

fn format_bibtex(publication: &Publication) -> String {
    let entry_type = match &publication.source_type {
        SourceType::JournalArticle => "article",
        SourceType::ConferencePaper => "inproceedings",
        SourceType::Thesis => "phdthesis",
        SourceType::Report => "techreport",
        SourceType::BookChapter => "incollection",
        SourceType::Dataset => "misc",
    };
    let venue_field = match &publication.source_type {
        SourceType::JournalArticle => "journal",
        SourceType::ConferencePaper | SourceType::BookChapter => "booktitle",
        SourceType::Thesis => "school",
        SourceType::Report => "institution",
        SourceType::Dataset => "howpublished",
    };
    let author = publication
        .authors
        .iter()
        .map(|author| escape_bibtex(&clean_text(&author.name)))
        .collect::<Vec<_>>()
        .join(" and ");
    let key_seed = publication
        .authors
        .first()
        .map(|author| author.name.as_str())
        .unwrap_or(&publication.id);
    let author_key = key_seed
        .split_whitespace()
        .last()
        .unwrap_or("publication")
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let id_key = publication
        .id
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>();
    let key = format!(
        "{}{}{}",
        if author_key.is_empty() {
            "publication"
        } else {
            &author_key
        },
        publication.publication_year,
        id_key
    );
    let mut fields = Vec::new();
    if !author.is_empty() {
        fields.push(format!("  author = {{{author}}}"));
    }
    fields.push(format!(
        "  title = {{{}}}",
        escape_bibtex(&clean_text(&publication.title))
    ));
    fields.push(format!("  year = {{{}}}", publication.publication_year));
    if let Some(venue) = publication
        .venue
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty())
    {
        fields.push(format!("  {venue_field} = {{{}}}", escape_bibtex(&venue)));
    }
    if let Some(doi) = publication
        .doi
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty())
    {
        fields.push(format!("  doi = {{{}}}", escape_bibtex(&doi)));
    }
    if let Some(url) = publication
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        fields.push(format!("  url = {{{}}}", escape_bibtex(url)));
    }
    if let Some(abstract_text) = publication
        .abstract_text
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty())
    {
        fields.push(format!(
            "  abstract = {{{}}}",
            escape_bibtex(&abstract_text)
        ));
    }
    format!("@{entry_type}{{{key},\n{}\n}}", fields.join(",\n"))
}

fn escape_bibtex(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\\' => String::from("\\textbackslash{}"),
            '{' => String::from("\\{"),
            '}' => String::from("\\}"),
            '$' => String::from("\\$"),
            '&' => String::from("\\&"),
            '%' => String::from("\\%"),
            '#' => String::from("\\#"),
            '_' => String::from("\\_"),
            '~' => String::from("\\textasciitilde{}"),
            '^' => String::from("\\textasciicircum{}"),
            other => other.to_string(),
        })
        .collect()
}

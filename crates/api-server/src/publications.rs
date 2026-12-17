//! Reads the publication catalog owned by the Django `knowledge` app.

use knowledge_citations::types::Publication;
use sqlx::PgPool;

/// One JSON document per publication, shaped like [`Publication`].
///
/// Django stores blank text as empty strings; they become null here so missing
/// metadata stays missing in citations.
const SELECT_PUBLICATIONS_SQL: &str = r#"
SELECT jsonb_build_object(
    'id', p.id::text,
    'title', p.title,
    'abstract_text', NULLIF(p.abstract_text, ''),
    'publication_year', p.publication_year,
    'venue', NULLIF(p.venue, ''),
    'doi', p.doi,
    'url', NULLIF(p.url, ''),
    'source_type', p.source_type,
    'topics', to_jsonb(p.topics),
    'taxon_names', to_jsonb(p.taxon_names),
    'citation_count', p.citation_count,
    'species_ids', COALESCE((
        SELECT jsonb_agg(ps.species_id ORDER BY ps.species_id)
        FROM publication_species ps
        WHERE ps.publication_id = p.id
    ), '[]'::jsonb),
    'authors', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
            'id', r.id::text,
            'name', r.name,
            'affiliation', NULLIF(pa.affiliation, '')
        ) ORDER BY pa.position, pa.id)
        FROM publication_authors pa
        INNER JOIN researchers r ON r.id = pa.author_id
        WHERE pa.publication_id = p.id
    ), '[]'::jsonb),
    'locations', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
            'name', l.name,
            'province', NULLIF(l.province, ''),
            'regency', NULLIF(l.regency, ''),
            'location_type', CASE l.location_type
                WHEN 'Other' THEN jsonb_build_object('Other', 'Other')
                ELSE to_jsonb(l.location_type)
            END
        ) ORDER BY l.name, l.id)
        FROM publication_locations pl
        INNER JOIN research_locations l ON l.id = pl.researchlocation_id
        WHERE pl.publication_id = p.id
    ), '[]'::jsonb)
)::text
FROM publications p
ORDER BY p.id
"#;

/// Fetch every publication with its authors, locations, and species.
pub(crate) async fn fetch_publications(pool: &PgPool) -> Result<Vec<Publication>, sqlx::Error> {
    let documents = sqlx::query_scalar::<_, String>(SELECT_PUBLICATIONS_SQL)
        .fetch_all(pool)
        .await?;
    documents
        .iter()
        .map(|document| {
            serde_json::from_str(document).map_err(|error| sqlx::Error::Decode(Box::new(error)))
        })
        .collect()
}

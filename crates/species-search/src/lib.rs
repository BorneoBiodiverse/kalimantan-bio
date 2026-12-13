#![warn(missing_docs)]
//! Modul 1 — Intelligent Species Search.
//!
//! Menyediakan pencarian spesies berbasis kueri bahasa alami dan atribut
//! keanekaragaman hayati terstruktur melalui empat tahap pipa murni (*pure*):
//! parsing, filtering, scoring, dan rekomendasi.
//!
//! API publik: [`search`], [`recommend_related_queries`], [`parse_query`], serta
//! enum domain bertipe kuat yang diekspor dari [`types`].

pub(crate) mod filter;
pub mod parser;
pub(crate) mod recommendation;
pub(crate) mod scoring;
pub mod types;
pub(crate) mod vocab;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
pub(crate) mod test_common;

pub use parser::parse_query;
pub use types::{
    CitesAppendix, IucnStatus, Kingdom, ParseEnumError, ProtectionStatus, QueryFilters,
    SpeciesOrigin,
};

use kalimantanbio_shared::{
    core::Species,
    scoring::rank_by_score,
    text::{normalize_text, tokenize},
};

use crate::types::ScoringWeights;

/// Mencari spesies berdasarkan kueri bahasa alami atau kueri terstruktur.
///
/// Alur pipa murni: normalisasi -> tokenisasi -> parsing -> filtering -> scoring -> ranking.
///
/// # Argumen
///
/// * `raw_query` - Teks kueri dari pengguna (mis. `"orangutan kalimantan"` atau `"iucn:CR"`).
/// * `all_species` - Seluruh koleksi spesies yang akan ditelusuri.
///
/// # Nilai Kembalian
///
/// Daftar pasangan `(&Species, f64)` terurut dari skor relevansi tertinggi ke terendah.
///
/// # Contoh
///
/// ```rust,ignore
/// let hasil = search("orangutan kalimantan", &all_species);
/// hasil.iter().for_each(|(spesies, skor)| {
///     println!("{} ({skor})", spesies.scientific_name);
/// });
/// ```
pub fn search<'a>(raw_query: &str, all_species: &'a [Species]) -> Vec<(&'a Species, f64)> {
    let normalized = normalize_text(raw_query);
    let tokens = tokenize(&normalized);
    let filters = parser::extract_filters(&tokens);
    let filtered = filter::filter_species(all_species, &filters);
    let weights = ScoringWeights::default();
    let scored: Vec<(&'a Species, f64)> = filtered
        .into_iter()
        .map(|species| (species, scoring::score_species(species, &filters, &weights)))
        .collect();

    rank_by_score(scored)
}

/// Merekomendasikan kueri pencarian lanjutan yang relevan dengan kueri awal.
///
/// Merangkai pipa rekomendasi internal: ekstrak filter -> saring spesies ->
/// ekstrak atribut dominan -> buat kandidat kueri -> urutkan berdasarkan relevansi.
///
/// # Argumen
///
/// * `raw_query` - Teks kueri awal dari pengguna.
/// * `all_species` - Seluruh koleksi spesies.
///
/// # Nilai Kembalian
///
/// Daftar saran kueri sebagai pasangan `(kueri, skor)` terurut menurun.
///
/// # Contoh
///
/// ```rust,ignore
/// let saran = recommend_related_queries("mamalia", &all_species);
/// ```
pub fn recommend_related_queries(raw_query: &str, all_species: &[Species]) -> Vec<(String, f64)> {
    let normalized = normalize_text(raw_query);
    let tokens = tokenize(&normalized);
    let filters = parser::extract_filters(&tokens);
    let filtered = filter::filter_species(all_species, &filters);
    let common_attr = recommendation::extract_common_attributes(&filtered);
    let candidates = recommendation::generate_candidate_queries(&filters, &common_attr);

    recommendation::rank_related_queries(candidates, &filters)
}

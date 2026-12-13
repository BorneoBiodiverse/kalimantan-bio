//! Tahap 3 — Penilaian Relevansi (*Relevance Scoring*).
//!
//! Mengevaluasi kandidat spesies yang lolos filter dan menghitung skor relevansi
//! komposit menggunakan pembobotan atribut. Seluruh fungsi bersifat murni (*pure*),
//! berbagi pemeriksaan taksonomi & konservasi dari Tahap 2 (`filter`), serta
//! mengevaluasi komponen skor secara *lazy* agar penilai yang tidak aktif tidak dijalankan.

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::scoring::combine_weighted_scores;
use kalimantanbio_shared::text::normalize_text;

use crate::filter::{conservation_checks, is_near_match, taxonomy_checks};
use crate::types::{QueryFilters, ScoringWeights};

/// Skor saat kata kunci cocok sebagai kata utuh pada nama ilmiah/nama umum.
const NAME_WORD_SCORE: f64 = 1.0;
/// Skor saat kata kunci cocok sebagai potongan substring pada nama (mis. `"orang"` di `"orangutan"`).
const NAME_SUBSTRING_SCORE: f64 = 0.8;
/// Skor saat kata kunci cocok lewat toleransi typo pada nama (mis. `"orangutn"`).
const NAME_TYPO_SCORE: f64 = 0.6;
/// Skor saat kata kunci hanya muncul pada paragraf deskripsi.
const DESCRIPTION_SCORE: f64 = 0.4;
/// Skor saat kata kunci cocok lewat toleransi typo pada deskripsi.
const DESCRIPTION_TYPO_SCORE: f64 = 0.2;

/// Memeriksa apakah `word` muncul sebagai satu kata alfanumerik utuh pada `text_lower`.
///
/// # Argumen
///
/// * `text_lower` - Teks ternormalisasi huruf kecil yang diperiksa.
/// * `word` - Kata kunci ternormalisasi yang dicari sebagai kata utuh.
///
/// # Nilai Kembalian
///
/// `true` jika `word` cocok persis dengan salah satu kata utuh pada `text_lower`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(contains_word("pongo pygmaeus", "pongo"));
/// assert!(!contains_word("orangutan", "orang"));
/// ```
fn contains_word(text_lower: &str, word: &str) -> bool {
    text_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == word)
}

/// Memeriksa apakah `word` merupakan typo yang wajar dari salah satu kata di `text_lower`.
///
/// # Argumen
///
/// * `text_lower` - Teks ternormalisasi huruf kecil yang diperiksa.
/// * `word` - Kata kunci ternormalisasi.
///
/// # Nilai Kembalian
///
/// `true` jika ada token alfanumerik yang berada dalam batas jarak edit [`is_near_match`].
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(contains_near_word("orangutan kalimantan", "orangutn"));
/// assert!(!contains_near_word("orangutan kalimantan", "tgr"));
/// ```
fn contains_near_word(text_lower: &str, word: &str) -> bool {
    text_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|candidate| is_near_match(word, candidate))
}

/// Menilai kecocokan satu kata kunci terhadap satu spesies (`0.0`, `0.2`, `0.4`, `0.6`, `0.8`, atau `1.0`).
///
/// Nama berbobot lebih tinggi dari deskripsi, kata utuh mengalahkan substring,
/// dan kecocokan eksak/substring selalu mengalahkan kecocokan typo.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `keyword` - Kata kunci teks bebas mentah.
///
/// # Nilai Kembalian
///
/// Skor pada himpunan `{0.0, 0.2, 0.4, 0.6, 0.8, 1.0}`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(score_keyword(&orangutan, "orangutan"), 1.0);
/// ```
fn score_keyword(species: &Species, keyword: &str) -> f64 {
    let keyword = normalize_text(keyword);
    let names = [
        normalize_text(&species.scientific_name),
        normalize_text(&species.common_name),
    ];
    let description = normalize_text(&species.description);

    if names.iter().any(|name| contains_word(name, &keyword)) {
        NAME_WORD_SCORE
    } else if names.iter().any(|name| name.contains(&keyword)) {
        NAME_SUBSTRING_SCORE
    } else if names.iter().any(|name| contains_near_word(name, &keyword)) {
        NAME_TYPO_SCORE
    } else if description.contains(&keyword) {
        DESCRIPTION_SCORE
    } else if contains_near_word(&description, &keyword) {
        DESCRIPTION_TYPO_SCORE
    } else {
        0.0
    }
}

/// Menghitung rata-rata pemeriksaan `Some` yang terpenuhi (`Some(true)` = `1.0`, `Some(false)` = `0.0`).
///
/// # Argumen
///
/// * `checks` - Irisan hasil pemeriksaan boolean opsional.
///
/// # Nilai Kembalian
///
/// Rasio pemenuhan dalam rentang `0.0..=1.0`, atau `0.0` jika semua elemen `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(fraction_satisfied(&[Some(true), Some(false), None]), 0.5);
/// ```
fn fraction_satisfied(checks: &[Option<bool>]) -> f64 {
    let (satisfied, total) = checks
        .iter()
        .flatten()
        .fold((0u32, 0u32), |(ok, n), &passed| {
            (ok + u32::from(passed), n + 1)
        });

    if total == 0 {
        0.0
    } else {
        f64::from(satisfied) / f64::from(total)
    }
}

/// Menghitung skor relevansi teks spesies terhadap seluruh kata kunci pada `filters`.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri aktif yang memuat kata kunci teks bebas.
///
/// # Nilai Kembalian
///
/// Skor ternormalisasi antara `0.0` dan `1.0` (`0.0` jika tidak ada kata kunci teks bebas).
///
/// # Contoh
///
/// ```rust,ignore
/// let skor = score_text_match(&orangutan, &filters);
/// ```
pub(crate) fn score_text_match(species: &Species, filters: &QueryFilters) -> f64 {
    if filters.free_text.is_empty() {
        return 0.0;
    }

    let total: f64 = filters
        .free_text
        .iter()
        .map(|keyword| score_keyword(species, keyword))
        .sum();

    total / filters.free_text.len() as f64
}

/// Menghitung skor relevansi taksonomi spesies menggunakan [`taxonomy_checks`] bersama.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri aktif yang memuat kriteria taksonomi.
///
/// # Nilai Kembalian
///
/// Skor ternormalisasi antara `0.0` dan `1.0` (`0.0` jika tidak ada filter taksonomi).
///
/// # Contoh
///
/// ```rust,ignore
/// let skor = score_taxonomy_match(&orangutan, &filters);
/// ```
pub(crate) fn score_taxonomy_match(species: &Species, filters: &QueryFilters) -> f64 {
    fraction_satisfied(&taxonomy_checks(species, filters))
}

/// Menghitung skor kesesuaian status konservasi menggunakan [`conservation_checks`] bersama.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri aktif yang memuat kriteria konservasi.
///
/// # Nilai Kembalian
///
/// Skor ternormalisasi antara `0.0` dan `1.0` (`0.0` jika tidak ada filter konservasi).
///
/// # Contoh
///
/// ```rust,ignore
/// let skor = score_conservation_match(&orangutan, &filters);
/// ```
pub(crate) fn score_conservation_match(species: &Species, filters: &QueryFilters) -> f64 {
    fraction_satisfied(&conservation_checks(species, filters))
}

/// Menghitung skor relevansi komposit keseluruhan untuk sebuah spesies.
///
/// Hanya mengevaluasi komponen skor yang aktif secara *lazy*, menormalisasi ulang
/// bobotnya agar berjumlah `1.0`, lalu menggabungkannya lewat
/// [`kalimantanbio_shared::scoring::combine_weighted_scores`].
///
/// # Argumen
///
/// * `species` - Kandidat data spesies yang dinilai.
/// * `filters` - Filter kueri aktif.
/// * `weights` - Konfigurasi bobot relatif tiap komponen penilaian.
///
/// # Nilai Kembalian
///
/// Skor komposit antara `0.0` dan `1.0` (`0.0` untuk kueri kosong, `1.0` untuk
/// kueri yang hanya menggunakan filter terjamin seperti `species_type` atau `is_verified`).
///
/// # Contoh
///
/// ```rust,ignore
/// let skor = score_species(&orangutan, &filters, &ScoringWeights::default());
/// ```
pub(crate) fn score_species(
    species: &Species,
    filters: &QueryFilters,
    weights: &ScoringWeights,
) -> f64 {
    let has_text = !filters.free_text.is_empty();
    let has_taxonomy = taxonomy_checks(species, filters)
        .iter()
        .any(Option::is_some);
    let has_conservation = conservation_checks(species, filters)
        .iter()
        .any(Option::is_some);
    let has_filter_only_criteria = filters.species_type.is_some() || filters.is_verified.is_some();

    let active: Vec<(f64, f64)> = [
        has_text.then(|| (score_text_match(species, filters), weights.text_weight)),
        has_taxonomy.then(|| {
            (
                score_taxonomy_match(species, filters),
                weights.taxonomy_weight,
            )
        }),
        has_conservation.then(|| {
            (
                score_conservation_match(species, filters),
                weights.conservation_weight,
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();

    if active.is_empty() {
        return if has_filter_only_criteria { 1.0 } else { 0.0 };
    }

    let weight_sum: f64 = active.iter().map(|&(_, weight)| weight).sum();
    if weight_sum <= 0.0 {
        return 0.0;
    }

    let normalized: Vec<(f64, f64)> = active
        .iter()
        .map(|&(score, weight)| (score, weight / weight_sum))
        .collect();

    combine_weighted_scores(&normalized).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::orangutan;
    use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

    fn with_text(words: &[&str]) -> QueryFilters {
        QueryFilters {
            free_text: words.iter().map(|w| w.to_string()).collect(),
            ..QueryFilters::default()
        }
    }

    #[test]
    fn text_whole_word_in_name_scores_highest() {
        assert_eq!(
            score_text_match(&orangutan(), &with_text(&["orangutan"])),
            1.0
        );
    }

    #[test]
    fn text_partial_name_beats_description_only() {
        let partial = score_text_match(&orangutan(), &with_text(&["orang"]));
        let description = score_text_match(&orangutan(), &with_text(&["borneo"]));
        assert_eq!(partial, 0.8);
        assert_eq!(description, 0.4);
        assert!(partial > description);
    }

    #[test]
    fn text_is_mean_over_keywords() {
        let score = score_text_match(&orangutan(), &with_text(&["orangutan", "borneo", "xyz"]));
        assert!((score - (1.0 + 0.4 + 0.0) / 3.0).abs() < 1e-12);
    }

    #[test]
    fn text_is_case_insensitive_and_zero_without_keywords() {
        assert_eq!(score_text_match(&orangutan(), &with_text(&["PONGO"])), 1.0);
        assert_eq!(
            score_text_match(&orangutan(), &QueryFilters::default()),
            0.0
        );
        assert_eq!(score_text_match(&orangutan(), &with_text(&["xyz123"])), 0.0);
    }

    #[test]
    fn taxonomy_is_fraction_of_satisfied_constraints() {
        let sp = orangutan();
        let both = QueryFilters {
            kingdom_id: Some(1),
            class_id: Some(3),
            ..Default::default()
        };
        let half = QueryFilters {
            kingdom_id: Some(1),
            class_id: Some(99),
            ..Default::default()
        };
        let none = QueryFilters {
            kingdom_id: Some(2),
            class_id: Some(99),
            ..Default::default()
        };
        assert_eq!(score_taxonomy_match(&sp, &both), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &half), 0.5);
        assert_eq!(score_taxonomy_match(&sp, &none), 0.0);
        assert_eq!(score_taxonomy_match(&sp, &QueryFilters::default()), 0.0);
    }

    #[test]
    fn conservation_is_fraction_with_typed_enums() {
        let sp = orangutan();
        let all = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            cites: Some(CitesAppendix::AppendixI),
            p106: Some(ProtectionStatus::Dilindungi),
            ..Default::default()
        };
        let mixed = QueryFilters {
            iucn: Some(IucnStatus::Cr),
            p106: Some(ProtectionStatus::TidakDilindungi),
            ..Default::default()
        };
        assert_eq!(score_conservation_match(&sp, &all), 1.0);
        assert_eq!(score_conservation_match(&sp, &mixed), 0.5);
        assert_eq!(score_conservation_match(&sp, &QueryFilters::default()), 0.0);
    }

    #[test]
    fn taxonomy_name_constraints_are_scored() {
        let sp = orangutan();
        let by_class = QueryFilters {
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let by_class_lower = QueryFilters {
            class: Some("mammalia".into()),
            ..Default::default()
        };
        let wrong_class = QueryFilters {
            class: Some("Aves".into()),
            ..Default::default()
        };
        let full_chain = QueryFilters {
            kingdom: Some(Kingdom::Animalia),
            class: Some("Mammalia".into()),
            order: Some("Primates".into()),
            family: Some("Hominidae".into()),
            genus: Some("Pongo".into()),
            ..Default::default()
        };
        let half_chain = QueryFilters {
            kingdom: Some(Kingdom::Animalia),
            genus: Some("Panthera".into()),
            ..Default::default()
        };

        assert_eq!(score_taxonomy_match(&sp, &by_class), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &by_class_lower), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &wrong_class), 0.0);
        assert_eq!(score_taxonomy_match(&sp, &full_chain), 1.0);
        assert_eq!(score_taxonomy_match(&sp, &half_chain), 0.5);
    }

    #[test]
    fn taxonomy_only_query_scores_one_instead_of_zero() {
        let sp = orangutan();
        let filters = QueryFilters {
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let score = score_species(&sp, &filters, &ScoringWeights::default());
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn filter_only_query_scores_one_and_empty_query_stays_zero() {
        let sp = orangutan();
        let by_type = QueryFilters {
            species_type: Some(SpeciesOrigin::Endemic),
            ..Default::default()
        };
        let by_verification = QueryFilters {
            is_verified: Some(true),
            ..Default::default()
        };

        assert_eq!(
            score_species(&sp, &by_type, &ScoringWeights::default()),
            1.0
        );
        assert_eq!(
            score_species(&sp, &by_verification, &ScoringWeights::default()),
            1.0
        );
        assert_eq!(
            score_species(&sp, &QueryFilters::default(), &ScoringWeights::default()),
            0.0
        );
    }

    #[test]
    fn text_and_taxonomy_name_are_combined_with_renormalized_weights() {
        let filters = QueryFilters {
            free_text: vec!["orangutan".into()],
            class: Some("Mammalia".into()),
            ..Default::default()
        };
        let score = score_species(&orangutan(), &filters, &ScoringWeights::default());
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn species_perfect_match_scores_one_even_with_few_criteria() {
        let score = score_species(
            &orangutan(),
            &with_text(&["orangutan"]),
            &ScoringWeights::default(),
        );
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn species_combines_components_with_renormalized_weights() {
        let filters = QueryFilters {
            free_text: vec!["borneo".into()],
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };
        let expected = 0.4 * (0.5 / 0.7) + 1.0 * (0.2 / 0.7);
        let score = score_species(&orangutan(), &filters, &ScoringWeights::default());
        assert!((score - expected).abs() < 1e-12);
    }

    #[test]
    fn species_empty_query_scores_zero_and_stays_in_range() {
        assert_eq!(
            score_species(
                &orangutan(),
                &QueryFilters::default(),
                &ScoringWeights::default()
            ),
            0.0
        );
        let full = QueryFilters {
            free_text: vec!["pongo".into()],
            kingdom_id: Some(1),
            class_id: Some(3),
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };
        let score = score_species(&orangutan(), &full, &ScoringWeights::default());
        assert!((0.0..=1.0).contains(&score));
    }
}

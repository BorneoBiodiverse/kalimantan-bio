//! Tahap 2 — Penyaringan Multi-Atribut (*Multi-Attribute Filtering*).
//!
//! Mengevaluasi kandidat spesies terhadap [`QueryFilters`] menggunakan predikat
//! murni yang terkomposisi, array pemeriksaan bersama, dan toleransi typo Levenshtein.

use std::convert::identity;
use std::iter::once;
use std::str::FromStr;

use kalimantanbio_shared::core::Species;
use kalimantanbio_shared::text::normalize_text;

use crate::types::QueryFilters;

/// Membandingkan dua teks secara aman untuk Unicode setelah normalisasi huruf kecil dan spasi.
///
/// Menggunakan [`kalimantanbio_shared::text::normalize_text`] di kedua sisi sehingga karakter
/// non-ASCII diperlakukan konsisten (berbeda dengan `eq_ignore_ascii_case`).
///
/// # Argumen
///
/// * `a` - Irisan teks pertama.
/// * `b` - Irisan teks kedua.
///
/// # Nilai Kembalian
///
/// `true` jika kedua teks menghasilkan bentuk ternormalisasi yang sama.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(eq_text("  Mammalia ", "mammalia"));
/// assert!(eq_text("Café", "café"));
/// ```
pub(crate) fn eq_text(a: &str, b: &str) -> bool {
    normalize_text(a) == normalize_text(b)
}

/// Mengevaluasi filter enum opsional terhadap kolom string mentah pada [`Species`].
///
/// # Argumen
///
/// * `filter` - Kriteria enum domain opsional dari [`QueryFilters`].
/// * `raw` - Nilai string mentah dari kolom [`Species`].
///
/// # Nilai Kembalian
///
/// `None` jika `filter` kosong, `Some(true)` jika `raw` ter-parse ke varian yang sama,
/// atau `Some(false)` jika tidak cocok.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(eq_enum(Some(IucnStatus::Cr), "CR"), Some(true));
/// assert_eq!(eq_enum(Some(ProtectionStatus::TidakDilindungi), "Bebas"), Some(true));
/// ```
fn eq_enum<T: FromStr + PartialEq>(filter: Option<T>, raw: &str) -> Option<bool> {
    filter.map(|wanted| {
        raw.trim()
            .parse::<T>()
            .ok()
            .is_some_and(|actual| actual == wanted)
    })
}

/// Mengevaluasi filter string opsional (himpunan terbuka) terhadap kolom [`Species`].
///
/// # Argumen
///
/// * `filter` - Irisan teks filter opsional.
/// * `raw` - Teks mentah pada field [`Species`].
///
/// # Nilai Kembalian
///
/// `None` jika `filter` kosong, atau `Some(eq_text(wanted, raw))`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(eq_opt_text(Some("primates"), "Primates"), Some(true));
/// ```
fn eq_opt_text(filter: Option<&str>, raw: &str) -> Option<bool> {
    filter.map(|wanted| eq_text(wanted, raw))
}

/// Mengevaluasi seluruh kriteria taksonomi pada [`QueryFilters`] terhadap `species`.
///
/// Dipakai bersama oleh Tahap 2 (`filter`) dan Tahap 3 (`scoring`) agar aturan
/// pencocokan taksonomi berada di satu tempat.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// Array 7 hasil pemeriksaan opsional untuk `kingdom_id`, `class_id`, `kingdom`,
/// `class`, `order`, `family`, dan `genus`.
///
/// # Contoh
///
/// ```rust,ignore
/// let checks = taxonomy_checks(&species, &filters);
/// assert!(checks.into_iter().flatten().all(std::convert::identity));
/// ```
pub(crate) fn taxonomy_checks(species: &Species, filters: &QueryFilters) -> [Option<bool>; 7] {
    [
        filters
            .kingdom_id
            .map(|id| species.taxonomy.kingdom_id == id),
        filters.class_id.map(|id| species.taxonomy.class_id == id),
        eq_enum(filters.kingdom, &species.taxonomy.kingdom),
        eq_opt_text(filters.class.as_deref(), &species.taxonomy.class),
        eq_opt_text(filters.order.as_deref(), &species.taxonomy.order),
        eq_opt_text(filters.family.as_deref(), &species.taxonomy.family),
        eq_opt_text(filters.genus.as_deref(), &species.taxonomy.genus),
    ]
}

/// Mengevaluasi kriteria konservasi (IUCN, CITES, dan P.106) pada [`QueryFilters`] terhadap `species`.
///
/// Dipakai bersama oleh Tahap 2 (`filter`) dan Tahap 3 (`scoring`).
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// Array 3 hasil pemeriksaan opsional untuk `iucn`, `cites`, dan `p106`.
///
/// # Contoh
///
/// ```rust,ignore
/// let checks = conservation_checks(&species, &filters);
/// assert_eq!(checks[0], Some(true));
/// ```
pub(crate) fn conservation_checks(species: &Species, filters: &QueryFilters) -> [Option<bool>; 3] {
    [
        eq_enum(filters.iucn, &species.iucn),
        eq_enum(filters.cites, &species.cites),
        eq_enum(filters.p106, &species.p106),
    ]
}

/// Memeriksa apakah spesies cocok dengan kata kunci teks bebas (termasuk toleransi typo).
///
/// Mengembalikan `true` jika seluruh kata kunci ditemukan pada nama ilmiah, nama umum,
/// atau deskripsi spesies secara eksak/substring, atau masih dalam batas jarak edit
/// Levenshtein ([`is_near_match`]).
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `true` jika setiap kata kunci teks bebas cocok, sebaliknya `false`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(matches_free_text(&orangutan, &filters));
/// ```
pub(crate) fn matches_free_text(species: &Species, filters: &QueryFilters) -> bool {
    let haystack = normalize_text(&format!(
        "{} {} {}",
        species.scientific_name, species.common_name, species.description
    ));
    filters.free_text.iter().all(|kw| {
        let keyword = normalize_text(kw);
        haystack.contains(&keyword)
            || haystack
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| is_near_match(&keyword, word))
    })
}

/// Memeriksa apakah spesies memenuhi seluruh filter klasifikasi taksonomi yang aktif.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `true` jika semua pemeriksaan taksonomi yang diisi bernilai cocok.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(matches_taxonomy(&orangutan, &filters));
/// ```
pub(crate) fn matches_taxonomy(species: &Species, filters: &QueryFilters) -> bool {
    taxonomy_checks(species, filters)
        .into_iter()
        .flatten()
        .all(identity)
}

/// Memeriksa apakah spesies memenuhi seluruh filter status konservasi yang aktif.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `true` jika semua pemeriksaan konservasi (IUCN/CITES/P.106) yang diisi bernilai cocok.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(matches_conservation(&orangutan, &filters));
/// ```
pub(crate) fn matches_conservation(species: &Species, filters: &QueryFilters) -> bool {
    conservation_checks(species, filters)
        .into_iter()
        .flatten()
        .all(identity)
}

/// Memeriksa apakah spesies cocok dengan filter asal geografis (mis. `SpeciesOrigin::Endemic`).
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `true` jika filter asal spesies tidak diisi atau cocok dengan `species.species_type`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(matches_species_type(&orangutan, &filters));
/// ```
pub(crate) fn matches_species_type(species: &Species, filters: &QueryFilters) -> bool {
    eq_enum(filters.species_type, &species.species_type).unwrap_or(true)
}

/// Memeriksa apakah spesies cocok dengan filter status verifikasi data.
///
/// # Argumen
///
/// * `species` - Kandidat data spesies.
/// * `filters` - Filter kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `true` jika `is_verified` bernilai `None` atau sama dengan `species.is_verified`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(matches_verified(&orangutan, &filters));
/// ```
pub(crate) fn matches_verified(species: &Species, filters: &QueryFilters) -> bool {
    filters
        .is_verified
        .is_none_or(|expected| species.is_verified == expected)
}

/// Daftar predikat murni yang dikomposisikan menjadi satu lintasan penyaringan.
const PREDICATES: [fn(&Species, &QueryFilters) -> bool; 5] = [
    matches_free_text,
    matches_taxonomy,
    matches_conservation,
    matches_species_type,
    matches_verified,
];

/// Menyaring koleksi spesies dalam satu lintasan (*single pass*) menggunakan komposisi predikat.
///
/// Mengembalikan referensi pinjaman (`&'a Species`, *zero-copy*) tanpa menduplikasi data spesies.
///
/// # Argumen
///
/// * `species_list` - Irisan seluruh data spesies yang akan disaring.
/// * `filters` - Kriteria kueri hasil parsing.
///
/// # Nilai Kembalian
///
/// `Vec<&'a Species>` berisi spesies yang lolos seluruh predikat pada [`PREDICATES`].
///
/// # Contoh
///
/// ```rust,ignore
/// let cocok = filter_species(&dataset, &filters);
/// ```
pub(crate) fn filter_species<'a>(
    species_list: &'a [Species],
    filters: &QueryFilters,
) -> Vec<&'a Species> {
    species_list
        .iter()
        .filter(|species| {
            PREDICATES
                .iter()
                .all(|predicate| predicate(species, filters))
        })
        .collect()
}

/// Menentukan batas maksimum jarak edit Levenshtein berdasarkan panjang kata kandidat.
///
/// # Argumen
///
/// * `word` - Kata kandidat (sudah dinormalisasi huruf kecil).
///
/// # Nilai Kembalian
///
/// `0` untuk kata `< 4` huruf, `1` untuk `4–6` huruf, dan `2` untuk kata `> 6` huruf.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(max_edits("tgr"), 0);
/// assert_eq!(max_edits("tiger"), 1);
/// assert_eq!(max_edits("orangutan"), 2);
/// ```
pub(crate) fn max_edits(word: &str) -> usize {
    match word.chars().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// Menghitung satu baris baru pada tabel DP Levenshtein dari baris sebelumnya.
///
/// # Argumen
///
/// * `previous` - Baris DP sebelumnya (`previous[0] == row_index`).
/// * `current` - Karakter dari string sumber yang sedang diproses.
/// * `candidate` - Daftar karakter dari string target.
/// * `row_index` - Indeks baris berbasis nol yang sedang dibentuk.
///
/// # Nilai Kembalian
///
/// Baris DP baru dengan panjang `candidate.len() + 1`.
///
/// # Contoh
///
/// ```rust,ignore
/// let row = next_row(&[0, 1, 2], 'a', &['b', 'c'], 0);
/// assert_eq!(row, vec![1, 1, 2]);
/// ```
fn next_row(previous: &[usize], current: char, candidate: &[char], row_index: usize) -> Vec<usize> {
    let cells = candidate
        .iter()
        .zip(previous.iter().zip(previous.iter().skip(1)))
        .scan(
            (row_index + 1, previous[0]),
            |(left, diagonal), (ch, (diag, up))| {
                let substitution = diag + usize::from(current != *ch);
                let value = substitution.min(*left + 1).min(up + 1);
                *left = value;
                *diagonal = *up;
                Some(value)
            },
        );

    once(row_index + 1).chain(cells).collect()
}

/// Menghitung jarak edit Levenshtein antara dua string secara murni via `fold`.
///
/// # Argumen
///
/// * `a` - String sumber.
/// * `b` - String target.
///
/// # Nilai Kembalian
///
/// Jumlah minimum penyisipan, penghapusan, atau penggantian karakter untuk mengubah `a` menjadi `b`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(levenshtein("orangutn", "orangutan"), 1);
/// assert_eq!(levenshtein("", "abc"), 3);
/// ```
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let candidate: Vec<char> = b.chars().collect();
    let initial: Vec<usize> = (0..=candidate.len()).collect();

    a.chars()
        .enumerate()
        .fold(initial, |previous, (index, ch)| {
            next_row(&previous, ch, &candidate, index)
        })
        .last()
        .copied()
        .unwrap_or(0)
}

/// Memeriksa apakah `input` merupakan salah ketik (*typo*) yang wajar dari `candidate`.
///
/// Mensyaratkan panjang minimal 4 huruf, karakter pertama sama, selisih panjang
/// tidak melebihi batas, dan jarak Levenshtein berada dalam [`max_edits`].
///
/// # Argumen
///
/// * `input` - Kata kunci pengguna yang sudah dinormalisasi.
/// * `candidate` - Kata ternormalisasi dari teks spesies.
///
/// # Nilai Kembalian
///
/// `true` jika `input` lolos seluruh syarat toleransi typo terhadap `candidate`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert!(is_near_match("orangutn", "orangutan"));
/// assert!(!is_near_match("tgr", "tiger"));
/// assert!(!is_near_match("xangutan", "orangutan"));
/// ```
pub(crate) fn is_near_match(input: &str, candidate: &str) -> bool {
    let input = input.trim();
    let candidate = candidate.trim();
    let limit = max_edits(candidate);

    if limit == 0 || input.chars().count() < 4 {
        return false;
    }
    if input.chars().next() != candidate.chars().next() {
        return false;
    }
    if input.chars().count().abs_diff(candidate.chars().count()) > limit {
        return false;
    }

    levenshtein(input, candidate) <= limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_common::{orangutan, rafflesia, SpeciesBuilder};
    use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

    #[test]
    fn levenshtein_handles_classic_cases() {
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("orangutn", "orangutan"), 1);
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("abc", ""), 3);
        assert_eq!(levenshtein("", ""), 0);
        assert_eq!(levenshtein("sama", "sama"), 0);
    }

    #[test]
    fn edit_limits_follow_word_length() {
        assert_eq!(max_edits("tgr"), 0);
        assert_eq!(max_edits("tiger"), 1);
        assert_eq!(max_edits("orangutan"), 2);
    }

    #[test]
    fn near_match_accepts_common_misspellings() {
        assert!(is_near_match("orangutn", "orangutan"));
        assert!(is_near_match("tigr", "tiger"));
        assert!(is_near_match("bekantn", "bekantan"));
        assert!(is_near_match("  orangutn  ", "orangutan"));
    }

    #[test]
    fn near_match_rejects_short_tokens_and_other_first_letters() {
        assert!(!is_near_match("tgr", "tiger"));
        assert!(!is_near_match("xangutan", "orangutan"));
        assert!(!is_near_match("orang", "orangutan"));
        assert!(!is_near_match("badak", "bekantan"));
    }

    #[test]
    fn eq_text_handles_unicode_and_whitespace() {
        assert!(eq_text("  Mammalia ", "mammalia"));
        assert!(eq_text("Café", "café"));
        assert!(!eq_text("Animalia", "Plantae"));
    }

    #[test]
    fn matches_db_bebas_value_against_tidak_dilindungi_filter() {
        let plant = SpeciesBuilder::new(10, "Shorea leprosula")
            .p106("Bebas")
            .cites("Not Listed")
            .species_type("Invasive")
            .build();
        let filters = QueryFilters {
            p106: Some(ProtectionStatus::TidakDilindungi),
            cites: Some(CitesAppendix::NotListed),
            species_type: Some(SpeciesOrigin::Invasive),
            ..Default::default()
        };

        assert!(matches_conservation(&plant, &filters));
        assert!(matches_species_type(&plant, &filters));
    }

    #[test]
    fn filter_species_matches_kingdom_and_iucn_enums() {
        let data = [orangutan(), rafflesia()];
        let filters = QueryFilters {
            kingdom: Some(Kingdom::Plantae),
            iucn: Some(IucnStatus::Cr),
            ..Default::default()
        };

        let matched = filter_species(&data, &filters);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].scientific_name, "Rafflesia arnoldii");
    }
}

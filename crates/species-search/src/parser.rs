//! Tahap 1 — Parsing Kueri dan Ekstraksi Filter.
//!
//! Mengubah token pencarian mentah langsung menjadi struct [`QueryFilters`]
//! menggunakan transformasi fungsional murni, monoid fold (`merge_filters`),
//! dan kamus eksternal statis yang dimuat sekali dari `config/vocabulary.txt`.
//!
//! Kontrak prefix `key:value` (`iucn:`, `status:`, `p106:`, `protection:`,
//! `perlindungan:`, `type:`, `species_type:`, `origin:`, `tipe:`, `asal:`,
//! `cites:`, `kingdom_id:`, `class_id:`, `kingdom:`, `kerajaan:`, `class:`,
//! `kelas:`, `kategori:`, `category:`, `order:`, `ordo:`, `family:`, `famili:`,
//! `genus:`, `verified:`, `is_verified:`, `terverifikasi:`) dipakai bersama
//! dengan Tahap 4 (`recommendation::structured_token`) melalui tabel kamus yang sama.

use std::iter::once;

use kalimantanbio_shared::text::normalize_text;

use crate::types::{
    CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, QueryFilters, SpeciesOrigin,
};
use crate::vocab::{vocabulary, PrefixField};

/// Memetakan alias IUCN (Indonesia/Inggris) ke [`IucnStatus`] melalui kamus eksternal.
///
/// String 2 huruf acak yang tidak dikenali ditolak (`None`) agar tidak menghasilkan kategori IUCN fiktif.
///
/// # Argumen
///
/// * `val` - Token mentah atau nilai prefix (mis. `"CR"`, `"kritis"`).
///
/// # Nilai Kembalian
///
/// `Some(IucnStatus)` jika dikenali di `config/vocabulary.txt`, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_iucn("kritis"), Some(IucnStatus::Cr));
/// assert_eq!(normalize_iucn("zz"), None);
/// ```
pub(crate) fn normalize_iucn(val: &str) -> Option<IucnStatus> {
    vocabulary().iucn.get(&normalize_text(val)).copied()
}

/// Memetakan alias CITES ke [`CitesAppendix`] melalui kamus eksternal.
///
/// Alias pendek (`"i"`, `"1"`, `"ii"`, `"2"`, `"iii"`, `"3"`, `"none"`) hanya diterima
/// saat `allow_short` bernilai `true` (setelah prefix `cites:`).
///
/// # Argumen
///
/// * `val` - String atau alias CITES mentah.
/// * `allow_short` - Menentukan apakah bentuk pendek seperti `"i"` atau `"1"` diizinkan.
///
/// # Nilai Kembalian
///
/// `Some(CitesAppendix)` jika dikenali, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_cites("appendix-i", false), Some(CitesAppendix::AppendixI));
/// assert_eq!(normalize_cites("i", true), Some(CitesAppendix::AppendixI));
/// assert_eq!(normalize_cites("i", false), None);
/// ```
pub(crate) fn normalize_cites(val: &str, allow_short: bool) -> Option<CitesAppendix> {
    let key = normalize_text(val);
    let vocab = vocabulary();
    vocab.cites.get(&key).copied().or_else(|| {
        allow_short
            .then(|| vocab.cites_prefixed.get(&key).copied())
            .flatten()
    })
}

/// Memetakan alias asal spesies (mis. `"endemik"`, `"asli"`) ke [`SpeciesOrigin`].
///
/// # Argumen
///
/// * `val` - String asal spesies mentah.
///
/// # Nilai Kembalian
///
/// `Some(SpeciesOrigin)` jika dikenali di `config/vocabulary.txt`, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_species_type("endemik"), Some(SpeciesOrigin::Endemic));
/// assert_eq!(normalize_species_type("unknown"), None);
/// ```
pub(crate) fn normalize_species_type(val: &str) -> Option<SpeciesOrigin> {
    vocabulary().species_type.get(&normalize_text(val)).copied()
}

/// Memetakan alias status perlindungan P.106 ke [`ProtectionStatus`].
///
/// Literal boolean (`"true"`, `"ya"`, `"false"`, `"tidak"`) hanya diterima saat
/// `allow_bool` bernilai `true` (setelah prefix `p106:`/`protection:`), agar kata
/// biasa seperti `"tidak"` dalam `"tidak ada"` tidak salah mengubah filter.
///
/// # Argumen
///
/// * `val` - String status perlindungan mentah.
/// * `allow_bool` - Menentukan apakah literal boolean ikut dipetakan ke [`ProtectionStatus`].
///
/// # Nilai Kembalian
///
/// `Some(ProtectionStatus)` jika dikenali, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_p106("dilindungi", false), Some(ProtectionStatus::Dilindungi));
/// assert_eq!(normalize_p106("bebas", false), Some(ProtectionStatus::TidakDilindungi));
/// ```
pub(crate) fn normalize_p106(val: &str, allow_bool: bool) -> Option<ProtectionStatus> {
    let key = normalize_text(val);
    let vocab = vocabulary();
    vocab.p106.get(&key).copied().or_else(|| {
        allow_bool
            .then(|| vocab.booleans.get(&key).copied())
            .flatten()
            .map(|flag| {
                if flag {
                    ProtectionStatus::Dilindungi
                } else {
                    ProtectionStatus::TidakDilindungi
                }
            })
    })
}

/// Memetakan alias kingdom multi-bahasa ke [`Kingdom`].
///
/// # Argumen
///
/// * `val` - String kingdom mentah (mis. `"hewan"`, `"flora"`, `"Fungi"`).
///
/// # Nilai Kembalian
///
/// `Some(Kingdom)` jika dikenali di `config/vocabulary.txt`, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_kingdom("tumbuhan"), Some(Kingdom::Plantae));
/// ```
pub(crate) fn normalize_kingdom(val: &str) -> Option<Kingdom> {
    vocabulary().kingdom.get(&normalize_text(val)).copied()
}

/// Memetakan alias kelas/kategori multi-bahasa ke nama kelas baku di database.
///
/// # Argumen
///
/// * `val` - Alias kelas mentah (mis. `"mamalia"`, `"burung"`, `"menyusui"`).
///
/// # Nilai Kembalian
///
/// `Some(nama_kelas_baku)` jika terdaftar di `config/vocabulary.txt`, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(normalize_class("mamalia"), Some("Mammalia".to_string()));
/// ```
pub(crate) fn normalize_class(val: &str) -> Option<String> {
    vocabulary().class.get(&normalize_text(val)).cloned()
}

/// Mengubah karakter Unicode pertama dari `value` menjadi huruf kapital secara murni.
///
/// # Argumen
///
/// * `value` - Irisan string masukan.
///
/// # Nilai Kembalian
///
/// `String` baru dengan huruf pertama kapital, atau string kosong jika `value` kosong.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(capitalize("diptera"), "Diptera");
/// assert_eq!(capitalize(""), "");
/// ```
fn capitalize(value: &str) -> String {
    value
        .char_indices()
        .next()
        .map(|(_, first)| {
            first
                .to_uppercase()
                .chain(value[first.len_utf8()..].chars())
                .collect()
        })
        .unwrap_or_default()
}

/// Mem-parse token ber-prefix `prefix:value` langsung menjadi struct [`QueryFilters`] tunggal.
///
/// Prefix ambigu `status:` diperiksa ke IUCN terlebih dahulu (`status:cr`), lalu jatuh
/// ke perlindungan P.106 (`status:dilindungi`) menggunakan [`normalize_p106`] tanpa duplikasi kamus.
///
/// # Argumen
///
/// * `prefix` - Kunci di kiri tanda `:` (mis. `"iucn"`, `"kelas"`, `"status"`).
/// * `value` - Nilai di kanan tanda `:`.
///
/// # Nilai Kembalian
///
/// `Some(QueryFilters)` jika prefix dan nilainya valid, atau `None`.
///
/// # Contoh
///
/// ```rust,ignore
/// let f = parse_prefixed_token("status", "dilindungi").unwrap();
/// assert_eq!(f.p106, Some(ProtectionStatus::Dilindungi));
/// ```
fn parse_prefixed_token(prefix: &str, value: &str) -> Option<QueryFilters> {
    let field = vocabulary()
        .prefixes
        .get(&normalize_text(prefix))
        .copied()?;

    match field {
        PrefixField::Iucn => normalize_iucn(value).map(|iucn| QueryFilters {
            iucn: Some(iucn),
            ..Default::default()
        }),
        PrefixField::Status => normalize_iucn(value)
            .map(|iucn| QueryFilters {
                iucn: Some(iucn),
                ..Default::default()
            })
            .or_else(|| {
                normalize_p106(value, false).map(|p106| QueryFilters {
                    p106: Some(p106),
                    ..Default::default()
                })
            }),
        PrefixField::P106 => normalize_p106(value, true).map(|p106| QueryFilters {
            p106: Some(p106),
            ..Default::default()
        }),
        PrefixField::SpeciesType => {
            normalize_species_type(value).map(|species_type| QueryFilters {
                species_type: Some(species_type),
                ..Default::default()
            })
        }
        PrefixField::Cites => normalize_cites(value, true).map(|cites| QueryFilters {
            cites: Some(cites),
            ..Default::default()
        }),
        PrefixField::KingdomId => value.parse::<u64>().ok().map(|id| QueryFilters {
            kingdom_id: Some(id),
            ..Default::default()
        }),
        PrefixField::ClassId => value.parse::<u64>().ok().map(|id| QueryFilters {
            class_id: Some(id),
            ..Default::default()
        }),
        PrefixField::Kingdom => value
            .parse::<u64>()
            .ok()
            .map(|id| QueryFilters {
                kingdom_id: Some(id),
                ..Default::default()
            })
            .or_else(|| {
                normalize_kingdom(value).map(|kingdom| QueryFilters {
                    kingdom: Some(kingdom),
                    ..Default::default()
                })
            }),
        PrefixField::Class => value
            .parse::<u64>()
            .ok()
            .map(|id| QueryFilters {
                class_id: Some(id),
                ..Default::default()
            })
            .or_else(|| {
                normalize_class(value).map(|class| QueryFilters {
                    class: Some(class),
                    ..Default::default()
                })
            })
            .or_else(|| {
                (!value.is_empty()).then(|| QueryFilters {
                    class: Some(capitalize(value)),
                    ..Default::default()
                })
            }),
        PrefixField::Category => normalize_class(value)
            .map(|class| QueryFilters {
                class: Some(class),
                ..Default::default()
            })
            .or_else(|| {
                normalize_kingdom(value).map(|kingdom| QueryFilters {
                    kingdom: Some(kingdom),
                    ..Default::default()
                })
            })
            .or_else(|| {
                (!value.is_empty()).then(|| QueryFilters {
                    class: Some(capitalize(value)),
                    ..Default::default()
                })
            }),
        PrefixField::Order => (!value.is_empty()).then(|| QueryFilters {
            order: Some(value.to_string()),
            ..Default::default()
        }),
        PrefixField::Family => (!value.is_empty()).then(|| QueryFilters {
            family: Some(value.to_string()),
            ..Default::default()
        }),
        PrefixField::Genus => (!value.is_empty()).then(|| QueryFilters {
            genus: Some(value.to_string()),
            ..Default::default()
        }),
        PrefixField::IsVerified => vocabulary()
            .booleans
            .get(&normalize_text(value))
            .copied()
            .map(|flag| QueryFilters {
                is_verified: Some(flag),
                ..Default::default()
            }),
    }
}

/// Mencari token berdiri sendiri (tanpa prefix) di dalam kamus eksternal statis.
///
/// # Argumen
///
/// * `token` - Token kueri bersih tanpa prefix `key:value` yang dikenali.
///
/// # Nilai Kembalian
///
/// `Some(QueryFilters)` dengan atribut yang cocok, atau `None` jika merupakan teks bebas.
///
/// # Contoh
///
/// ```rust,ignore
/// let f = lookup_keyword("mamalia").unwrap();
/// assert_eq!(f.class.as_deref(), Some("Mammalia"));
/// assert_eq!(lookup_keyword("orangutan"), None);
/// ```
fn lookup_keyword(token: &str) -> Option<QueryFilters> {
    let key = normalize_text(token);
    normalize_iucn(&key)
        .map(|iucn| QueryFilters {
            iucn: Some(iucn),
            ..Default::default()
        })
        .or_else(|| {
            normalize_p106(&key, false).map(|p106| QueryFilters {
                p106: Some(p106),
                ..Default::default()
            })
        })
        .or_else(|| {
            normalize_species_type(&key).map(|species_type| QueryFilters {
                species_type: Some(species_type),
                ..Default::default()
            })
        })
        .or_else(|| {
            normalize_cites(&key, false).map(|cites| QueryFilters {
                cites: Some(cites),
                ..Default::default()
            })
        })
        .or_else(|| {
            normalize_class(&key).map(|class| QueryFilters {
                class: Some(class),
                ..Default::default()
            })
        })
        .or_else(|| {
            normalize_kingdom(&key).map(|kingdom| QueryFilters {
                kingdom: Some(kingdom),
                ..Default::default()
            })
        })
        .or_else(|| {
            vocabulary()
                .verified_keywords
                .get(&key)
                .copied()
                .map(|flag| QueryFilters {
                    is_verified: Some(flag),
                    ..Default::default()
                })
        })
}

/// Mengklasifikasikan satu token langsung menjadi struct [`QueryFilters`].
///
/// Memeriksa sintaks prefix `key:value` terlebih dahulu (lewat kontrak bersama di
/// `config/vocabulary.txt`), lalu kata kunci berdiri sendiri, dan akhirnya fallback ke `free_text`.
///
/// # Argumen
///
/// * `token` - Token kueri bersih yang tidak kosong.
///
/// # Nilai Kembalian
///
/// Struct [`QueryFilters`] yang merepresentasikan hasil klasifikasi token tersebut.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(classify_token("iucn:cr").iucn, Some(IucnStatus::Cr));
/// assert_eq!(classify_token("bekantan").free_text, vec!["bekantan".to_string()]);
/// ```
fn classify_token(token: &str) -> QueryFilters {
    token
        .split_once(':')
        .and_then(|(prefix, value)| parse_prefixed_token(prefix, value))
        .or_else(|| lookup_keyword(token))
        .unwrap_or_else(|| QueryFilters {
            free_text: vec![token.to_string()],
            ..Default::default()
        })
}

/// Memeriksa apakah bagian awal `tokens` cocok dengan urutan kata dalam `phrase`.
///
/// # Argumen
///
/// * `tokens` - Sisa irisan token mulai dari posisi saat ini.
/// * `phrase` - Daftar kata huruf kecil dari [`crate::vocab::PhraseRule`].
///
/// # Nilai Kembalian
///
/// `true` jika `tokens` diawali seluruh kata dalam `phrase`, sebaliknya `false`.
///
/// # Contoh
///
/// ```rust,ignore
/// let tokens = vec!["tidak".into(), "dilindungi".into()];
/// let phrase = vec!["tidak".into(), "dilindungi".into()];
/// assert!(starts_with_phrase(&tokens, &phrase));
/// ```
fn starts_with_phrase(tokens: &[String], phrase: &[String]) -> bool {
    tokens.len() >= phrase.len()
        && phrase
            .iter()
            .zip(tokens)
            .all(|(word, token)| normalize_text(token) == *word)
}

/// Menggabungkan frasa multi-kata dari `config/vocabulary.txt` menjadi satu token
/// bertanda hubung secara rekursif murni (tanpa mutasi maupun loop imperatif).
///
/// Frasa terpanjang yang cocok pada posisi saat ini diprioritaskan; token lain dipertahankan apa adanya.
///
/// # Argumen
///
/// * `tokens` - Irisan token bersih yang akan dipindai.
///
/// # Nilai Kembalian
///
/// `Vec<String>` baru dengan frasa multi-kata yang sudah digabungkan.
///
/// # Contoh
///
/// ```rust,ignore
/// let input = vec!["punah".into(), "di".into(), "alam".into()];
/// assert_eq!(merge_phrases(&input), vec!["punah-di-alam".to_string()]);
/// ```
fn merge_phrases(tokens: &[String]) -> Vec<String> {
    let Some((head, tail)) = tokens.split_first() else {
        return Vec::new();
    };

    match vocabulary()
        .phrases
        .iter()
        .filter(|rule| starts_with_phrase(tokens, &rule.words))
        .max_by_key(|rule| rule.words.len())
    {
        Some(rule) => once(rule.token.clone())
            .chain(merge_phrases(&tokens[rule.words.len()..]))
            .collect(),
        None => once(head.clone()).chain(merge_phrases(tail)).collect(),
    }
}

/// Menggabungkan dua struct [`QueryFilters`] secara murni (langkah monoid fold).
///
/// Menyambung vektor `free_text` tanpa mutasi dan menimpa filter terstruktur opsional
/// sehingga token yang muncul lebih belakang menang atas token sebelumnya.
///
/// # Argumen
///
/// * `base` - Akumulasi [`QueryFilters`] dari token-token sebelumnya.
/// * `next` - [`QueryFilters`] hasil klasifikasi token saat ini dari [`classify_token`].
///
/// # Nilai Kembalian
///
/// Struct [`QueryFilters`] baru hasil penggabungan `base` dan `next`.
///
/// # Contoh
///
/// ```rust,ignore
/// let a = QueryFilters { class: Some("Mammalia".into()), ..Default::default() };
/// let b = QueryFilters { iucn: Some(IucnStatus::Cr), ..Default::default() };
/// let merged = merge_filters(a, b);
/// assert_eq!(merged.class.as_deref(), Some("Mammalia"));
/// assert_eq!(merged.iucn, Some(IucnStatus::Cr));
/// ```
fn merge_filters(base: QueryFilters, next: QueryFilters) -> QueryFilters {
    QueryFilters {
        free_text: base.free_text.into_iter().chain(next.free_text).collect(),
        kingdom_id: next.kingdom_id.or(base.kingdom_id),
        class_id: next.class_id.or(base.class_id),
        kingdom: next.kingdom.or(base.kingdom),
        class: next.class.or(base.class),
        order: next.order.or(base.order),
        family: next.family.or(base.family),
        genus: next.genus.or(base.genus),
        iucn: next.iucn.or(base.iucn),
        cites: next.cites.or(base.cites),
        p106: next.p106.or(base.p106),
        species_type: next.species_type.or(base.species_type),
        is_verified: next.is_verified.or(base.is_verified),
    }
}

/// Menghapus tanda baca di sekitar token sambil mempertahankan karakter semantik (`:`, `-`, `_`).
///
/// # Argumen
///
/// * `token` - Token mentah hasil pemisahan spasi.
///
/// # Nilai Kembalian
///
/// String token bersih yang siap digabungkan frasanya dan diklasifikasikan.
///
/// # Contoh
///
/// ```rust,ignore
/// assert_eq!(clean_token("mamalia,"), "mamalia");
/// assert_eq!(clean_token("iucn:cr!"), "iucn:cr");
/// ```
fn clean_token(token: &str) -> String {
    token
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ':' | '-' | '_'))
        .collect()
}

/// Mengekstrak filter pencarian terstruktur dari irisan token.
///
/// Menghapus tanda baca, menggabungkan frasa multi-kata (`hampir terancam`,
/// `tidak dilindungi`, `punah di alam`), mengklasifikasikan setiap token ke
/// [`QueryFilters`], lalu menggabungkannya secara murni dengan `merge_filters`.
///
/// # Argumen
///
/// * `tokens` - Irisan kata hasil tokenisasi kueri.
///
/// # Nilai Kembalian
///
/// Struct [`QueryFilters`] yang terisi seluruh kriteria kueri.
///
/// # Contoh
///
/// ```rust,ignore
/// let tokens = vec!["mamalia".into(), "kritis".into()];
/// let filters = extract_filters(&tokens);
/// assert_eq!(filters.iucn, Some(IucnStatus::Cr));
/// ```
pub fn extract_filters(tokens: &[String]) -> QueryFilters {
    let cleaned_tokens: Vec<String> = tokens
        .iter()
        .map(|token| clean_token(token))
        .filter(|token| !token.is_empty())
        .collect();

    merge_phrases(&cleaned_tokens)
        .iter()
        .map(|token| token.trim())
        .filter(|token| !token.is_empty())
        .map(classify_token)
        .fold(QueryFilters::default(), merge_filters)
}

/// Mem-parse string kueri bahasa alami atau terstruktur menjadi [`QueryFilters`].
///
/// # Argumen
///
/// * `raw_query` - Teks pencarian mentah dari pengguna.
///
/// # Nilai Kembalian
///
/// Struct [`QueryFilters`] terstruktur.
///
/// # Contoh
///
/// ```
/// use species_search::{parse_query, IucnStatus};
///
/// let filters = parse_query("mamalia kritis bekantan");
/// assert_eq!(filters.class, Some("Mammalia".to_string()));
/// assert_eq!(filters.iucn, Some(IucnStatus::Cr));
/// assert_eq!(filters.free_text, vec!["bekantan".to_string()]);
/// ```
pub fn parse_query(raw_query: &str) -> QueryFilters {
    let normalized = kalimantanbio_shared::text::normalize_text(raw_query);
    let tokens = kalimantanbio_shared::text::tokenize(&normalized);
    extract_filters(&tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_iucn_token() {
        let tokens = vec!["bekantan".to_string(), "cr".to_string()];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.iucn, Some(IucnStatus::Cr));
        assert_eq!(filters.free_text, vec!["bekantan".to_string()]);
    }

    #[test]
    fn test_extract_iucn_prefix() {
        let tokens = vec!["iucn:vu".to_string(), "kucing".to_string()];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.iucn, Some(IucnStatus::Vu));
        assert_eq!(filters.free_text, vec!["kucing".to_string()]);
    }

    #[test]
    fn test_invalid_codes_do_not_invent_filters() {
        let f_iucn = parse_query("iucn:zz");
        assert_eq!(f_iucn.iucn, None);
        assert_eq!(f_iucn.free_text, vec!["iucn:zz".to_string()]);

        let f_cites = parse_query("cites:banana");
        assert_eq!(f_cites.cites, None);
        assert_eq!(f_cites.free_text, vec!["cites:banana".to_string()]);

        let f_type = parse_query("type:randomword");
        assert_eq!(f_type.species_type, None);

        let f_p106 = parse_query("p106:banana");
        assert_eq!(f_p106.p106, None);

        let f_neg = parse_query("tidak orangutan");
        assert_eq!(f_neg.p106, None);
        assert_eq!(
            f_neg.free_text,
            vec!["tidak".to_string(), "orangutan".to_string()]
        );
    }

    #[test]
    fn test_extract_iucn_kritis() {
        let tokens = vec!["orangutan".to_string(), "kritis".to_string()];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.iucn, Some(IucnStatus::Cr));
        assert_eq!(filters.free_text, vec!["orangutan".to_string()]);
    }

    #[test]
    fn test_extract_protection_dilindungi() {
        let tokens = vec!["orangutan".to_string(), "dilindungi".to_string()];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.p106, Some(ProtectionStatus::Dilindungi));
        assert_eq!(filters.free_text, vec!["orangutan".to_string()]);
    }

    #[test]
    fn test_extract_category_mamalia() {
        let tokens = vec!["mamalia".to_string(), "dilindungi".to_string()];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.class, Some("Mammalia".to_string()));
        assert_eq!(filters.p106, Some(ProtectionStatus::Dilindungi));
        assert!(filters.free_text.is_empty());
    }

    #[test]
    fn test_extract_kingdom_tumbuhan_dan_hewan() {
        let filters_tumbuhan = parse_query("tumbuhan langka");
        assert_eq!(filters_tumbuhan.kingdom, Some(Kingdom::Plantae));
        assert_eq!(filters_tumbuhan.free_text, vec!["langka".to_string()]);

        let filters_hewan = parse_query("kategori:hewan bekantan");
        assert_eq!(filters_hewan.kingdom, Some(Kingdom::Animalia));
        assert_eq!(filters_hewan.free_text, vec!["bekantan".to_string()]);
    }

    #[test]
    fn test_extract_multilang_burung_reptil() {
        let filters_burung = parse_query("burung endemik");
        assert_eq!(filters_burung.class, Some("Aves".to_string()));
        assert_eq!(filters_burung.species_type, Some(SpeciesOrigin::Endemic));

        let filters_reptil = parse_query("reptil kritis");
        assert_eq!(filters_reptil.class, Some("Reptilia".to_string()));
        assert_eq!(filters_reptil.iucn, Some(IucnStatus::Cr));
    }

    #[test]
    fn test_extract_protection_tidak_dilindungi() {
        let tokens = vec![
            "burung".to_string(),
            "tidak".to_string(),
            "dilindungi".to_string(),
        ];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.class, Some("Aves".to_string()));
        assert_eq!(filters.p106, Some(ProtectionStatus::TidakDilindungi));
        assert!(filters.free_text.is_empty());
    }

    #[test]
    fn test_extract_species_type_endemik_and_asli() {
        let tokens_endemik = vec!["endemik".to_string(), "kalimantan".to_string()];
        let filters_endemik = extract_filters(&tokens_endemik);
        assert_eq!(filters_endemik.species_type, Some(SpeciesOrigin::Endemic));
        assert_eq!(filters_endemik.free_text, vec!["kalimantan".to_string()]);

        let tokens_asli = vec!["asli".to_string(), "borneo".to_string()];
        let filters_asli = extract_filters(&tokens_asli);
        assert_eq!(filters_asli.species_type, Some(SpeciesOrigin::Native));
        assert_eq!(filters_asli.free_text, vec!["borneo".to_string()]);
    }

    #[test]
    fn test_extract_multi_attribute_combined() {
        let tokens = vec![
            "pongo".to_string(),
            "pygmaeus".to_string(),
            "cr".to_string(),
            "dilindungi".to_string(),
            "endemik".to_string(),
        ];
        let filters = extract_filters(&tokens);

        assert_eq!(
            filters.free_text,
            vec!["pongo".to_string(), "pygmaeus".to_string()]
        );
        assert_eq!(filters.iucn, Some(IucnStatus::Cr));
        assert_eq!(filters.p106, Some(ProtectionStatus::Dilindungi));
        assert_eq!(filters.species_type, Some(SpeciesOrigin::Endemic));
    }

    #[test]
    fn test_extract_prefixed_attributes() {
        let tokens = vec![
            "cites:appendix-i".to_string(),
            "kingdom_id:1".to_string(),
            "class_id:3".to_string(),
            "verified:true".to_string(),
        ];
        let filters = extract_filters(&tokens);

        assert_eq!(filters.cites, Some(CitesAppendix::AppendixI));
        assert_eq!(filters.kingdom_id, Some(1));
        assert_eq!(filters.class_id, Some(3));
        assert_eq!(filters.is_verified, Some(true));
        assert!(filters.free_text.is_empty());
    }

    #[test]
    fn test_extract_empty_and_free_text_only() {
        let empty_tokens: Vec<String> = vec![];
        let filters_empty = extract_filters(&empty_tokens);
        assert_eq!(filters_empty, QueryFilters::default());

        let tokens = vec!["gajah".to_string(), "kerdil".to_string()];
        let filters = extract_filters(&tokens);
        assert_eq!(
            filters.free_text,
            vec!["gajah".to_string(), "kerdil".to_string()]
        );
        assert_eq!(filters.iucn, None);
        assert_eq!(filters.p106, None);
        assert_eq!(filters.species_type, None);
    }

    #[test]
    fn test_punctuation_is_ignored() {
        let punctuated = parse_query("mamalia, kritis");
        let plain = parse_query("mamalia kritis");
        assert_eq!(punctuated, plain);
        assert_eq!(punctuated.class, Some("Mammalia".to_string()));
        assert_eq!(punctuated.iucn, Some(IucnStatus::Cr));

        assert_eq!(parse_query("iucn:cr,").iucn, Some(IucnStatus::Cr));
        assert_eq!(
            parse_query("orangutan!").free_text,
            vec!["orangutan".to_string()]
        );
        assert_eq!(
            parse_query("\"orangutan\"").free_text,
            vec!["orangutan".to_string()]
        );
    }

    #[test]
    fn test_punctuation_does_not_break_phrases() {
        assert_eq!(parse_query("hampir terancam,").iucn, Some(IucnStatus::Nt));
        assert_eq!(parse_query("punah di alam!").iucn, Some(IucnStatus::Ew));
    }

    #[test]
    fn test_multiword_iucn_phrases() {
        assert_eq!(parse_query("hampir terancam").iucn, Some(IucnStatus::Nt));
        assert_eq!(parse_query("risiko rendah").iucn, Some(IucnStatus::Lc));
        assert_eq!(parse_query("kurang data").iucn, Some(IucnStatus::Dd));
        assert_eq!(parse_query("near threatened").iucn, Some(IucnStatus::Nt));
        assert_eq!(parse_query("least concern").iucn, Some(IucnStatus::Lc));
        assert_eq!(parse_query("data deficient").iucn, Some(IucnStatus::Dd));
    }

    #[test]
    fn test_extinct_in_the_wild_is_not_extinct() {
        let filters = parse_query("punah di alam");
        assert_eq!(filters.iucn, Some(IucnStatus::Ew));
        assert!(filters.free_text.is_empty());

        let english = parse_query("extinct in the wild");
        assert_eq!(english.iucn, Some(IucnStatus::Ew));
        assert!(english.free_text.is_empty());
    }

    #[test]
    fn test_natural_language_aliases_match_prefixed_form() {
        assert_eq!(parse_query("menyusui").class, Some("Mammalia".to_string()));
        assert_eq!(parse_query("melata").class, Some("Reptilia".to_string()));
        assert_eq!(parse_query("konifer").class, Some("Pinopsida".to_string()));
        assert_eq!(
            parse_query("kelas:menyusui").class,
            Some("Mammalia".to_string())
        );
        assert_eq!(
            parse_query("laba laba").class,
            Some("Arachnida".to_string())
        );
    }

    #[test]
    fn test_status_prefix_falls_back_to_protection() {
        let filters = parse_query("status:dilindungi");
        assert_eq!(filters.p106, Some(ProtectionStatus::Dilindungi));
        assert_eq!(filters.iucn, None);
    }

    #[test]
    fn test_extract_arachnid() {
        let tokens = vec!["arachnid".to_string(), "hutan".to_string()];
        let filters = extract_filters(&tokens);
        assert_eq!(filters.class, Some("Arachnida".to_string()));
        assert_eq!(filters.free_text, vec!["hutan".to_string()]);
    }
}

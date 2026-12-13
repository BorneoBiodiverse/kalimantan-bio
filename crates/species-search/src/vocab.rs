// Vocabulary eksternal untuk pencarian spesies.
//
// Vocabulary dibaca dari config/vocabulary.txt saat pertama kali dibutuhkan.
// File dapat diedit tanpa compile ulang; aplikasi perlu dimulai ulang
// agar perubahan file dimuat kembali.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fmt::Display;
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::OnceLock;

use crate::types::{CitesAppendix, IucnStatus, Kingdom, ProtectionStatus, SpeciesOrigin};

const REQUIRED_SECTIONS: [&str; 11] = [
    "iucn",
    "cites",
    "cites_prefixed",
    "p106",
    "booleans",
    "verified_keywords",
    "species_type",
    "kingdom",
    "class",
    "prefixes",
    "phrases",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PrefixField {
    Iucn,
    Status,
    P106,
    SpeciesType,
    Cites,
    KingdomId,
    ClassId,
    Kingdom,
    Class,
    Category,
    Order,
    Family,
    Genus,
    IsVerified,
}

impl FromStr for PrefixField {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "iucn" => Ok(Self::Iucn),
            "status" => Ok(Self::Status),
            "p106" => Ok(Self::P106),
            "species_type" => Ok(Self::SpeciesType),
            "cites" => Ok(Self::Cites),
            "kingdom_id" => Ok(Self::KingdomId),
            "class_id" => Ok(Self::ClassId),
            "kingdom" => Ok(Self::Kingdom),
            "class" => Ok(Self::Class),
            "category" => Ok(Self::Category),
            "order" => Ok(Self::Order),
            "family" => Ok(Self::Family),
            "genus" => Ok(Self::Genus),
            "is_verified" => Ok(Self::IsVerified),
            other => Err(format!("prefix field tidak dikenal: `{other}`")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PhraseRule {
    pub words: Vec<String>,
    pub token: String,
}

#[derive(Debug, Default)]
struct RawVocabulary {
    iucn: HashMap<String, String>,
    cites: HashMap<String, String>,
    cites_prefixed: HashMap<String, String>,
    p106: HashMap<String, String>,
    booleans: HashMap<String, bool>,
    verified_keywords: HashMap<String, bool>,
    species_type: HashMap<String, String>,
    kingdom: HashMap<String, String>,
    class: HashMap<String, String>,
    prefixes: HashMap<String, PrefixField>,
    phrases: Vec<PhraseRule>,
}

#[derive(Debug)]
pub(crate) struct Vocabulary {
    pub iucn: HashMap<String, IucnStatus>,
    pub cites: HashMap<String, CitesAppendix>,
    pub cites_prefixed: HashMap<String, CitesAppendix>,
    pub p106: HashMap<String, ProtectionStatus>,
    pub booleans: HashMap<String, bool>,
    pub verified_keywords: HashMap<String, bool>,
    pub species_type: HashMap<String, SpeciesOrigin>,
    pub kingdom: HashMap<String, Kingdom>,
    pub class: HashMap<String, String>,
    pub prefixes: HashMap<String, PrefixField>,
    pub phrases: Vec<PhraseRule>,
}

fn insert_unique<T>(
    map: HashMap<String, T>,
    key: String,
    value: T,
    line_number: usize,
) -> Result<HashMap<String, T>, String> {
    if map.contains_key(&key) {
        return Err(format!("baris {line_number}: alias duplikat `{key}`"));
    }

    Ok(map
        .into_iter()
        .chain(std::iter::once((key, value)))
        .collect())
}

fn parse_bool(value: &str, line_number: usize) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!(
            "baris {line_number}: nilai boolean tidak valid `{other}`; gunakan True atau False"
        )),
    }
}

fn parse_raw_vocabulary(contents: &str) -> Result<RawVocabulary, String> {
    let (raw, _, seen_sections) = contents.lines().enumerate().try_fold(
        (
            RawVocabulary::default(),
            None::<String>,
            HashSet::<String>::new(),
        ),
        |(raw, current_section, seen_sections), (index, original_line)| {
            let line_number = index + 1;
            let line = original_line.trim().trim_start_matches('\u{feff}').trim();

            if line.is_empty() || line.starts_with('#') {
                return Ok((raw, current_section, seen_sections));
            }

            if line.starts_with('[') && line.ends_with(']') {
                let section = line[1..line.len() - 1].trim().to_ascii_lowercase();

                if !REQUIRED_SECTIONS.contains(&section.as_str()) {
                    return Err(format!(
                        "baris {line_number}: section tidak dikenal `{section}`"
                    ));
                }

                let seen_sections = seen_sections
                    .into_iter()
                    .chain(std::iter::once(section.clone()))
                    .collect();

                return Ok((raw, Some(section), seen_sections));
            }

            let section = current_section
                .as_deref()
                .ok_or_else(|| format!("baris {line_number}: entri ditemukan sebelum section"))?;

            if section == "phrases" {
                let (words, token) = line.split_once("=>").ok_or_else(|| {
                    format!("baris {line_number}: format phrase harus `kata => token`")
                })?;

                let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();

                let token = token.trim().to_lowercase();

                if words.is_empty() || token.is_empty() {
                    return Err(format!(
                        "baris {line_number}: phrase dan token tidak boleh kosong"
                    ));
                }

                let raw = RawVocabulary {
                    phrases: raw
                        .phrases
                        .into_iter()
                        .chain(std::iter::once(PhraseRule { words, token }))
                        .collect(),
                    ..raw
                };

                return Ok((raw, current_section, seen_sections));
            }

            let (key, value) = line.split_once('=').ok_or_else(|| {
                format!("baris {line_number}: format alias harus `alias = nilai`")
            })?;

            let key = key.trim().to_lowercase();
            let value = value.trim();

            if key.is_empty() || value.is_empty() {
                return Err(format!(
                    "baris {line_number}: alias dan nilai tidak boleh kosong"
                ));
            }

            let raw = match section {
                "iucn" => RawVocabulary {
                    iucn: insert_unique(raw.iucn, key, value.to_owned(), line_number)?,
                    ..raw
                },
                "cites" => RawVocabulary {
                    cites: insert_unique(raw.cites, key, value.to_owned(), line_number)?,
                    ..raw
                },
                "cites_prefixed" => RawVocabulary {
                    cites_prefixed: insert_unique(
                        raw.cites_prefixed,
                        key,
                        value.to_owned(),
                        line_number,
                    )?,
                    ..raw
                },
                "p106" => RawVocabulary {
                    p106: insert_unique(raw.p106, key, value.to_owned(), line_number)?,
                    ..raw
                },
                "booleans" => RawVocabulary {
                    booleans: insert_unique(
                        raw.booleans,
                        key,
                        parse_bool(value, line_number)?,
                        line_number,
                    )?,
                    ..raw
                },
                "verified_keywords" => RawVocabulary {
                    verified_keywords: insert_unique(
                        raw.verified_keywords,
                        key,
                        parse_bool(value, line_number)?,
                        line_number,
                    )?,
                    ..raw
                },
                "species_type" => RawVocabulary {
                    species_type: insert_unique(
                        raw.species_type,
                        key,
                        value.to_owned(),
                        line_number,
                    )?,
                    ..raw
                },
                "kingdom" => RawVocabulary {
                    kingdom: insert_unique(raw.kingdom, key, value.to_owned(), line_number)?,
                    ..raw
                },
                "class" => RawVocabulary {
                    class: insert_unique(raw.class, key, value.to_owned(), line_number)?,
                    ..raw
                },
                "prefixes" => RawVocabulary {
                    prefixes: insert_unique(
                        raw.prefixes,
                        key,
                        value
                            .parse::<PrefixField>()
                            .map_err(|error| format!("baris {line_number}: {error}"))?,
                        line_number,
                    )?,
                    ..raw
                },
                _ => {
                    return Err(format!(
                        "baris {line_number}: entri tidak sesuai section `{section}`"
                    ));
                }
            };

            Ok((raw, current_section, seen_sections))
        },
    )?;

    let missing: Vec<&str> = REQUIRED_SECTIONS
        .iter()
        .copied()
        .filter(|section| !seen_sections.contains(*section))
        .collect();

    if !missing.is_empty() {
        return Err(format!(
            "section wajib belum tersedia: {}",
            missing.join(", ")
        ));
    }

    Ok(raw)
}

fn parse_enum_map<T>(
    raw: HashMap<String, String>,
    section: &str,
) -> Result<HashMap<String, T>, String>
where
    T: FromStr,
    T::Err: Display,
{
    raw.into_iter()
        .map(|(alias, value)| {
            value
                .parse::<T>()
                .map(|parsed| (alias.clone(), parsed))
                .map_err(|error| {
                    format!(
                        "nilai `{value}` pada section [{section}] untuk alias `{alias}` tidak valid: {error}"
                    )
                })
        })
        .collect()
}

fn vocabulary_path() -> PathBuf {
    env::var_os("SPECIES_SEARCH_VOCAB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("config")
                .join("vocabulary.txt")
        })
}

fn build_vocabulary() -> Vocabulary {
    let path = vocabulary_path();

    let contents = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "gagal membaca vocabulary di {}: {error}. \
             Pastikan config/vocabulary.txt tersedia atau atur \
             SPECIES_SEARCH_VOCAB_PATH.",
            path.display()
        )
    });

    let raw = parse_raw_vocabulary(&contents).unwrap_or_else(|error| {
        panic!("format vocabulary {} tidak valid: {error}", path.display())
    });

    Vocabulary {
        iucn: parse_enum_map(raw.iucn, "iucn").expect("nilai IUCN vocabulary tidak valid"),
        cites: parse_enum_map(raw.cites, "cites").expect("nilai CITES vocabulary tidak valid"),
        cites_prefixed: parse_enum_map(raw.cites_prefixed, "cites_prefixed")
            .expect("nilai CITES prefixed vocabulary tidak valid"),
        p106: parse_enum_map(raw.p106, "p106").expect("nilai P106 vocabulary tidak valid"),
        booleans: raw.booleans,
        verified_keywords: raw.verified_keywords,
        species_type: parse_enum_map(raw.species_type, "species_type")
            .expect("nilai species_type vocabulary tidak valid"),
        kingdom: parse_enum_map(raw.kingdom, "kingdom")
            .expect("nilai kingdom vocabulary tidak valid"),
        class: raw.class,
        prefixes: raw.prefixes,
        phrases: raw.phrases,
    }
}

pub(crate) fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(build_vocabulary)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOCABULARY_TXT: &str = include_str!("../config/vocabulary.txt");

    #[test]
    fn vocabulary_txt_parses_all_sections_and_phrases() {
        let raw = parse_raw_vocabulary(VOCABULARY_TXT).expect("vocabulary.txt harus dapat dibaca");

        assert_eq!(raw.phrases.len(), 15);
        assert_eq!(raw.booleans.get("true"), Some(&true));
        assert_eq!(raw.booleans.get("false"), Some(&false));
        assert_eq!(raw.verified_keywords.get("terverifikasi"), Some(&true));
        assert_eq!(raw.verified_keywords.get("verified"), Some(&true));

        assert!(raw.iucn.contains_key("cr"));
        assert!(raw.cites.contains_key("appendix-i"));
        assert!(raw.p106.contains_key("dilindungi"));
        assert!(raw.species_type.contains_key("endemik"));
        assert!(raw.kingdom.contains_key("fauna"));
        assert!(raw.class.contains_key("mamalia"));
        assert!(raw.prefixes.contains_key("status"));
    }

    #[test]
    fn prefix_values_map_to_expected_fields() {
        assert_eq!("species_type".parse(), Ok(PrefixField::SpeciesType));
        assert_eq!("kingdom_id".parse(), Ok(PrefixField::KingdomId));
        assert_eq!("is_verified".parse(), Ok(PrefixField::IsVerified));
    }

    #[test]
    fn phrase_rules_preserve_word_order() {
        let raw = parse_raw_vocabulary(VOCABULARY_TXT).expect("vocabulary.txt harus dapat dibaca");

        let rule = raw
            .phrases
            .iter()
            .find(|rule| rule.token == "critically-endangered")
            .expect("phrase critically endangered harus tersedia");

        assert_eq!(
            rule.words,
            vec!["critically".to_owned(), "endangered".to_owned()]
        );
    }

    #[test]
    fn vocabulary_builds_typed_enum_maps() {
        let loaded = vocabulary();

        assert!(loaded.iucn.contains_key("cr"));
        assert!(loaded.cites.contains_key("appendix-i"));
        assert!(loaded.p106.contains_key("dilindungi"));
        assert!(loaded.species_type.contains_key("endemik"));
        assert!(loaded.kingdom.contains_key("fauna"));
        assert!(!loaded.class.is_empty());
        assert!(!loaded.prefixes.is_empty());
    }
}

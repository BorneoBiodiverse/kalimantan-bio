//! Module 1 domain types and configuration.
//!
//! Provides domain enumerations for closed conservation/origin/kingdom vocabularies
//! ([`IucnStatus`], [`CitesAppendix`], [`ProtectionStatus`], [`SpeciesOrigin`], [`Kingdom`]),
//! the structured representation of search filters ([`QueryFilters`]), and relevance
//! scoring weights ([`ScoringWeights`]).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Error returned when parsing a canonical string into a domain enum fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseEnumError {
    enum_name: &'static str,
    input: String,
}

impl ParseEnumError {
    /// Creates a new [`ParseEnumError`] describing an unrecognized input string.
    ///
    /// # Arguments
    ///
    /// * `enum_name` - Name of the target domain enumeration.
    /// * `input` - The unrecognized raw string value.
    ///
    /// # Returns
    ///
    /// A [`ParseEnumError`] value capturing both fields.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::ParseEnumError;
    ///
    /// let err = ParseEnumError::new("IucnStatus", "ZZ");
    /// assert!(err.to_string().contains("IucnStatus"));
    /// ```
    pub fn new(enum_name: &'static str, input: impl Into<String>) -> Self {
        Self {
            enum_name,
            input: input.into(),
        }
    }
}

impl fmt::Display for ParseEnumError {
    /// Formats the parse error as a human-readable message.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::ParseEnumError;
    ///
    /// let rendered = format!("{}", ParseEnumError::new("Kingdom", "Unknown"));
    /// assert_eq!(rendered, "invalid Kingdom value: 'Unknown'");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid {} value: '{}'", self.enum_name, self.input)
    }
}

impl std::error::Error for ParseEnumError {}

/// IUCN Red List conservation status categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IucnStatus {
    /// Critically Endangered (`CR`).
    #[serde(rename = "CR")]
    Cr,
    /// Endangered (`EN`).
    #[serde(rename = "EN")]
    En,
    /// Vulnerable (`VU`).
    #[serde(rename = "VU")]
    Vu,
    /// Near Threatened (`NT`).
    #[serde(rename = "NT")]
    Nt,
    /// Least Concern (`LC`).
    #[serde(rename = "LC")]
    Lc,
    /// Data Deficient (`DD`).
    #[serde(rename = "DD")]
    Dd,
    /// Extinct in the Wild (`EW`).
    #[serde(rename = "EW")]
    Ew,
    /// Extinct (`EX`).
    #[serde(rename = "EX")]
    Ex,
}

impl IucnStatus {
    /// Returns the canonical uppercase IUCN code string.
    ///
    /// # Arguments
    ///
    /// * `self` - The IUCN status variant.
    ///
    /// # Returns
    ///
    /// A static string slice such as `"CR"` or `"EN"`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::IucnStatus;
    ///
    /// assert_eq!(IucnStatus::Cr.as_str(), "CR");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cr => "CR",
            Self::En => "EN",
            Self::Vu => "VU",
            Self::Nt => "NT",
            Self::Lc => "LC",
            Self::Dd => "DD",
            Self::Ew => "EW",
            Self::Ex => "EX",
        }
    }
}

impl fmt::Display for IucnStatus {
    /// Writes the canonical IUCN code to the formatter.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::IucnStatus;
    ///
    /// assert_eq!(IucnStatus::Vu.to_string(), "VU");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for IucnStatus {
    type Err = ParseEnumError;

    /// Parses a canonical IUCN code (case-insensitive) into [`IucnStatus`].
    ///
    /// # Arguments
    ///
    /// * `raw` - The candidate code string (e.g. `"CR"`, `"en"`).
    ///
    /// # Returns
    ///
    /// `Ok(IucnStatus)` on a valid code, or `Err(ParseEnumError)` otherwise.
    ///
    /// # Example
    ///
    /// ```
    /// use std::str::FromStr;
    /// use species_search::IucnStatus;
    ///
    /// assert_eq!(IucnStatus::from_str("cr"), Ok(IucnStatus::Cr));
    /// assert!(IucnStatus::from_str("ZZ").is_err());
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "cr" => Ok(Self::Cr),
            "en" => Ok(Self::En),
            "vu" => Ok(Self::Vu),
            "nt" => Ok(Self::Nt),
            "lc" => Ok(Self::Lc),
            "dd" => Ok(Self::Dd),
            "ew" => Ok(Self::Ew),
            "ex" => Ok(Self::Ex),
            _ => Err(ParseEnumError::new("IucnStatus", raw)),
        }
    }
}

/// CITES international trade appendix designations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CitesAppendix {
    /// CITES Appendix I (`Appendix I`).
    #[serde(rename = "Appendix I")]
    AppendixI,
    /// CITES Appendix II (`Appendix II`).
    #[serde(rename = "Appendix II")]
    AppendixII,
    /// CITES Appendix III (`Appendix III`).
    #[serde(rename = "Appendix III")]
    AppendixIII,
    /// Not listed in CITES (`Not Listed`).
    #[serde(rename = "Not Listed")]
    NotListed,
}

impl CitesAppendix {
    /// Returns the canonical CITES appendix string stored in the database.
    ///
    /// # Arguments
    ///
    /// * `self` - The CITES appendix variant.
    ///
    /// # Returns
    ///
    /// A static string slice such as `"Appendix I"` or `"Not Listed"`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::CitesAppendix;
    ///
    /// assert_eq!(CitesAppendix::AppendixI.as_str(), "Appendix I");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AppendixI => "Appendix I",
            Self::AppendixII => "Appendix II",
            Self::AppendixIII => "Appendix III",
            Self::NotListed => "Not Listed",
        }
    }
}

impl fmt::Display for CitesAppendix {
    /// Writes the canonical CITES appendix string to the formatter.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::CitesAppendix;
    ///
    /// assert_eq!(CitesAppendix::NotListed.to_string(), "Not Listed");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CitesAppendix {
    type Err = ParseEnumError;

    /// Parses a canonical CITES designation (case-insensitive) into [`CitesAppendix`].
    ///
    /// # Arguments
    ///
    /// * `raw` - The candidate CITES string (e.g. `"Appendix I"`, `"Not Listed"`).
    ///
    /// # Returns
    ///
    /// `Ok(CitesAppendix)` when recognized, or `Err(ParseEnumError)` for placeholders/unknowns.
    ///
    /// # Example
    ///
    /// ```
    /// use std::str::FromStr;
    /// use species_search::CitesAppendix;
    ///
    /// assert_eq!(CitesAppendix::from_str("Appendix II"), Ok(CitesAppendix::AppendixII));
    /// assert!(CitesAppendix::from_str("-").is_err());
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "appendix i" => Ok(Self::AppendixI),
            "appendix ii" => Ok(Self::AppendixII),
            "appendix iii" => Ok(Self::AppendixIII),
            "not listed" => Ok(Self::NotListed),
            _ => Err(ParseEnumError::new("CitesAppendix", raw)),
        }
    }
}

/// Indonesian national protection status under PermenLHK P.106.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProtectionStatus {
    /// Nationally protected (`Dilindungi`).
    #[serde(rename = "Dilindungi")]
    Dilindungi,
    /// Not nationally protected (`Tidak Dilindungi`, also stored as `"Bebas"` in DB).
    #[serde(rename = "Tidak Dilindungi")]
    TidakDilindungi,
}

impl ProtectionStatus {
    /// Returns the canonical P.106 protection status label.
    ///
    /// # Arguments
    ///
    /// * `self` - The protection status variant.
    ///
    /// # Returns
    ///
    /// Either `"Dilindungi"` or `"Tidak Dilindungi"`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::ProtectionStatus;
    ///
    /// assert_eq!(ProtectionStatus::TidakDilindungi.as_str(), "Tidak Dilindungi");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dilindungi => "Dilindungi",
            Self::TidakDilindungi => "Tidak Dilindungi",
        }
    }
}

impl fmt::Display for ProtectionStatus {
    /// Writes the canonical P.106 protection status to the formatter.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::ProtectionStatus;
    ///
    /// assert_eq!(ProtectionStatus::Dilindungi.to_string(), "Dilindungi");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProtectionStatus {
    type Err = ParseEnumError;

    /// Parses a canonical P.106 value into [`ProtectionStatus`].
    ///
    /// Accepts both `"Tidak Dilindungi"` (canonical JSON/display form) and `"Bebas"`
    /// (the value stored in the Django PostgreSQL `repository_species.p106` column).
    ///
    /// # Arguments
    ///
    /// * `raw` - Candidate protection status string.
    ///
    /// # Returns
    ///
    /// `Ok(ProtectionStatus)` on valid values, or `Err(ParseEnumError)` otherwise.
    ///
    /// # Example
    ///
    /// ```
    /// use std::str::FromStr;
    /// use species_search::ProtectionStatus;
    ///
    /// assert_eq!(ProtectionStatus::from_str("Bebas"), Ok(ProtectionStatus::TidakDilindungi));
    /// assert_eq!(ProtectionStatus::from_str("Dilindungi"), Ok(ProtectionStatus::Dilindungi));
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "dilindungi" => Ok(Self::Dilindungi),
            "tidak dilindungi" | "tidak-dilindungi" | "tidak_dilindungi" | "bebas" => {
                Ok(Self::TidakDilindungi)
            }
            _ => Err(ParseEnumError::new("ProtectionStatus", raw)),
        }
    }
}

/// Species geographic origin classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpeciesOrigin {
    /// Endemic to the region (`Endemic`).
    #[serde(rename = "Endemic")]
    Endemic,
    /// Native to the region (`Native`).
    #[serde(rename = "Native")]
    Native,
    /// Introduced species (`Introduced`).
    #[serde(rename = "Introduced")]
    Introduced,
    /// Invasive species (`Invasive`).
    #[serde(rename = "Invasive")]
    Invasive,
}

impl SpeciesOrigin {
    /// Returns the canonical species origin string.
    ///
    /// # Arguments
    ///
    /// * `self` - The origin variant.
    ///
    /// # Returns
    ///
    /// A static string slice such as `"Endemic"` or `"Native"`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::SpeciesOrigin;
    ///
    /// assert_eq!(SpeciesOrigin::Endemic.as_str(), "Endemic");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Endemic => "Endemic",
            Self::Native => "Native",
            Self::Introduced => "Introduced",
            Self::Invasive => "Invasive",
        }
    }
}

impl fmt::Display for SpeciesOrigin {
    /// Writes the canonical species origin string to the formatter.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::SpeciesOrigin;
    ///
    /// assert_eq!(SpeciesOrigin::Invasive.to_string(), "Invasive");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SpeciesOrigin {
    type Err = ParseEnumError;

    /// Parses a canonical origin category (case-insensitive) into [`SpeciesOrigin`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Candidate origin string.
    ///
    /// # Returns
    ///
    /// `Ok(SpeciesOrigin)` on a valid origin name, or `Err(ParseEnumError)` otherwise.
    ///
    /// # Example
    ///
    /// ```
    /// use std::str::FromStr;
    /// use species_search::SpeciesOrigin;
    ///
    /// assert_eq!(SpeciesOrigin::from_str("native"), Ok(SpeciesOrigin::Native));
    /// assert!(SpeciesOrigin::from_str("Unknown").is_err());
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "endemic" => Ok(Self::Endemic),
            "native" => Ok(Self::Native),
            "introduced" => Ok(Self::Introduced),
            "invasive" => Ok(Self::Invasive),
            _ => Err(ParseEnumError::new("SpeciesOrigin", raw)),
        }
    }
}

/// Closed set of biological kingdoms supported by the KalimantanBio portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kingdom {
    /// Animals (`Animalia`).
    #[serde(rename = "Animalia")]
    Animalia,
    /// Plants (`Plantae`).
    #[serde(rename = "Plantae")]
    Plantae,
    /// Fungi (`Fungi`).
    #[serde(rename = "Fungi")]
    Fungi,
}

impl Kingdom {
    /// Returns the canonical scientific kingdom name.
    ///
    /// # Arguments
    ///
    /// * `self` - The kingdom variant.
    ///
    /// # Returns
    ///
    /// `"Animalia"`, `"Plantae"`, or `"Fungi"`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::Kingdom;
    ///
    /// assert_eq!(Kingdom::Plantae.as_str(), "Plantae");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Animalia => "Animalia",
            Self::Plantae => "Plantae",
            Self::Fungi => "Fungi",
        }
    }
}

impl fmt::Display for Kingdom {
    /// Writes the canonical kingdom name to the formatter.
    ///
    /// # Arguments
    ///
    /// * `f` - The target formatter.
    ///
    /// # Returns
    ///
    /// A [`fmt::Result`] indicating formatting success.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::Kingdom;
    ///
    /// assert_eq!(Kingdom::Animalia.to_string(), "Animalia");
    /// ```
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Kingdom {
    type Err = ParseEnumError;

    /// Parses a canonical kingdom name (case-insensitive) into [`Kingdom`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Candidate kingdom string.
    ///
    /// # Returns
    ///
    /// `Ok(Kingdom)` when recognized, or `Err(ParseEnumError)` otherwise.
    ///
    /// # Example
    ///
    /// ```
    /// use std::str::FromStr;
    /// use species_search::Kingdom;
    ///
    /// assert_eq!(Kingdom::from_str("fungi"), Ok(Kingdom::Fungi));
    /// assert!(Kingdom::from_str("Protista").is_err());
    /// ```
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_lowercase().as_str() {
            "animalia" => Ok(Self::Animalia),
            "plantae" => Ok(Self::Plantae),
            "fungi" => Ok(Self::Fungi),
            _ => Err(ParseEnumError::new("Kingdom", raw)),
        }
    }
}

/// Parsed criteria for filtering and scoring species records.
///
/// Created by the query parser (Stage 1) and consumed by both
/// the multi-attribute filter (Stage 2) and the relevance scorer (Stage 3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryFilters {
    /// Free-text keywords matched against scientific names, common names, and descriptions.
    pub free_text: Vec<String>,
    /// Optional filter for taxonomic kingdom ID.
    pub kingdom_id: Option<u64>,
    /// Optional filter for taxonomic class ID.
    pub class_id: Option<u64>,
    /// Optional filter for taxonomic kingdom (closed domain enum).
    pub kingdom: Option<Kingdom>,
    /// Optional filter for taxonomic class/category name (open set from DB).
    pub class: Option<String>,
    /// Optional filter for taxonomic order name (open set from DB).
    pub order: Option<String>,
    /// Optional filter for taxonomic family name (open set from DB).
    pub family: Option<String>,
    /// Optional filter for taxonomic genus name (open set from DB).
    pub genus: Option<String>,
    /// Optional IUCN Red List conservation status.
    pub iucn: Option<IucnStatus>,
    /// Optional CITES appendix designation.
    pub cites: Option<CitesAppendix>,
    /// Optional Indonesian national protection status (P.106).
    pub p106: Option<ProtectionStatus>,
    /// Optional species origin category.
    pub species_type: Option<SpeciesOrigin>,
    /// Optional filter for verified species records only.
    pub is_verified: Option<bool>,
}

/// Relative weights applied when calculating relevance scores.
///
/// Weights are normalized so that their sum equals 1.0, matching the contract
/// required by [`kalimantanbio_shared::scoring::combine_weighted_scores`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoringWeights {
    /// Relative weight assigned to free-text keyword match score (0.0 to 1.0).
    pub text_weight: f64,
    /// Relative weight assigned to taxonomic similarity score (0.0 to 1.0).
    pub taxonomy_weight: f64,
    /// Relative weight assigned to conservation status match score (0.0 to 1.0).
    pub conservation_weight: f64,
}

impl Default for ScoringWeights {
    /// Creates a default weight configuration (50% text, 30% taxonomy, 20% conservation).
    ///
    /// # Arguments
    ///
    /// * None.
    ///
    /// # Returns
    ///
    /// A [`ScoringWeights`] struct with default component weights summing to `1.0`.
    ///
    /// # Example
    ///
    /// ```
    /// use species_search::types::ScoringWeights;
    ///
    /// let w = ScoringWeights::default();
    /// assert_eq!(w.text_weight, 0.50);
    /// ```
    fn default() -> Self {
        Self {
            text_weight: 0.50,
            taxonomy_weight: 0.30,
            conservation_weight: 0.20,
        }
    }
}

//! Tipe domain dan konfigurasi untuk Modul 1 (*Intelligent Species Search*).
//!
//! Menyediakan enum domain untuk himpunan nilai tertutup ([`IucnStatus`],
//! [`CitesAppendix`], [`ProtectionStatus`], [`SpeciesOrigin`], [`Kingdom`]),
//! struktur hasil parsing kueri ([`QueryFilters`]), dan bobot penilaian relevansi
//! ([`ScoringWeights`]).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Galat yang dikembalikan ketika parsing string ke enum domain gagal.
///
/// Dipilih `struct` (*product type*) karena satu galat perlu membawa dua informasi
/// sekaligus secara bersamaan: nama enum tujuan (`enum_name`) dan nilai masukan mentah (`input`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseEnumError {
    enum_name: &'static str,
    input: String,
}

impl ParseEnumError {
    /// Membuat [`ParseEnumError`] baru untuk nilai masukan yang tidak dikenali.
    ///
    /// # Argumen
    ///
    /// * `enum_name` - Nama enum domain tujuan.
    /// * `input` - String mentah yang gagal di-parse.
    ///
    /// # Nilai Kembalian
    ///
    /// Nilai [`ParseEnumError`] yang menyimpan nama enum dan string masukan.
    ///
    /// # Contoh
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
    /// Memformat galat parsing menjadi pesan yang mudah dibaca.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

/// Kategori status konservasi IUCN Red List.
///
/// Dipilih `enum` (*sum type*) karena kategori IUCN bersifat tertutup (hanya 8 kode resmi),
/// sehingga compiler menjamin *type safety* dan mencegah kode fiktif atau typo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IucnStatus {
    /// Kritis / *Critically Endangered* (`CR`).
    #[serde(rename = "CR")]
    Cr,
    /// Genting / *Endangered* (`EN`).
    #[serde(rename = "EN")]
    En,
    /// Rentan / *Vulnerable* (`VU`).
    #[serde(rename = "VU")]
    Vu,
    /// Hampir Terancam / *Near Threatened* (`NT`).
    #[serde(rename = "NT")]
    Nt,
    /// Risiko Rendah / *Least Concern* (`LC`).
    #[serde(rename = "LC")]
    Lc,
    /// Kurang Data / *Data Deficient* (`DD`).
    #[serde(rename = "DD")]
    Dd,
    /// Punah di Alam / *Extinct in the Wild* (`EW`).
    #[serde(rename = "EW")]
    Ew,
    /// Punah / *Extinct* (`EX`).
    #[serde(rename = "EX")]
    Ex,
}

impl IucnStatus {
    /// Mengembalikan kode IUCN baku dalam huruf kapital.
    ///
    /// # Argumen
    ///
    /// * `self` - Varian status IUCN.
    ///
    /// # Nilai Kembalian
    ///
    /// Irisan string statis seperti `"CR"` atau `"EN"`.
    ///
    /// # Contoh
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
    /// Menulis kode IUCN baku ke formatter.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

    /// Mem-parse kode IUCN baku (tidak peka huruf besar/kecil) menjadi [`IucnStatus`].
    ///
    /// # Argumen
    ///
    /// * `raw` - String kandidat kode IUCN (mis. `"CR"`, `"en"`).
    ///
    /// # Nilai Kembalian
    ///
    /// `Ok(IucnStatus)` jika kode valid, atau `Err(ParseEnumError)` jika tidak dikenali.
    ///
    /// # Contoh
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

/// Kategori lampiran perdagangan internasional CITES.
///
/// Dipilih `enum` (*sum type*) karena klasifikasi CITES terbatas pada 4 nilai baku,
/// sehingga nilai bebas atau placeholder (`"-"`) tidak dapat masuk sebagai status sah.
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
    /// Tidak terdaftar dalam CITES (`Not Listed`).
    #[serde(rename = "Not Listed")]
    NotListed,
}

impl CitesAppendix {
    /// Mengembalikan label CITES baku yang tersimpan di database.
    ///
    /// # Argumen
    ///
    /// * `self` - Varian lampiran CITES.
    ///
    /// # Nilai Kembalian
    ///
    /// Irisan string statis seperti `"Appendix I"` atau `"Not Listed"`.
    ///
    /// # Contoh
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
    /// Menulis label CITES baku ke formatter.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

    /// Mem-parse label CITES baku (tidak peka huruf besar/kecil) menjadi [`CitesAppendix`].
    ///
    /// # Argumen
    ///
    /// * `raw` - String kandidat CITES (mis. `"Appendix I"`, `"Not Listed"`).
    ///
    /// # Nilai Kembalian
    ///
    /// `Ok(CitesAppendix)` jika dikenali, atau `Err(ParseEnumError)` untuk placeholder/tidak dikenal.
    ///
    /// # Contoh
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

/// Status perlindungan nasional Indonesia berdasarkan PermenLHK P.106.
///
/// Dipilih `enum` (*sum type*) karena status perlindungan hanya memiliki dua
/// kemungkinan biner yang saling eksklusif (`Dilindungi` atau `TidakDilindungi`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProtectionStatus {
    /// Dilindungi secara nasional (`Dilindungi`).
    #[serde(rename = "Dilindungi")]
    Dilindungi,
    /// Tidak dilindungi secara nasional (`Tidak Dilindungi`, di DB juga tersimpan sebagai `"Bebas"`).
    #[serde(rename = "Tidak Dilindungi")]
    TidakDilindungi,
}

impl ProtectionStatus {
    /// Mengembalikan label baku status perlindungan P.106.
    ///
    /// # Argumen
    ///
    /// * `self` - Varian status perlindungan.
    ///
    /// # Nilai Kembalian
    ///
    /// `"Dilindungi"` atau `"Tidak Dilindungi"`.
    ///
    /// # Contoh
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
    /// Menulis label baku status perlindungan P.106 ke formatter.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

    /// Mem-parse nilai P.106 menjadi [`ProtectionStatus`].
    ///
    /// Menerima bentuk baku `"Tidak Dilindungi"` sekaligus `"Bebas"` (nilai kolom
    /// `repository_species.p106` pada PostgreSQL Django).
    ///
    /// # Argumen
    ///
    /// * `raw` - String kandidat status perlindungan.
    ///
    /// # Nilai Kembalian
    ///
    /// `Ok(ProtectionStatus)` jika valid, atau `Err(ParseEnumError)` jika tidak dikenali.
    ///
    /// # Contoh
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

/// Klasifikasi asal geografis spesies.
///
/// Dipilih `enum` (*sum type*) karena kategori asal spesies bersifat tertutup
/// (4 nilai baku yang selaras dengan kolom `type` di PostgreSQL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpeciesOrigin {
    /// Endemik wilayah tertentu (`Endemic`).
    #[serde(rename = "Endemic")]
    Endemic,
    /// Spesies asli wilayah (`Native`).
    #[serde(rename = "Native")]
    Native,
    /// Spesies introduksi (`Introduced`).
    #[serde(rename = "Introduced")]
    Introduced,
    /// Spesies invasif (`Invasive`).
    #[serde(rename = "Invasive")]
    Invasive,
}

impl SpeciesOrigin {
    /// Mengembalikan label baku asal spesies.
    ///
    /// # Argumen
    ///
    /// * `self` - Varian asal spesies.
    ///
    /// # Nilai Kembalian
    ///
    /// Irisan string statis seperti `"Endemic"` atau `"Native"`.
    ///
    /// # Contoh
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
    /// Menulis label baku asal spesies ke formatter.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

    /// Mem-parse kategori asal spesies (tidak peka huruf besar/kecil) menjadi [`SpeciesOrigin`].
    ///
    /// # Argumen
    ///
    /// * `raw` - String kandidat asal spesies.
    ///
    /// # Nilai Kembalian
    ///
    /// `Ok(SpeciesOrigin)` jika valid, atau `Err(ParseEnumError)` jika tidak dikenali.
    ///
    /// # Contoh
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

/// Himpunan tertutup kingdom biologi yang didukung portal KalimantanBio.
///
/// Dipilih `enum` (*sum type*) karena portal hanya mengelola 3 kingdom tetap
/// (`Animalia`, `Plantae`, `Fungi`), sehingga perbandingan taksonomi tingkat kingdom aman di compile-time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kingdom {
    /// Hewan (`Animalia`).
    #[serde(rename = "Animalia")]
    Animalia,
    /// Tumbuhan (`Plantae`).
    #[serde(rename = "Plantae")]
    Plantae,
    /// Jamur (`Fungi`).
    #[serde(rename = "Fungi")]
    Fungi,
}

impl Kingdom {
    /// Mengembalikan nama ilmiah baku untuk kingdom.
    ///
    /// # Argumen
    ///
    /// * `self` - Varian kingdom.
    ///
    /// # Nilai Kembalian
    ///
    /// `"Animalia"`, `"Plantae"`, atau `"Fungi"`.
    ///
    /// # Contoh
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
    /// Menulis nama baku kingdom ke formatter.
    ///
    /// # Argumen
    ///
    /// * `f` - Formatter tujuan.
    ///
    /// # Nilai Kembalian
    ///
    /// [`fmt::Result`] yang menandakan keberhasilan penulisan teks.
    ///
    /// # Contoh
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

    /// Mem-parse nama kingdom baku (tidak peka huruf besar/kecil) menjadi [`Kingdom`].
    ///
    /// # Argumen
    ///
    /// * `raw` - String kandidat nama kingdom.
    ///
    /// # Nilai Kembalian
    ///
    /// `Ok(Kingdom)` jika dikenali, atau `Err(ParseEnumError)` jika tidak valid.
    ///
    /// # Contoh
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

/// Kriteria terstruktur hasil parsing kueri untuk tahap penyaringan dan penilaian.
///
/// Dipilih `struct` (*product type*) karena satu kueri pengguna dapat membawa banyak
/// kriteria filter secara bersamaan (misalnya teks bebas, kingdom, kelas, dan status IUCN).
/// Field taksonomi `class`–`genus` tetap memakai `Option<String>` karena himpunannya terbuka dari DB.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryFilters {
    /// Kata kunci teks bebas untuk dicocokkan ke nama ilmiah, nama umum, dan deskripsi.
    pub free_text: Vec<String>,
    /// Filter opsional untuk ID kingdom taksonomi.
    pub kingdom_id: Option<u64>,
    /// Filter opsional untuk ID kelas taksonomi.
    pub class_id: Option<u64>,
    /// Filter opsional untuk kingdom taksonomi (enum domain tertutup).
    pub kingdom: Option<Kingdom>,
    /// Filter opsional untuk nama kelas/kategori taksonomi (himpunan terbuka dari DB).
    pub class: Option<String>,
    /// Filter opsional untuk nama ordo taksonomi (himpunan terbuka dari DB).
    pub order: Option<String>,
    /// Filter opsional untuk nama famili taksonomi (himpunan terbuka dari DB).
    pub family: Option<String>,
    /// Filter opsional untuk nama genus taksonomi (himpunan terbuka dari DB).
    pub genus: Option<String>,
    /// Filter opsional untuk status konservasi IUCN Red List.
    pub iucn: Option<IucnStatus>,
    /// Filter opsional untuk lampiran CITES.
    pub cites: Option<CitesAppendix>,
    /// Filter opsional untuk status perlindungan nasional (P.106).
    pub p106: Option<ProtectionStatus>,
    /// Filter opsional untuk kategori asal geografis spesies.
    pub species_type: Option<SpeciesOrigin>,
    /// Filter opsional untuk menampilkan hanya data spesies terverifikasi.
    pub is_verified: Option<bool>,
}

/// Bobot relatif masing-masing dimensi saat menghitung skor relevansi.
///
/// Dipilih `struct` (*product type*) karena konfigurasi bobot selalu menggabungkan
/// tiga komponen bersamaan yang jumlahnya bernilai `1.0` sesuai kontrak
/// [`kalimantanbio_shared::scoring::combine_weighted_scores`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoringWeights {
    /// Bobot relatif untuk skor kecocokan teks bebas (`0.0` sampai `1.0`).
    pub text_weight: f64,
    /// Bobot relatif untuk skor kecocokan taksonomi (`0.0` sampai `1.0`).
    pub taxonomy_weight: f64,
    /// Bobot relatif untuk skor kecocokan status konservasi (`0.0` sampai `1.0`).
    pub conservation_weight: f64,
}

impl Default for ScoringWeights {
    /// Membuat konfigurasi bobot bawaan (50% teks, 30% taksonomi, 20% konservasi).
    ///
    /// # Argumen
    ///
    /// * Tidak ada.
    ///
    /// # Nilai Kembalian
    ///
    /// Struct [`ScoringWeights`] dengan total bobot sebesar `1.0`.
    ///
    /// # Contoh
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

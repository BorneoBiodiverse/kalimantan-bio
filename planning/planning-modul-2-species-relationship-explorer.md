# Planning Function — Modul 2: Species Relationship Explorer

**Mata Kuliah:** Pemrograman Fungsional  
**Bahasa:** Rust  
**Cakupan:** Backend penemuan spesies terkait, perhitungan kekuatan hubungan, penjelasan hubungan, serta penyediaan data jaringan spesies melalui API JSON; termasuk antrean revisi bukti relasi publik (ekstensi §20).

**Teknologi:** Rust untuk domain dan komputasi inti; Axum untuk layanan HTTP/API (unified server).  
**Repository:** Part of KalimantanBio monorepo workspace (`crates/species-relationships`)  
**API Integration:** Production KalimantanBio API (PostgreSQL via shared library)

> **PENTING**: Modul ini menggunakan **Shared Library** (`kalimantanbio-shared`) untuk tipe data dan fungsi umum. Lihat [MASTERPLAN.md](../MASTERPLAN.md) untuk arsitektur lengkap.

**Dasar penyusunan:** Modul 2 dalam spesifikasi KalimantanBio. Model data, formula, batas permintaan, dan kontrak integrasi di bawah merupakan rancangan awal. Pembagian PIC mengikuti keputusan tim yang terdiri dari tiga anggota: Anggota 1 menangani Tahap 1 dan 3, Anggota 2 menangani Tahap 2, serta Anggota 3 menangani Tahap 4 dan 5.

---

## 1. Tujuan Modul

Mengembangkan backend yang menyediakan fungsi dan API untuk menemukan dan menelusuri hubungan antara spesies berdasarkan kesamaan taksonomi, habitat, karakteristik, serta atribut biodiversitas lain yang tersedia. Hasil harus dapat diverifikasi melalui komponen skor dan bukti atribut yang digunakan.

Modul ini bertanggung jawab untuk:

* **Related Species Discovery:** menemukan dan mengurutkan spesies yang memiliki kesamaan dengan spesies pilihan pengguna.
* **Relationship Scoring:** menghitung kekuatan hubungan secara deterministik berdasarkan aturan yang disepakati.
* **Relationship Explanation:** menjelaskan atribut yang sama, kontribusinya terhadap skor, dan keterbatasan data.
* **Interactive Species Network (dukungan backend):** menyediakan node, edge, skor, dan penjelasan melalui JSON agar nantinya dapat digunakan oleh frontend Django. Pergantian spesies pusat dan filter dilakukan melalui parameter permintaan API.
* **Public Evidence Revision (ekstensi §20):** menerima proposal koreksi `habitats`/`characteristics`, memvalidasi kontraknya, dan menerapkan revisi yang disetujui secara murni ke snapshot baru.

### Batasan Modul

Modul ini **tidak bertanggung jawab** terhadap:

* Pemilihan framework frontend dan rendering visual graf (tanggung jawab Django frontend dan visualizer client-side seperti Cytoscape.js/D3.js di template Django).
* Pencarian bahasa alami dan rekomendasi kueri pada Modul 1.
* Pohon taksonomi lengkap serta analisis cakupan taksonomi pada Modul 3.
* Tabel perbandingan banyak spesies dan analisis ciri pembeda lengkap pada Modul 4.
* Penemuan publikasi dan pengelolaan sitasi pada Modul 5.
* Pengumpulan data, verifikasi biologis data sumber, atau penyelesaian sinonim otomatis; modul menerima data yang telah dikurasi.
* Inferensi hubungan predator–mangsa, simbiosis, sebab-akibat ekologis, atau pohon filogenetik dari kesamaan atribut saja.

**Ruang lingkup versi awal:** tiga dimensi skor, yaitu taksonomi, habitat, dan karakteristik terstruktur. Data jaringan awal berupa satu spesies pusat dengan tetangga terpilih; permintaan API berikutnya dapat menggunakan ID tetangga sebagai pusat baru.

**Ekstensi revisi bukti publik (v1):** pengguna anonim dapat mengusulkan koreksi terhadap dua field bukti yang bersifat himpunan, yaitu `habitats` dan `characteristics`. Proposal masuk antrean moderasi; pemilik data menyetujui atau menolak. Revisi yang disetujui diterapkan oleh fungsi murni ke snapshot baru, lalu pipeline menghitung ulang skor, edge, dan penjelasan. Rancangan lengkap ekstensi ini ada pada §20.

**Non-tujuan ekstensi revisi (v1):**

* Revisi taksonomi (genus/famili) yang mengubah hierarki Django; hanya dua field himpunan bukti yang dapat direvisi.
* Write-back ke PostgreSQL Django; log revisi Axum menjadi system of record untuk koreksi komunitas pada v1 (lihat §20.8).
* Bobot skor per pengguna, akun pengusul, notifikasi e-mail, atau penyuntingan proposal setelah dikirim.
* Rate limiting di Axum; kontrol spam berada di lapisan form Django (§20.7).

---

## 2. Shared Library Integration

Modul ini menggunakan **shared library** (`kalimantanbio-shared`) untuk tipe data dan fungsi umum yang digunakan bersama dengan modul lain.

### 2.1 Shared Types Used

```rust
use kalimantanbio_shared::core::{Species, Taxonomy};
```

**Species** dan **Taxonomy** adalah tipe standar yang digunakan oleh semua modul. Definisi lengkap ada di shared library.

### 2.2 Shared Functions Used

#### From `taxonomy` module:
```rust
use kalimantanbio_shared::taxonomy::calculate_taxonomy_similarity;
```

- `calculate_taxonomy_similarity(a: &Taxonomy, b: &Taxonomy) -> f64` - Menghitung skor kesamaan taksonomi (0.0-1.0)

**Digunakan di**: Tahap 2 (Ekstraksi Bukti dan Scoring)

#### From `collections` module:
```rust
use kalimantanbio_shared::collections::jaccard_similarity;
```

- `jaccard_similarity<T>(a: &HashSet<T>, b: &HashSet<T>) -> f64` - Menghitung Jaccard similarity untuk habitat/karakteristik

**Digunakan di**: Tahap 2 (Ekstraksi Bukti dan Scoring)

#### From `scoring` module:
```rust
use kalimantanbio_shared::scoring::combine_weighted_scores;
```

- `combine_weighted_scores(scores: &[(f64, f64)]) -> f64` - Menggabungkan skor dengan bobot

**Digunakan di**: Tahap 2 (Relationship Scoring)

#### From `validation` module:
```rust
use kalimantanbio_shared::validation::{validate_score_range, validate_weights_sum_to_one};
```

- `validate_score_range(score: f64, min: f64, max: f64) -> Result<(), ValidationError>` - Validasi skor dalam range
- `validate_weights_sum_to_one(weights: &[f64], tolerance: f64) -> Result<(), ValidationError>` - Validasi bobot

**Digunakan di**: Tahap 1 (Validasi dan Normalisasi)

#### From `db` module:
```rust
use kalimantanbio_shared::db::{create_pool, fetch_all_species, fetch_species_by_id};
```

- `create_pool(database_url: &str) -> Result<Pool<Postgres>>` - Membuat connection pool
- `fetch_all_species(pool: &Pool<Postgres>) -> Result<Vec<Species>>` - Fetch semua spesies
- `fetch_species_by_id(pool: &Pool<Postgres>, id: u64) -> Result<Option<Species>>` - Fetch spesies by ID

**Digunakan di**: Tahap 5 (Integrasi API Axum)

#### From `text` module:
```rust
use kalimantanbio_shared::text::normalize_text;
```

- `normalize_text(input: &str) -> String` - Menormalkan spasi dan huruf kecil pada label.

**Digunakan di**: Ekstensi revisi (§20.5) untuk menormalkan nilai proposal sebelum validasi dan penyimpanan.

> **Catatan implementasi:** `sanitize_label` pada shared masih berupa stub; ekstensi revisi hanya memakai `normalize_text` dan tidak boleh memanggil `sanitize_label` sampai fungsi tersebut diimplementasikan.

### 2.3 Module-Specific Types

Modul ini mendefinisikan tipe tambahan yang spesifik untuk relationship exploration:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeKind { Taxonomy, Habitat, Characteristic }

#[derive(Debug, Clone)]
struct ScoreWeights {
    taxonomy: f64,
    habitat: f64,
    characteristic: f64,
}

#[derive(Debug, Clone)]
struct RelationshipQuery {
    species_id: u64,
    min_score: f64,
    limit: usize,
    required_basis: Option<AttributeKind>,
}

#[derive(Debug, Clone)]
struct AttributeEvidence {
    attribute: AttributeKind,
    similarity: Option<f64>,
    shared_values: Vec<String>,
}

#[derive(Debug, Clone)]
struct RelationshipScore {
    total: f64,
    coverage: f64,
    evidence: Vec<AttributeEvidence>,
}

#[derive(Debug, Clone)]
struct RelatedSpecies {
    species: Species,
    score: RelationshipScore,
    explanations: Vec<String>,
}

#[derive(Debug, Clone)]
struct NetworkNode {
    id: u64,
    label: String,
    is_center: bool,
}

#[derive(Debug, Clone)]
struct NetworkEdge {
    source: u64,
    target: u64,
    score: RelationshipScore,
    explanations: Vec<String>,
}

#[derive(Debug, Clone)]
struct SpeciesNetwork {
    nodes: Vec<NetworkNode>,
    edges: Vec<NetworkEdge>,
}

#[derive(Debug, Clone)]
struct ExplorerResult {
    center_id: u64,
    related: Vec<RelatedSpecies>,
    network: SpeciesNetwork,
    weights: ScoreWeights,
    scoring_version: String,
}
```

### 2.4 Cargo.toml Dependency

```toml
[dependencies]
kalimantanbio-shared = { path = "../shared" }
serde = { workspace = true }
tokio = { workspace = true }
```

### 2.5 Integration Example

```rust
use kalimantanbio_shared::{
    core::{Species, Taxonomy},
    taxonomy::calculate_taxonomy_similarity,
    collections::jaccard_similarity,
    scoring::combine_weighted_scores,
    validation::validate_weights_sum_to_one,
};
use std::collections::HashSet;

pub fn calculate_relationship(
    a: &Species,
    b: &Species,
    habitats_a: &HashSet<String>,
    habitats_b: &HashSet<String>,
    weights: &ScoreWeights,
) -> Result<RelationshipScore, ValidationError> {
    // Validasi bobot menggunakan shared library
    validate_weights_sum_to_one(
        &[weights.taxonomy, weights.habitat, weights.characteristic],
        1e-9
    )?;
    
    // Hitung skor taksonomi menggunakan shared library
    let taxonomy_score = calculate_taxonomy_similarity(&a.taxonomy, &b.taxonomy);
    
    // Hitung skor habitat menggunakan shared library
    let habitat_score = jaccard_similarity(habitats_a, habitats_b);
    
    // Gabungkan skor menggunakan shared library
    let total = combine_weighted_scores(&[
        (taxonomy_score, weights.taxonomy),
        (habitat_score, weights.habitat),
    ]);
    
    // Build RelationshipScore (module-specific)
    Ok(RelationshipScore {
        total,
        coverage: calculate_coverage(&weights, &[taxonomy_score, habitat_score]),
        evidence: collect_evidence(a, b),
    })
}
```

---

## 3. Struktur Data (Domain Model)

### 3.1 Tipe dari Shared Library

Modul ini menggunakan `Species` dan `Taxonomy` dari shared library. Lihat [MASTERPLAN.md](../MASTERPLAN.md) untuk definisi lengkap.

> **Catatan:** Struktur data sudah distandardisasi di shared library dan digunakan oleh semua modul. Tidak boleh ada modifikasi pada tipe ini tanpa koordinasi dengan project lead.

### 3.2 Module-Specific Types

Tipe berikut spesifik untuk Modul 2 dan didefinisikan di crate ini:

```rust
#[derive(Debug, Clone)]
struct RelatedSpecies {
    species: Species,
    score: RelationshipScore,
    explanations: Vec<String>,
}

#[derive(Debug, Clone)]
struct NetworkNode {
    id: SpeciesId,
    label: String,
    is_center: bool,
}

#[derive(Debug, Clone)]
struct NetworkEdge {
    source: SpeciesId,
    target: SpeciesId,
    score: RelationshipScore,
    explanations: Vec<String>,
}

#[derive(Debug, Clone)]
struct SpeciesNetwork {
    nodes: Vec<NetworkNode>,
    edges: Vec<NetworkEdge>,
}

#[derive(Debug, Clone)]
struct ExplorerResult {
    center_id: SpeciesId,
    related: Vec<RelatedSpecies>,
    network: SpeciesNetwork,
    weights: ScoreWeights,
    scoring_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ExplorerError {
    InvalidQuery(String),
    InvalidWeights,
    InvalidDataset(String),
    SpeciesNotFound(SpeciesId),
}
```

> **Catatan:** Struktur data perlu disepakati seluruh anggota sebelum implementasi. `HashSet` dipilih untuk menghapus duplikasi; urutan nilai pada bukti dijamin melalui pengurutan eksplisit (`shared_values`), sehingga hasil tetap deterministik. Nilai `None` dan himpunan kosong menandakan data belum tersedia untuk perbandingan, bukan bukti bahwa atribut tersebut tidak dimiliki spesies.

### Data yang Digunakan

| Data | Tipe | Deskripsi |
| --- | --- | --- |
| `Species.id` | `String` | ID stabil dari repository; wajib unik dan tidak kosong. |
| `scientific_name` | `String` | Nama ilmiah untuk label; wajib tidak kosong dan kapitalisasi tampilannya dipertahankan. |
| `taxonomy` | `Taxonomy` | Ordo, famili, dan genus opsional; dibandingkan pada tingkat yang sama. |
| `habitats` | `HashSet<String>` | Label habitat dari kosakata terkendali pada field kanonik `Species.habitats`; himpunan kosong berarti tidak tersedia. |
| `characteristics` | `HashSet<String>` | Karakteristik terstruktur, misalnya `growth_form:tree`, pada field kanonik `Species.characteristics`; bukan pencocokan bebas seluruh paragraf. |
| `min_score` | `f64` | Ambang inklusif dalam rentang 0–1; default adapter `0.20`. |
| `limit` | `usize` | Maksimal tetangga yang dikembalikan; default `10`, rentang `1..=50`. |
| `required_basis` | `Option<AttributeKind>` | Jika diisi, kandidat harus memiliki similarity positif pada dimensi tersebut. |
| `ScoreWeights` | Tiga `f64` | Usulan bobot taksonomi `0.50`, habitat `0.30`, karakteristik `0.20`. |
| `similarity` | `Option<f64>` | `Some(0.0)` berarti dapat dibandingkan tetapi tidak cocok; `None` berarti tidak dapat dibandingkan. |
| `shared_values` | `Vec<String>` | Bukti kesamaan terurut; taksonomi memakai label tingkat, misalnya `genus:genus-a`. |
| `total` | `f64` | Skor kesamaan gabungan 0–1; bukan probabilitas hubungan biologis. |
| `coverage` | `f64` | Proporsi bobot dimensi yang dapat dibandingkan; bukan ukuran keyakinan statistik. |
| `scoring_version` | `String` | Versi aturan, misalnya `relationship-v1`, untuk reproduksi hasil. |

### 3.3 Tipe Revisi (Ekstensi)

Ekstensi revisi menambahkan tipe berikut ke `types.rs`. Nama variant diserialisasi agar sesuai kontrak JSON: field menjadi `habitats`/`characteristics`, action menjadi `add`/`remove`, dan status menjadi `pending`/`approved`/`rejected`.

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevisionField {
    #[serde(rename = "habitats")]
    Habitat,
    #[serde(rename = "characteristics")]
    Characteristic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevisionAction { Add, Remove }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevisionStatus { Pending, Approved, Rejected }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelationshipRevision {
    pub id: u64,
    pub species_id: u64,
    pub field: RevisionField,
    pub action: RevisionAction,
    pub value: String,
    pub reason: String,
    pub citation_url: Option<String>,
    pub status: RevisionStatus,
    pub submitted_at: Option<u64>,
    pub reviewed_at: Option<u64>,
    pub review_note: Option<String>,
}
```

| Field | Tipe | Aturan |
| --- | --- | --- |
| `id` | `u64` | ID monotonik yang diberikan adapter; unik dan positif. |
| `species_id` | `u64` | Spesies target; harus ada pada snapshot saat validasi. |
| `field` | `RevisionField` | Hanya `habitats` atau `characteristics`. |
| `action` | `RevisionAction` | `add` menyisipkan nilai; `remove` menghapus nilai. |
| `value` | `String` | Hasil `normalize_text`; 1–80 karakter. Untuk karakteristik, UI menyarankan bentuk `key:value`, tetapi API hanya memvalidasi panjang. |
| `reason` | `String` | Alasan publik; 10–500 karakter setelah trim. |
| `citation_url` | `Option<String>` | Opsional; harus diawali `http://` atau `https://` dan maksimal 300 karakter. |
| `status` | `RevisionStatus` | `pending` → `approved` atau `rejected`; transisi lain ditolak. |
| `submitted_at` | `Option<u64>` | Unix detik; dicap oleh adapter api-server, bukan domain. |
| `reviewed_at` | `Option<u64>` | Unix detik keputusan owner; dicap oleh adapter. |
| `review_note` | `Option<String>` | Catatan opsional saat penolakan. |

`ExplorerError` juga mendapat dua variant: `InvalidRevision(String)` untuk pelanggaran kontrak/transisi, dan `RevisionNotFound(u64)` untuk ID revisi yang tidak ada.

---

## 4. Tahap 1 — Validasi dan Normalisasi Data

Menyiapkan snapshot spesies menjadi input konsisten. Fungsi inti menerima data melalui parameter; pembacaan database atau berkas dilakukan adapter.

| Fungsi | Signature | Deskripsi |
| --- | --- | --- |
| `normalize_species` | `fn normalize_species(species: &Species) -> Species` | **MODULE-SPECIFIC**: Membuat salinan dengan label atribut yang di-trim, huruf kecil, spasi berlebih dirapikan, dan nilai kosong dihapus. ID tetap dipertahankan. |
| `prepare_species` | `fn prepare_species(input: &[Species]) -> Result<Vec<Species>, ExplorerError>` | **MODULE-SPECIFIC**: Menormalisasi semua record dan memvalidasi ID unik, ID tanpa spasi tepi, serta nama ilmiah tidak kosong. Dataset kosong tetap valid. |
| `validate_query` | `fn validate_query(query: &RelationshipQuery) -> Result<(), ExplorerError>` | **MODULE-SPECIFIC**: Memeriksa ID tidak kosong, skor finite pada 0–1, dan limit 1–50. |
| `validate_weights` | `fn validate_weights(weights: &ScoreWeights) -> Result<(), ExplorerError>` | **Uses SHARED `validate_weights_sum_to_one` / `validate_score_range`**: Memastikan semua bobot finite, nonnegatif, dan jumlahnya 1 dengan toleransi `1e-9`. |
| `find_species` | `fn find_species<'a>(species: &'a [Species], id: &str) -> Result<&'a Species, ExplorerError>` | **MODULE-SPECIFIC**: Mengambil spesies pusat berdasarkan ID atau menghasilkan `SpeciesNotFound`. |

Normalisasi tidak menerjemahkan istilah atau menyimpulkan sinonim. Pemetaan label lintas sumber menjadi tanggung jawab adapter/kurasi data dan harus terdokumentasi. Taksonomi yang diketahui bertentangan perlu ditandai saat kurasi; pemeriksaan string dalam modul tidak membuktikan validitas biologisnya.

**Person in Charge:** **Anggota 1 — Domain dan validasi (nama menyusul; juga menangani Tahap 3).**

---

## 5. Tahap 2 — Ekstraksi Bukti dan Relationship Scoring

Membandingkan setiap kandidat terhadap spesies pusat. Semua skor dihitung dari data hasil normalisasi dan aturan eksplisit.

| Fungsi | Signature | Deskripsi |
| --- | --- | --- |
| `taxonomy_evidence` | `fn taxonomy_evidence(a: &Taxonomy, b: &Taxonomy) -> AttributeEvidence` | **Uses SHARED `calculate_taxonomy_similarity`**: Mengambil kesamaan pada tingkat ordo, famili, dan genus serta nilai taksonomi tertinggi yang cocok. |
| `set_evidence` | `fn set_evidence(kind: AttributeKind, a: &HashSet<String>, b: &HashSet<String>) -> AttributeEvidence` | **Uses SHARED `jaccard_similarity` / `set_intersection`**: Menghitung Jaccard dan irisan nilai (terurut) untuk habitat atau karakteristik. |
| `collect_evidence` | `fn collect_evidence(a: &Species, b: &Species) -> Vec<AttributeEvidence>` | **MODULE-SPECIFIC**: Menghasilkan tepat satu bukti per dimensi, berurutan taksonomi, habitat, karakteristik. |
| `score_evidence` | `fn score_evidence(evidence: &[AttributeEvidence], weights: &ScoreWeights) -> RelationshipScore` | **Uses SHARED `combine_weighted_scores`**: Menggabungkan similarity dan coverage memakai bobot yang telah divalidasi. `calculate_relationship` publik (§17.2) memvalidasi bobot lalu mengomposisikan fungsi ini. |

### Aturan Scoring Awal

**Taksonomi:** hanya bandingkan tingkat yang memiliki nilai pada kedua spesies. Gunakan nilai tertinggi dari tingkat yang cocok, tanpa penjumlahan antar-tingkat.

| Kesamaan yang ditemukan | Similarity taksonomi |
| --- | --- |
| Genus sama | `1.00` |
| Famili sama, tanpa genus yang cocok | `0.60` |
| Ordo sama, tanpa famili/genus yang cocok | `0.30` |
| Ada tingkat yang dapat dibandingkan, seluruhnya berbeda | `0.00` |
| Tidak ada tingkat yang tersedia pada kedua spesies | `None` |

Jika satu genus tidak diketahui tetapi famili sama, similarity adalah `0.60`; penjelasan menyebut famili yang sama dan tidak menyatakan genus berbeda. Bukti menyimpan semua tingkat yang cocok, meskipun nilai skor menggunakan tingkat tertinggi saja.

**Habitat dan karakteristik:** gunakan Jaccard, yaitu jumlah nilai dalam irisan dibagi jumlah nilai dalam gabungan. Jika salah satu himpunan kosong, similarity adalah `None`. Jika keduanya terisi tetapi tidak beririsan, similarity adalah `Some(0.0)`.

**Skor total:** `S = 0.50 × T + 0.30 × H + 0.20 × C`, menggunakan bobot default. Kontribusi dimensi dengan similarity `None` adalah nol. Bobot tetap dipertahankan dan tidak dinormalisasi ulang pada data yang tersedia, agar satu kesamaan dari data yang sangat terbatas tidak otomatis menghasilkan skor maksimum.

**Coverage:** jumlah bobot dimensi dengan similarity `Some(...)`. Jika hanya taksonomi dapat dibandingkan, coverage adalah `0.50`. Skor total yang lebih rendah akibat data kosong harus dijelaskan sebagai keterbatasan bukti, bukan kepastian bahwa spesies tidak berkaitan. Coverage ini mengukur ketersediaan dimensi, bukan kelengkapan seluruh tingkat taksonomi.

Skor disimpan tanpa pembulatan untuk filter dan ranking. Pembulatan hanya untuk tampilan. Bobot nol diperbolehkan, tetapi dimensi tersebut tidak berkontribusi pada skor maupun coverage. Nilai bobot ditetapkan konfigurasi server dan dikembalikan dalam hasil.

**Person in Charge:** **Anggota 2 — Bukti dan scoring (nama menyusul).**

---

## 6. Tahap 3 — Discovery, Ranking, dan Penjelasan Hubungan

Menghasilkan rekomendasi spesies terkait beserta alasan yang bisa ditelusuri kembali ke atribut input.

| Fungsi | Signature | Deskripsi |
| --- | --- | --- |
| `candidate_species` | `fn candidate_species<'a>(all: &'a [Species], center_id: &str) -> Vec<&'a Species>` | **MODULE-SPECIFIC**: Mengambil semua spesies selain pusat. Versi awal mengevaluasi semua kandidat agar hasil mudah diverifikasi. |
| `explain_relationship` | `fn explain_relationship(score: &RelationshipScore, weights: &ScoreWeights) -> Vec<String>` | **MODULE-SPECIFIC**: Membentuk penjelasan berbasis template dari nilai bersama, kontribusi berbobot, dan data tidak tersedia. |
| `score_candidates` | `fn score_candidates(center: &Species, candidates: &[&Species], weights: &ScoreWeights) -> Vec<RelatedSpecies>` | **MODULE-SPECIFIC**: Mengomposisikan ekstraksi bukti, perhitungan skor, dan penjelasan untuk setiap kandidat. |
| `rank_related` | `fn rank_related(items: Vec<RelatedSpecies>, query: &RelationshipQuery) -> Vec<RelatedSpecies>` | **Uses SHARED `rank_by_score` / `filter_by_threshold`**: Menyaring, mengurutkan, lalu membatasi hasil sesuai kueri. |

Urutan aturan `rank_related`:

1. Isolasi kingdom terjadi pada `score_candidates`: kandidat hanya dibandingkan bila `kingdom` sama (atau bila salah satu `kingdom` kosong).
2. Simpan kandidat dengan `total > 0` dan `total >= min_score`.
3. Jika `required_basis` terisi, simpan hanya kandidat dengan similarity `Some(value)` dan `value > 0` pada dimensi tersebut.
4. Untuk kueri umum atau `required_basis=taxonomy`, urutkan berdasarkan tier `taxonomic_affinity` (`genus` -> `family` -> `order` -> lainnya), kemudian skor total menurun, lalu ID spesies secara numerik menaik. Untuk `required_basis=habitat` atau `characteristic`, urutkan langsung berdasarkan skor total menurun lalu ID spesies menaik.
5. Ambil maksimal `limit` kandidat setelah seluruh filter diterapkan.

Contoh penjelasan: “Memiliki genus yang sama: genus-a. Kontribusi taksonomi 0,50.” dan “Data habitat belum tersedia pada salah satu atau kedua spesies; dimensi habitat tidak menambah skor.” Penjelasan dibuat deterministik dari bukti terstruktur; tidak membutuhkan model generatif.

**Person in Charge:** **Anggota 1 — Rekomendasi dan penjelasan (nama menyusul; juga menangani Tahap 1).**

---

## 7. Tahap 4 — Pembentukan Data Species Network

Mengubah rekomendasi menjadi struktur graf yang dikembalikan melalui API dan dapat digunakan oleh antarmuka apa pun di tahap berikutnya. Node merepresentasikan spesies dan edge merepresentasikan kesamaan atribut antara pusat dan tetangga.

| Fungsi | Signature | Deskripsi |
| --- | --- | --- |
| `make_node` | `fn make_node(species: &Species, is_center: bool) -> NetworkNode` | **MODULE-SPECIFIC**: Membuat node dengan ID stabil, label nama ilmiah, dan penanda pusat. |
| `make_edge` | `fn make_edge(center_id: &str, related: &RelatedSpecies) -> NetworkEdge` | **MODULE-SPECIFIC**: Membuat edge berisi skor, coverage, bukti, dan penjelasan yang sama dengan hasil discovery. |
| `build_network` | `fn build_network(center: &Species, related: &[RelatedSpecies]) -> SpeciesNetwork` | **MODULE-SPECIFIC**: Menggabungkan satu node pusat, node tetangga unik, dan edge tanpa self-loop atau duplikasi. |
| `assemble_result` | `fn assemble_result(center: &Species, related: Vec<RelatedSpecies>, weights: &ScoreWeights) -> ExplorerResult` | **MODULE-SPECIFIC**: Menyatukan daftar rekomendasi, graf, bobot, dan versi scoring menjadi output modul. |

Kontrak jaringan versi awal:

* Edge bersifat **tidak berarah**. Field `source` dan `target` hanya menentukan endpoint untuk renderer.
* Node pusat selalu hadir, termasuk ketika tidak ada rekomendasi.
* Untuk `k` rekomendasi, hasil berisi `k + 1` node dan `k` edge; maksimum 51 node dan 50 edge.
* Tidak ada edge antartetangga dalam satu respons. Eksplorasi tetangga dilakukan dengan permintaan API baru yang menggunakan ID tetangga tersebut sebagai pusat.
* Respons berisi data domain murni tanpa koordinat layout 2D/3D atau komponen tampilan HTML/CSS. Layout graf (misalnya force-directed layout) dan rendering visual menjadi tanggung jawab client-side di dalam Django template (misalnya menggunakan Cytoscape.js, D3.js, atau Vis.js).

Dukungan minimum backend: perubahan pusat melalui `species_id`, filter melalui `min_score` dan `required_basis`, pembatasan hasil melalui `limit`, serta detail skor dan penjelasan di setiap edge. Klien Django tidak perlu menghitung ulang scoring. Interaksi penjelajahan graf dilakukan dengan memanggil endpoint Axum dengan ID node tetangga yang dipilih melalui Django view/API proxy.

**Person in Charge:** **Anggota 3 — Struktur jaringan dan kontrak output graf (nama menyusul; juga menangani Tahap 5).**

---

## 8. Tahap 5 — Integrasi API Axum dan Pengujian Backend

Menghubungkan fungsi inti Rust dengan API Axum serta menyiapkan bukti bahwa backend berjalan sesuai kontrak untuk dikonsumsi oleh Django client (port 8000). Bentuk endpoint berikut adalah usulan integrasi, belum merupakan endpoint yang telah tersedia. Data spesies dibaca dari production database melalui shared library (`fetch_all_species`, `create_pool`).

### Alur Integrasi Django ⇄ Axum

```mermaid
flowchart TD
    User["User Browser"]
    Django["Django Frontend & API Layer (:8000)"]
    Axum["Axum API Endpoint (:3000)"]
    Pipeline["Core Rust Pipeline (explore_relationships)"]
    Template["Django Template Context (HTML + Cytoscape.js / D3.js)"]

    User -->|"HTTP GET /species/:id/relationships"| Django
    Django -->|"Python HTTP Client (httpx / requests)"| Axum
    Axum -->|"Input snapshot, Query, Weights"| Pipeline
    Pipeline -->|"Result<ExplorerResult, ExplorerError>"| Axum
    Axum -->|"200 OK (ExplorerResult JSON)"| Django
    Django -->|"Context Injection (nodes & edges)"| Template
    Template -->|"Render Interactive Graph"| User
```

| Fungsi / Komponen | Signature / Bentuk | Deskripsi |
| --- | --- | --- |
| Adapter repository | Snapshot `Vec<Species>` dari sumber data repository | **Uses SHARED `fetch_all_species` / `create_pool`**: Memetakan skema penyimpanan ke domain; I/O dan kegagalan sumber data ditangani di luar fungsi murni. |
| API Axum | `GET /api/v1/species/{species_id}/relationships?min_score=0.2&limit=10&required_basis=habitat` | Mem-parse input, menerapkan default, memanggil pipeline, dan mengembalikan JSON `ExplorerResult`. Parameter basis bersifat opsional. |
| API Axum — revisi publik | `POST /api/v1/species/:id/relationships/revisions` | Mengirim proposal revisi bukti (`habitats` / `characteristics`); respons `201` dengan revisi berstatus `pending`. |
| API Axum — revisi publik | `GET /api/v1/species/:id/relationships/revisions` | Menampilkan seluruh revisi spesies tersebut, terbaru lebih dulu. |
| API Axum — revisi owner | `GET /api/v1/revisions?status={pending\|approved\|rejected}` | Antrean moderasi; filter status opsional; memerlukan header `x-owner-key`. |
| API Axum — revisi owner | `POST /api/v1/revisions/:id/approve` | Menyetujui revisi `pending`, menerapkannya ke snapshot, dan mencatat log. |
| API Axum — revisi owner | `POST /api/v1/revisions/:id/reject` | Menolak revisi `pending` dengan catatan opsional. |
| Adapter JSON dan error | DTO request/response serta pemetaan status HTTP | Field mengikuti kontrak domain; enum basis memakai `taxonomy`, `habitat`, atau `characteristic`. |
| Dokumentasi dan demo API | Kontrak JSON serta contoh request/response menggunakan klien HTTP / Django client | Menjelaskan cara memilih pusat, mengubah filter, membaca graf, dan menangani error tanpa ketergantungan langsung pada GUI saat pengujian backend. |
| Integration dan end-to-end tests backend | Fixture tetap serta alur HTTP request → adapter → pipeline Rust → HTTP response | Memverifikasi status HTTP, JSON, dan hasil domain, termasuk permintaan ulang dengan pusat baru. |

Kontrak respons:

| Kondisi | HTTP | Perilaku |
| --- | --- | --- |
| Permintaan valid, ada atau tidak ada rekomendasi | `200` | `ExplorerResult`; hasil kosong tetap memiliki node pusat. |
| Kueri tidak valid atau parameter basis tidak dikenal | `400` | JSON error dengan `code` dan pesan yang dapat ditindaklanjuti. |
| ID pusat tidak ditemukan | `404` | Error `species_not_found`. |
| Data sumber tidak valid atau konfigurasi bobot salah | `500` | Pesan generik kepada pengguna; rincian diagnosis dicatat server. |
| Sumber data tidak tersedia | `503` | Informasi kegagalan sementara; ditangani adapter. |
| Payload revisi tidak valid, transisi status bukan `pending`, atau nilai/reason/citation di luar kontrak | `400` | Error `invalid_revision` dengan pesan yang dapat ditindaklanjuti. |
| Header owner hilang atau tidak cocok pada route owner | `401` | Error `invalid_owner_key`. |
| ID revisi tidak ditemukan | `404` | Error `revision_not_found`. |
| `OWNER_API_KEY` belum dikonfigurasi saat route owner dipanggil | `503` | Error `owner_key_not_configured`. |
| Penulisan log revisi gagal | `500` | Error `revision_log_write_failed`; perubahan di memori dibatalkan. |

> **Detail ekstensi revisi:** payload proposal, siklus hidup status, persistensi log, tipe domain, integrasi `AppState`, UI Django, dan pembagian kerja revisi dijelaskan pada §20. Route dan kode error di atas tetap menjadi bagian kontrak API Modul 2.

Konfigurasi alamat layanan, timeout, dan kredensial mengikuti lingkungan deployment dan tidak ditanam dalam fungsi domain. API mengembalikan status HTTP, hasil kosong, dan error terstruktur secara konsisten. Pengaturan akses lintas origin (CORS) pada Axum dikonfigurasi untuk mengizinkan Django client origin (`http://localhost:8000` pada pengembangan, atau nilai dari variabel `CORS_ORIGIN`).

**Person in Charge:** **Anggota 3 — API Axum, integrasi backend, dan pengujian lintas komponen (nama menyusul; juga menangani Tahap 4).**

> **Catatan:** Setiap PIC tetap bertanggung jawab terhadap unit test fungsi miliknya. Anggota 3 menangani struktur graf, konsistensi output, koneksi data, layanan HTTP, serta pengujian alur backend lengkap. Anggota 1 dan 2 tetap menyiapkan unit test serta mendukung penyelesaian masalah integrasi pada fungsi masing-masing. Kesiapan layanan backend perlu dibuktikan melalui konfigurasi deployment, smoke test pada lingkungan target yang disepakati, dan catatan hasil. Kesiapan integrasi Django frontend serta integrasi halaman repository dievaluasi pada tahap lanjutan; dokumen planning ini tidak menyatakan sistem sudah dideploy.

---

## 9. Komposisi Pipeline Utama

Fungsi berikut merupakan rancangan komposisi domain. Fungsi pendukung harus diimplementasikan sesuai tabel tahap; contoh ini bukan implementasi lengkap aplikasi.

```rust
fn explore_relationships(
    input: &[Species],
    query: &RelationshipQuery,
    weights: &ScoreWeights,
) -> Result<ExplorerResult, ExplorerError> {
    validate_query(query)?;
    validate_weights(weights)?;

    let species = prepare_species(input)?;
    let center = find_species(&species, &query.species_id)?;
    let candidates = candidate_species(&species, &center.id);
    let scored = score_candidates(center, &candidates, weights);
    let related = rank_related(scored, query);

    Ok(assemble_result(center, related, weights))
}
```

Pipeline konseptual:

```mermaid
flowchart TD
    Input["Input: &[Species], &RelationshipQuery, &ScoreWeights"] --> Val["validate_query & validate_weights"]
    Val --> Prep["prepare_species (normalisasi data)"]
    Prep --> Find["find_species (temukan center)"]
    Find --> Cand["candidate_species (filter selain center)"]
    Cand --> Score["score_candidates (bukti, skor, penjelasan)"]
    Score --> Rank["rank_related (filter ambang & basis, urutkan deterministik)"]
    Rank --> Net["assemble_result (build_network: nodes & edges)"]
    Net --> Output["Output: ExplorerResult"]
```

1. Terima snapshot data, kueri, dan bobot.
2. Validasi parameter dan normalisasi data.
3. Temukan spesies pusat serta kandidat selain pusat.
4. Ekstrak kesamaan atribut, hitung skor, dan susun penjelasan.
5. Terapkan filter, ranking deterministik, dan batas hasil.
6. Bentuk graf serta hasil akhir.

Fungsi utama menjadi **entry point** domain dan contoh **function composition**. I/O terjadi sebelum atau sesudah pipeline; pipeline tidak membuka koneksi database, memanggil HTTP, membaca waktu, atau menggunakan state global.

---

## 10. Prinsip Functional Programming yang Perlu Dipegang Tim

### Pure Functions

Input, bobot, dan kueri yang sama harus menghasilkan output yang sama. Fungsi scoring dan penjelasan hanya menggunakan parameter. Pembacaan data, logging, dan pengiriman respons ditempatkan pada adapter.

### Immutability

Gunakan `&Species`, `&[Species]`, dan `&ScoreWeights` untuk data yang hanya dibaca. Normalisasi menghasilkan nilai baru. Pengurutan boleh menggunakan mutasi lokal terhadap vektor yang dimiliki fungsi; tidak boleh mengubah snapshot input atau state bersama.

### Higher-Order Functions

Gunakan iterator untuk transformasi dan agregasi yang sesuai, misalnya:

```rust
let candidates: Vec<&Species> = species
    .iter()
    .filter(|item| item.id != query.species_id)
    .collect();

let nodes: Vec<NetworkNode> = related
    .iter()
    .map(|item| make_node(&item.species, false))
    .collect();
```

Gunakan `.fold()` atau `.sum()` untuk kontribusi skor dan coverage dengan urutan dimensi tetap.

### Function Composition

Pisahkan validasi, ekstraksi bukti, scoring, ranking, penjelasan, dan pembentukan graf. Gunakan `Result` dan operator `?` untuk error yang dapat diprediksi; hindari `unwrap()` pada input pengguna atau data sumber.

Pemilihan pemenang skor seri harus eksplisit, sehingga urutan data dari database tidak mengubah rekomendasi. Dokumentasikan prasyarat fungsi internal, terutama bahwa data dan bobot sudah valid sebelum scoring.

Ekstensi revisi mengikuti prinsip yang sama. `validate_revision`, `apply_revision`, dan `apply_approved_revisions` tidak membaca waktu, berkas, jaringan, atau lock; `apply_revision` menghasilkan `Vec<Species>` baru dan tidak pernah memutasi input. Pengurutan revisi berdasarkan `id` membuat fold deterministik. Pembacaan log, pencapakan waktu, dan penukaran snapshot hanya terjadi di `api-server` (§20.6).

---

## 11. Pembagian Kerja — 3 Anggota

Tim terdiri dari tiga anggota dengan pembagian tahap berikut. Lima tahap dalam template tetap dipertahankan; satu anggota dapat bertanggung jawab atas dua tahap. Nama anggota diisi kemudian.

| Anggota | Tahap yang Dipegang | Fokus Tanggung Jawab |
| --- | --- | --- |
| Anggota 1 | Tahap 1 dan Tahap 3 | Validasi dan normalisasi data; discovery, ranking, dan penjelasan hubungan. |
| Anggota 2 | Tahap 2 | Ekstraksi bukti dan relationship scoring. |
| Anggota 3 | Tahap 4 dan Tahap 5 | Pembentukan data species network; integrasi API Axum dan pengujian backend. |

| # | Tahap | Fungsi / Tanggung Jawab Utama | PIC | Status |
| --- | --- | --- | --- | --- |
| 1 | Validasi dan normalisasi | `normalize_species`, `prepare_species`, `validate_query`, `validate_weights`, `find_species` | Anggota 1 | Belum dimulai |
| 2 | Bukti dan scoring | `taxonomy_evidence`, `set_evidence`, `collect_evidence`, `calculate_relationship` (via shared `calculate_taxonomy_similarity`, `jaccard_similarity`, `combine_weighted_scores`) | Anggota 2 | Belum dimulai |
| 3 | Discovery dan penjelasan | `candidate_species`, `explain_relationship`, `score_candidates`, `rank_related` (via shared `rank_by_score`) | Anggota 1 | Belum dimulai |
| 4 | Data jaringan | `make_node`, `make_edge`, `build_network`, `assemble_result`, kontrak output graf | Anggota 3 | Belum dimulai |
| 5 | Integrasi dan testing backend | `explore_relationships`, adapter data, API Axum, dokumentasi JSON, end-to-end tests backend | Anggota 3 | Belum dimulai |

> **Catatan:** Fungsi `validate_weights_sum_to_one`, `validate_score_range`, `calculate_taxonomy_similarity`, `jaccard_similarity`, `combine_weighted_scores`, dan `rank_by_score` berasal dari **shared library** (`kalimantanbio-shared`) dan **tidak perlu diimplementasikan** di modul ini. Data diambil dari production database melalui `fetch_all_species` (shared library).

### Pembagian Tanggung Jawab

Setiap PIC bertanggung jawab terhadap:

* Implementasi dan dokumentasi fungsi yang ditugaskan.
* Unit test dengan hasil yang dapat dihitung manual.
* Konsistensi signature, tipe data, dan kontrak error.
* Pelaporan perubahan yang memengaruhi komponen lain.
* Penyediaan contoh input/output untuk integrasi dan review dosen.

Urutan ketergantungan kerja: sepakati model, aturan skor, dan fixture terlebih dahulu. Anggota 1 menyiapkan Tahap 1 lalu Tahap 3; Anggota 2 mengerjakan Tahap 2; Anggota 3 menyiapkan Tahap 4 serta kerangka API dan adapter pada Tahap 5. Pekerjaan antaranggota dapat berjalan paralel menggunakan stub dan fixture yang disepakati. Tahap 3 mengonsumsi hasil scoring Tahap 2, sedangkan Tahap 4 mengonsumsi hasil rekomendasi Tahap 3. Setelah kontrak tiap tahap lolos pemeriksaan, Anggota 3 menggabungkan pipeline dan menjalankan pengujian integrasi dengan dukungan Anggota 1 dan 2.

Pekerjaan ekstensi revisi berada di luar lima tahap awal dan dijadwalkan terpisah pada §20.11. Secara ringkas: Anggota 1 memegang validasi dan fungsi murni revisi, Anggota 3 memegang route, `AppState`, dan persistensi log, sedangkan tim portal Django memegang form, panel spesies, dan antrean owner.

---

## 12. Kesepakatan Antaranggota

Sebelum implementasi, seluruh anggota perlu menyepakati:

| Area | Keputusan awal yang harus dikonfirmasi tim |
| --- | --- |
| Identitas spesies | ID repository menjadi kunci; nama ilmiah adalah label, bukan pengganti ID. |
| Domain dan interface | Gunakan tipe serta signature bagian 2–8; semua perubahan ditinjau bersama. |
| Ketersediaan data | Petakan field nyata repository ke tiga dimensi; jangan mengisi nilai biologis dengan tebakan. |
| Normalisasi | Aturan spasi dan huruf kecil untuk label; kosakata habitat/karakteristik disepakati. |
| Data hilang | `None` atau himpunan kosong berarti tidak dapat dibandingkan; dibedakan dari nilai yang tidak cocok. |
| Scoring | Taksonomi bertingkat, Jaccard untuk himpunan, bobot 0.50/0.30/0.20, coverage, dan tanpa normalisasi ulang. |
| Filtering dan ranking | Ambang inklusif, total harus positif, filter basis sebelum limit, skor seri diurutkan berdasarkan ID. |
| Graf | Tidak berarah, satu pusat per respons, tanpa self-loop dan tanpa edge antartetangga. |
| Kontrak API | Nama field, enum basis, default, kode error, dan batas 50 tetangga. |
| Revisi bukti publik | Hanya `habitats`/`characteristics`; status `pending` → `approved`/`rejected`; log JSON Axum menjadi system of record v1; approval tidak menulis balik ke PostgreSQL Django. |
| Reproduksi | Catat versi dataset dan versi scoring bersama hasil demo/pengujian. |
| Pengujian | Fixture sintetis untuk aritmetika dan sampel terkurasi untuk validasi pemetaan data nyata. |
| Produksi backend | Sepakati volume dataset, target waktu respons, lingkungan uji, dan konfigurasi deployment layanan Axum sebelum uji beban. |
| Client Django | Klien terkonfirmasi menggunakan Django (port 8000) yang mengonsumsi Axum REST API (port 3000) melalui HTTP/JSON; tidak menghambat penyelesaian backend Rust yang independen. |

Bobot merupakan heuristik awal yang harus ditinjau dengan dosen atau kurator domain, bukan standar biologis. Jika aturan berubah, perbarui versi scoring, dokumentasi, dan expected output fixture secara bersamaan.

---

## 13. Independensi Modul

Modul ini dikembangkan sebagai komponen independen dalam KalimantanBio.

Prinsip yang digunakan:

* Inti Rust dapat dijalankan dan diuji menggunakan fixture tanpa server Axum, Django client, atau modul lain. Layanan Axum diuji terpisah pada lapisan integrasi HTTP.
* Adapter repository menyediakan data spesies melalui **shared library** (`fetch_all_species`, `create_pool`).
* Modul hanya bergantung pada **shared library** (`kalimantanbio-shared`) untuk tipe data, scoring, dan validasi umum.
* Tidak ada ketergantungan pada implementasi internal Modul 1, 3, 4, atau 5.
* Konvensi ID dan atribut bersama hanya digunakan melalui interface yang disepakati.
* Modul hanya mengekspos **interface publik (`pub fn`)** yang dibutuhkan — lihat Bagian 17.
* Integrasi dengan fitur lain bersifat opsional; contohnya menerima ID hasil pencarian atau membuka detail spesies.

| Komponen | Hubungan dengan Modul 2 |
| --- | --- |
| Shared library (`kalimantanbio-shared`) | Satu-satunya dependency: tipe `Species`/`Taxonomy`, `calculate_taxonomy_similarity`, `jaccard_similarity`, `combine_weighted_scores`, `validate_weights_sum_to_one`, `fetch_all_species`. |
| Repository data spesies | Menyediakan snapshot data melalui adapter yang terpisah dari fungsi inti. |
| Axum | Mengekspos fungsi modul melalui API. |
| Django Frontend & API Gateway (Port 8000) | Konsumen utama API REST Axum (port 3000); meneruskan query pengguna dan merender hasil graf ke antarmuka pengguna. |
| Revision log (`api-server`) | Menyimpan riwayat revisi komunitas; hanya adapter Axum yang membaca/menulisnya, sedangkan domain tetap murni. |
| Modul 1 | Opsional: mengirim ID spesies yang dipilih dari hasil pencarian. |
| Modul 3 | Opsional: membuka informasi taksonomi menggunakan ID/kontrak publik. |
| Modul 4 | Opsional: meneruskan ID spesies untuk perbandingan lebih lanjut. |
| Modul 5 | Opsional: membuka referensi spesies melalui interface publik. |

Tabel tersebut menjelaskan hubungan konseptual dan titik integrasi. Modul lain tidak menjadi prasyarat untuk menjalankan pipeline Modul 2.

---

## 14. Kriteria Selesai Modul

Tahap backend Rust–Axum dianggap selesai apabila:

* [ ] Seluruh fungsi utama telah diimplementasikan sesuai kontrak.
* [ ] Fungsi-fungsi dari **shared library** digunakan, bukan diduplikasi.
* [ ] Setiap fungsi memiliki unit test relevan, termasuk data hilang dan input tidak valid.
* [ ] Pipeline dapat berjalan end-to-end dari spesies pusat hingga rekomendasi dan graf.
* [ ] Skor serta coverage finite dan berada pada rentang 0–1.
* [ ] Bukti dan penjelasan sesuai atribut sumber serta kontribusi skor.
* [ ] Ranking deterministik dan spesies pusat tidak menjadi rekomendasi dirinya sendiri.
* [ ] Filter diterapkan sebelum limit; hasil seri mengikuti urutan ID.
* [ ] Graf memiliki endpoint yang valid, tanpa duplikasi atau self-loop, dan menaati batas ukuran.
* [ ] API mendukung perubahan pusat, filter, dan pembacaan detail edge melalui request/response tanpa GUI.
* [ ] Skor, bukti, penjelasan, dan graf pada JSON API konsisten dengan output pipeline Rust.
* [ ] Tidak terdapat dependency atau state global yang tidak diperlukan.
* [ ] Dokumentasi domain, fungsi, formula, API, dan cara menjalankan modul tersedia.
* [ ] Demo menyertakan fixture, versi data/aturan, expected output, serta catatan hasil pengujian.
* [ ] Modul dapat dijalankan secara independen.
* [ ] Integrasi pipeline Rust–API Axum dan smoke test backend pada lingkungan target yang disepakati berhasil.
* [ ] Pengukuran waktu respons pada volume data yang disepakati memenuhi target tim; hasil dan keterbatasannya dicatat.
* [ ] Dosen dapat menelusuri penerapan functional thinking dari fungsi murni, komposisi pipeline, dan pengujian yang dapat direproduksi.
* [ ] Interface publik (`pub fn explore_relationships`) didefinisikan jelas dan teruji — lihat Bagian 17.
* [ ] Seluruh `pub fn` memiliki dokumentasi rustdoc lengkap.
* [ ] Alur publik submit → pending → approve/reject berjalan, dan approval memicu komputasi ulang relasi.
* [ ] Revisi `approved` bertahan setelah restart Axum melalui fold log saat startup.
* [ ] Route owner menolak request tanpa key yang valid; UI antrean hanya untuk staff/admin/DLH terverifikasi.
* [ ] Kriteria selesai khusus ekstensi revisi pada §20.13 terpenuhi.

---

## 15. Contoh Skenario Pengujian

Semua nama dan atribut berikut **sintetis**, hanya untuk memverifikasi aturan program. Gunakan bobot default `T=0.50`, `H=0.30`, dan `C=0.20`. Perbandingan angka dalam unit test menggunakan toleransi `1e-9`.

### Skenario 1 — Ranking Hubungan dari Data Lengkap

**Input:**

| ID | Nama ilmiah fixture | Ordo | Famili | Genus | Habitat | Karakteristik |
| --- | --- | --- | --- | --- | --- | --- |
| `sp-a` | Species Alpha | order-a | family-a | genus-a | wetland, lowland | woody, evergreen |
| `sp-b` | Species Beta | order-a | family-a | genus-a | wetland | woody, evergreen |
| `sp-c` | Species Gamma | order-a | family-a | genus-b | lowland | woody |
| `sp-d` | Species Delta | order-b | family-b | genus-c | montane | herbaceous |

Kueri: pusat `sp-a`, `min_score=0.20`, `limit=10`, tanpa `required_basis`.

**Expected Output:**

| Kandidat | T | H | C | Perhitungan total | Coverage | Hasil |
| --- | --- | --- | --- | --- | --- | --- |
| `sp-b` | 1.00 | 0.50 | 1.00 | `0.50 + 0.15 + 0.20 = 0.85` | 1.00 | Peringkat 1 |
| `sp-c` | 0.60 | 0.50 | 0.50 | `0.30 + 0.15 + 0.10 = 0.55` | 1.00 | Peringkat 2 |
| `sp-d` | 0.00 | 0.00 | 0.00 | `0.00` | 1.00 | Tidak ditampilkan |

* Urutan rekomendasi adalah `sp-b`, lalu `sp-c`; `sp-a` tidak masuk kandidat.
* Penjelasan `sp-b` mencantumkan genus yang sama, habitat bersama `wetland`, dan karakteristik bersama `evergreen` serta `woody`.
* Graf berisi 3 node (`sp-a`, `sp-b`, `sp-c`) dan 2 edge (`sp-a`–`sp-b`, `sp-a`–`sp-c`).
* Jika `min_score` diubah menjadi `0.60`, hanya `sp-b` yang tersisa.

**Fungsi yang diuji:**

* `collect_evidence` dan `calculate_relationship`.
* `score_candidates`, `rank_related`, dan `explain_relationship`.
* `build_network` dan `explore_relationships`.

---

### Skenario 2 — Data Tidak Lengkap dan Filter Basis

**Input:**

| ID | Ordo | Famili | Genus | Habitat | Karakteristik |
| --- | --- | --- | --- | --- | --- |
| `sp-a` | order-a | family-a | genus-a | wetland | woody |
| `sp-e` | order-a | family-a | genus-a | kosong | kosong |
| `sp-f` | tidak tersedia | tidak tersedia | tidak tersedia | kosong | kosong |

Kueri pertama: pusat `sp-a`, `min_score=0.20`, `limit=10`, tanpa `required_basis`.

**Expected Output:**

* `sp-e`: `T=1.00`, `H=None`, `C=None`; total `0.50`, coverage `0.50`.
* Penjelasan menyebut kesamaan genus dan keterbatasan data habitat/karakteristik. Tidak menyatakan keduanya tidak memiliki habitat atau karakteristik.
* `sp-f`: semua similarity `None`, total `0.00`, coverage `0.00`; tidak direkomendasikan.
* Graf memiliki 2 node dan 1 edge.
* Pada kueri kedua dengan `required_basis=Habitat`, hasil rekomendasi kosong; graf hanya memuat node pusat karena `sp-e` tidak mempunyai bukti kesamaan habitat.

**Fungsi yang diuji:**

* `taxonomy_evidence`, `set_evidence`, dan `calculate_relationship`.
* `rank_related`, `explain_relationship`, dan `build_network`.

---

### Edge Cases

| Case | Input | Expected Result |
| --- | --- | --- |
| Empty input | Dataset kosong; kueri pusat valid | `SpeciesNotFound`, dipetakan ke HTTP 404. |
| Invalid input | ID kosong, skor negatif/di atas 1/non-finite, limit 0/51, atau basis tidak dikenal | Error validasi; HTTP 400 pada adapter. |
| Invalid weights | Bobot negatif, non-finite, atau jumlah bukan 1 di luar toleransi | `InvalidWeights`; tidak menghitung skor. |
| Invalid dataset | ID duplikat atau nama ilmiah kosong | `InvalidDataset`; tidak memilih record secara diam-diam. |
| Unknown center | ID tidak ada pada dataset valid | `SpeciesNotFound`. |
| No matching result | Semua kandidat berskor 0 atau di bawah ambang | Daftar dan edge kosong; node pusat tetap hadir. |
| Only center | Dataset berisi satu spesies | Tidak ada kandidat, hanya node pusat. |
| Multiple matches | Dua kandidat dengan atribut identik dan ID `sp-b`, `sp-c` | Skor sama; urutan `sp-b`, `sp-c` terlepas dari urutan input. |
| Threshold boundary | Skor `0.85`, ambang `0.85` | Kandidat lolos karena batas inklusif. |
| Zero threshold | Skor kandidat `0`, ambang `0` | Tetap dikeluarkan karena tidak ada kontribusi hubungan positif. |
| Partial taxonomy | Genus salah satu spesies kosong, famili keduanya sama | Similarity taksonomi `0.60`; tanpa klaim genus berbeda. |
| Normalization | Habitat ` Wetland ` dan `wetland` pada dua spesies | Menjadi nilai yang sama setelah normalisasi. |
| Symmetry | Tukar posisi A dan B pada perhitungan pasangan | Total dan coverage sama; daftar top-k per pusat tidak harus sama. |
| Limit after filtering | Banyak kandidat dengan sebagian tidak memenuhi basis/ambang | Ambil hingga `limit` dari kandidat yang benar-benar lolos. |
| Network consistency | Ada `k` rekomendasi unik | `k+1` node, `k` edge; setiap endpoint merujuk node yang ada. |

### Skenario 3 — Revisi Bukti dan Komputasi Ulang

**Input:** fixture dengan dua spesies yang memiliki genus sama, misalnya `sp-a` dan `sp-b`, serta himpunan habitat awal yang kosong.

**Langkah dan expected output:**

| Langkah | Aksi | Expected Result |
| --- | --- | --- |
| 1 | `GET /api/v1/species/sp-a/relationships` | Belum ada bukti habitat bersama; skor hanya berasal dari taksonomi. |
| 2 | Submit `add habitats mangrove` untuk `sp-a` dan `sp-b` | Dua revisi berstatus `pending`; data relasi belum berubah. |
| 3 | Approve kedua revisi | Status `approved`; snapshot diganti secara atomik. |
| 4 | `GET /api/v1/species/sp-a/relationships` | Edge `sp-a`–`sp-b` memuat habitat bersama `mangrove` dan skor total naik sesuai bobot habitat. |
| 5 | Submit lalu reject revisi lain | Status `rejected`; respons relasi identik dengan baseline sebelum submit. |
| 6 | Restart Axum dengan log yang sama | Revisi `approved` diterapkan ulang saat startup; hasil relasi tetap memuat `mangrove`. |

**Fungsi yang diuji:** `validate_revision`, `apply_revision`, `apply_approved_revisions`, route `submit/approve/reject`, dan fold log saat startup.

Pengujian integrasi tambahan: kirim permintaan API dengan pusat `sp-a`, lalu permintaan baru dengan pusat `sp-b`. Respons kedua harus memiliki `center_id=sp-b`, node pusat yang sesuai, dan rekomendasi yang dihitung terhadap `sp-b`. Penjelasan serta angka pada edge JSON harus sama dengan hasil pipeline Rust untuk fixture dan kueri tersebut. Alur ini dapat diuji otomatis atau didemonstrasikan menggunakan curl tanpa GUI.

---

## 16. Langkah Selanjutnya

1. Finalisasi dukungan backend untuk empat fitur Modul 2 dan cocokkan field rancangan dengan skema repository nyata.
2. Sepakati domain model, makna data hilang, input/output, dan signature fungsi.
3. Tinjau formula, bobot, coverage, aturan filter, serta istilah penjelasan bersama dosen/kurator.
4. Isi nama tiga PIC sesuai pembagian yang telah ditetapkan: Anggota 1 untuk Tahap 1 dan 3, Anggota 2 untuk Tahap 2, serta Anggota 3 untuk Tahap 4 dan 5.
5. Setiap PIC menyiapkan signature, dokumentasi singkat, dan prasyarat fungsi masing-masing.
6. Review kontrak antartahap sebelum implementasi logika dimulai.
7. Siapkan fixture sintetis dari bagian 14 serta sampel data terkurasi untuk menguji adapter.
8. Implementasikan fungsi sesuai pembagian kerja; gunakan stub yang disepakati untuk pekerjaan paralel.
9. Setiap PIC menjalankan unit test dan mencatat expected output yang dapat dihitung ulang.
10. Gabungkan pipeline Rust, adapter data, API Axum, dan serialisasi data jaringan ke JSON.
11. Lakukan pengujian end-to-end backend dari request HTTP hingga response JSON, pemeriksaan keterbatasan data, serta pengukuran performa dengan volume dan target yang disepakati.
12. Dokumentasikan hasil, versi dataset/scoring, cara menjalankan, contoh API, dan demonstrasi penerapan functional programming.
13. Review kriteria selesai backend bersama tim dan dosen, lalu verifikasi layanan Axum pada lingkungan target sesuai proses proyek.
14. Pada tahap lanjutan, implementasikan integrasi dengan Django frontend (views, template rendering dengan visualizer graf seperti Cytoscape.js/D3.js, dan penanganan parameter URL) untuk menghubungkan layanan Axum ke antarmuka pengguna KalimantanBio; integrasi ini tidak menjadi prasyarat penyelesaian backend Rust.
15. Implementasikan panel revisi pada halaman spesies, form proposal, dan antrean review owner di portal Django sesuai §20.7.
16. Jalankan smoke test browser untuk alur submit → approve → komputasi ulang, lalu siapkan bukti rubrik dan PR draft sesuai §20.11.

---

## 17. Interface Publik & Komunikasi Antar Modul

Bagian ini menjelaskan batas `mod` dan `pub fn` Modul 2 sebagai bukti pemenuhan aspek **Komunikasi Antar Module** pada rubrik penilaian (40%).

### 17.1 Batas Modul (Owns / Does Not Own / Internal / Public)

| Aspek | Isi |
| --- | --- |
| **Owns** | Ekstraksi bukti kesamaan, relationship scoring, discovery/ranking, penjelasan hubungan, dan pembentukan data species network. |
| **Does Not Own** | Data spesies/taksonomi (shared library), pencarian spesies (M1), hierarki taksonomi mendalam (M3), perbandingan detail (M4), publikasi ilmiah (M5). |
| **Internal** | `normalize_species`, `prepare_species`, `validate_query`, `validate_weights`, `find_species`, `taxonomy_evidence`, `set_evidence`, `collect_evidence`, `candidate_species`, `explain_relationship`, `score_candidates`, `make_node`, `make_edge`, `build_network`, `assemble_result`. |
| **Publicly Exposes** | `explore_relationships` (main), `calculate_relationship` (pasangan, opsional), serta `validate_revision`, `apply_revision`, `apply_approved_revisions` (validasi proposal revisi dan aplikasi snapshot murni) — kapabilitas yang dapat digunakan Axum handler maupun modul lain. |

### 17.2 Fungsi Publik (`pub fn`) — Modul 2

| `pub fn` | Provider | Consumer Potensial | Purpose | Input | Output | Why Needed |
| --- | --- | --- | --- | --- | --- | --- |
| `explore_relationships` | Modul 2 | Axum handler `/api/v1/species/:id/relationships`; opsional M1 (melanjutkan dari hasil pencarian) | Pipeline utama: validasi → bukti → skor → ranking → network | snapshot `&[Species]`, `&RelationshipQuery`, `&ScoreWeights` | `Result<ExplorerResult, ExplorerError>` | Kapabilitas utama modul untuk aplikasi dan modul lain. |
| `calculate_relationship` *(skor pasangan)* | Modul 2 | Internal pipeline; opsional kapabilitas publik | Menghitung skor kesamaan dua spesies | dua spesies + bobot | `RelationshipScore` | Memisahkan hitungan inti agar dapat diuji dan digunakan ulang. |
| `validate_revision` | Modul 2 | Axum revision handlers (`submit_revision`) | Memvalidasi proposal revisi bukti relasi terhadap snapshot | `&RelationshipRevision`, `&[Species]` | `Result<(), ExplorerError>` | Kontrak validasi tetap murni dan dapat diuji terpisah dari HTTP. |
| `apply_revision` | Modul 2 | Axum revision handlers (`approve_revision`) | Menghasilkan snapshot baru dengan satu revisi diterapkan | `&[Species]`, `&RelationshipRevision` | `Result<Vec<Species>, ExplorerError>` | Aplikasi revisi murni dan idempoten tanpa mutasi input. |
| `apply_approved_revisions` | Modul 2 | Axum revision handlers (approval + startup fold) | Melipat seluruh revisi `approved` secara deterministik | `&[Species]`, `&[RelationshipRevision]` | `Vec<Species>` | Satu komposisi untuk approval dan pemulihan log saat startup. |

```rust
/// Menjelajahi hubungan antarspesies dari satu spesies pusat.
///
/// # Arguments
///
/// * `input` - Snapshot seluruh spesies yang tersedia.
/// * `query` - ID spesies pusat, ambang skor, limit, dan basis yang diwajibkan.
/// * `weights` - Bobot scoring yang sudah divalidasi (jumlah = 1.0).
///
/// # Returns
///
/// Rekomendasi spesies terkait, skor, penjelasan, dan data graf.
pub fn explore_relationships(
    input: &[Species],
    query: &RelationshipQuery,
    weights: &ScoreWeights,
) -> Result<ExplorerResult, ExplorerError>
```

### 17.3 Visibilitas Fungsi

| Fungsi | Visibilitas | Lapisan | Konsumen |
| --- | --- | --- | --- |
| `normalize_species`, `prepare_species` | private | Internal helper (module-specific) | Pipeline `explore_relationships` |
| `validate_query`, `validate_weights`, `find_species` | private | Internal helper (module-specific) | Pipeline |
| `taxonomy_evidence`, `set_evidence`, `collect_evidence` | private | Internal helper (module-specific) | `calculate_relationship` |
| `candidate_species`, `explain_relationship`, `score_candidates` | private | Internal helper (module-specific) | Pipeline |
| `rank_related` | private (membungkus shared `rank_by_score`) | Internal helper | Pipeline |
| `make_node`, `make_edge`, `build_network`, `assemble_result` | private | Internal helper (module-specific) | Pipeline |
| `calculate_relationship` | `pub fn` | Module API (opsional) | Internal pipeline; opsional modul lain |
| `explore_relationships` | `pub fn` | Module API | Axum handler; opsional M1 di aplikasi |
| `validate_revision` | `pub fn` | Module API (revision) | Axum revision handlers |
| `apply_revision` | `pub fn` | Module API (revision) | Axum revision handlers |
| `apply_approved_revisions` | `pub fn` | Module API (revision) | Axum revision handlers (approval + startup fold) |

> Aturan: fungsi pembantu tetap **private**. Hanya kapabilitas bermakna yang diekspos sebagai `pub fn`. Axum HTTP handler hidup di crate `api-server`.

### 17.4 Komunikasi Antar Modul (Provider → Receiver)

```mermaid
flowchart TD
    M2["Modul 2 (Provider: species-relationships)"]
    Axum["Axum Handler: /api/v1/species/:id/relationships"]
    AxumRev["Axum Revision Handlers"]
    DjangoAPI["Django API Layer (requests / httpx)"]
    DjangoUI["Django Frontend Template (HTML + Cytoscape.js / D3.js)"]

    M2 -->|"pub fn explore_relationships(...)"| Axum
    M2 -->|"validate_revision / apply_revision"| AxumRev
    Axum -->|"ExplorerResult (JSON)"| DjangoAPI
    AxumRev -->|"Revision JSON"| DjangoAPI
    DjangoAPI -->|"Context Data (nodes, edges, revisions)"| DjangoUI
```

Hubungan opsional (interface publik, bukan dependency crate):

```mermaid
flowchart LR
    M1["Modul 1: Search"] -->|"spesies pusat (opsional)"| M2["Modul 2: Relationships"]
    M3["Modul 3: Taxonomy"] -->|"info taksonomi / DiversityStats (opsional)"| M2
    M2 -->|"ExplorerResult / species_ids (opsional)"| M4["Modul 4: Comparison"]
    M2 -->|"ExplorerResult / species_ids (opsional)"| M5["Modul 5: Knowledge & Citations"]
```

| Provider | `pub fn` | Receiver | Purpose | Data yang Dikirim | Priority |
| --- | --- | --- | --- | --- | --- |
| Modul 2 | `explore_relationships` | Axum handler | Respons API relasi antarspesies | snapshot + query + weights | **Required** (API) |
| Modul 2 | `validate_revision` | Axum revision handler `submit_revision` | Validasi proposal koreksi bukti | revision + snapshot | **Required** (revision API) |
| Modul 2 | `apply_revision` | Axum revision handler `approve_revision` | Terapkan satu revisi ke snapshot baru | snapshot + revision | **Required** (revision API) |
| Modul 2 | `apply_approved_revisions` | Axum approval + startup flow | Fold revisi `approved` secara deterministik | snapshot + revisions | **Required** (revision persistence) |
| Modul 1 | `search` | Modul 2 | Menyediakan spesies pusat untuk dieksplor | species (satu) | Optional |
| Modul 3 | interface taksonomi | Modul 2 | Membuka informasi taksonomi pada relasi | taxonomy info | Optional |
| Modul 2 | `explore_relationships` | Modul 4 | Penerusan ID spesies untuk perbandingan | species_ids | Optional |
| Modul 2 | `explore_relationships` | Modul 5 | Membuka referensi spesies melalui interface publik | species_ids | Optional |

> **Selama pengembangan paralel:** Receiver boleh memakai **mock** output dari Modul 1/3. Sebaliknya, Modul 2 tidak bergantung pada implementasi internal modul lain. Setelah integrasi, mock diganti implementasi nyata melalui `pub fn` yang disepakati.

### 17.5 Rustdoc — Modul 2

Rustdoc diwajibkan untuk **seluruh `pub fn`** dan **seluruh tipe publik** modul ini:

* `explore_relationships` — deskripsi, argumen, error, contoh.
* `calculate_relationship` (jika publik) — formula dan prasyarat bobot.
* `validate_revision`, `apply_revision`, `apply_approved_revisions` — kontrak validasi, idempotensi, fold deterministik, dan contoh `rust,ignore`.
* Tipe publik yang muncul di signature `pub fn` (mis. `ExplorerResult`, `RelationshipQuery`, `ScoreWeights`, `RelatedSpecies`, `SpeciesNetwork`, `RelationshipRevision`, `RevisionField`, `RevisionAction`, `RevisionStatus`).

Command verifikasi:

```bash
cargo doc --workspace --no-deps --open
cargo check
cargo test
```

Status saat ini di dokumen: **Rustdoc planned** (belum diklaim verified).

---

## 18. Rubrik — Evidence Modul 2

| Rubrik | Evidence di Planning Modul 2 | Bukti Implementasi yang Masih Diperlukan |
| --- | --- | --- |
| Repositori Github (15%) | Lokasi `crates/species-relationships` dan command build/test/rustdoc | Repositori dibuat & diakses dosen |
| Prioritas Modul (25%) | Prioritas fitur: validasi → bukti → skor → discovery → network | Implementasi fitur prioritas |
| Rustdoc (20%) | Rustdoc diwajibkan untuk semua `pub fn` (Bagian 17.5) | Generate & aksesibel |
| Komunikasi Antar Module (40%) | Batas `mod`/`pub fn` (17.1–17.2), visibilitas (17.3), matriks komunikasi (17.4) termasuk relasi M1/M3/M4/M5 dari tabel Bagian 13 | Interface diimplementasikan & diuji |

> **Ekstensi revisi:** §20 menambahkan tiga `pub fn` murni dan lima route HTTP yang dikomposisikan oleh `api-server`. Bukti rubrik komunikasi dapat diperluas dengan siklus submit → approve → komputasi ulang serta pengujian route revisi (§20.10).

---

## 19. Unified Module Contract

This module follows the common contract used by all five module plans. The
plans remain separate for agent context and module ownership.

### 19.1 Dependency boundary

`species-relationships` may depend on `kalimantanbio-shared` and approved
workspace dependencies only. It must not depend on another module crate.
Cross-module composition is performed only by `api-server`.

Shared owns `Species`, `Taxonomy`, `Observation`, shared errors, collection,
taxonomy, scoring, validation, fixture, and database APIs. This module owns
relationship evidence, scoring policy, explanations, and network result types.
It must not redefine shared types, query PostgreSQL directly, or render graph
layouts.

### 19.2 Stable module API

```rust
pub fn calculate_relationship(
    a: &Species,
    b: &Species,
    habitats_a: &HashSet<String>,
    habitats_b: &HashSet<String>,
    weights: &ScoreWeights,
) -> Result<RelationshipScore, ValidationError>

pub fn explore_relationships(
    input: &[Species],
    query: &RelationshipQuery,
    weights: &ScoreWeights,
) -> Result<ExplorerResult, ExplorerError>

pub fn validate_revision(
    revision: &RelationshipRevision,
    species: &[Species],
) -> Result<(), ExplorerError>

pub fn apply_revision(
    input: &[Species],
    revision: &RelationshipRevision,
) -> Result<Vec<Species>, ExplorerError>

pub fn apply_approved_revisions(
    input: &[Species],
    revisions: &[RelationshipRevision],
) -> Vec<Species>
```

These functions consume snapshots. Database loading, if needed by an HTTP
request, is owned by the application/shared adapter layer before invocation.

### 19.3 Loophole checks

No module-to-module imports, duplicated core domain types, inferred ecological
relationships, unvalidated weights, hidden database calls, frontend graph
coordinates, or undocumented public helpers are allowed. Network output is
domain data only: nodes, edges, scores, and explanations.

### 19.4 Binding data prerequisite

The shared `Species` contract now provides canonical `habitats` and
`characteristics` collections (`HashSet<String>`, `#[serde(default)]`; an
empty set means the data is unavailable). These fields are the single source
for the habitat and characteristic dimensions: a module-local replacement
type, database query, or guessed ecological value remains forbidden. When the
data is unavailable, evidence extraction reports `None` and the coverage
reflects the missing dimension instead of silently assigning scores.

The runtime dependency remains `kalimantanbio-shared` only; `serde` is for
serialization of module-owned result types and `tokio` is test-only.

### 19.5 Revision extension boundary

The public revision queue is an application-layer extension of Module 2. Its
domain functions (`validate_revision`, `apply_revision`,
`apply_approved_revisions`) obey the same contract: they are pure, consume
snapshots, and never read the clock, files, network, or locks. The adapter
(`api-server`) owns HTTP parsing, timestamps, the revision log, and the
`RwLock` swap.

Only the two set-valued evidence fields are revisable. `RevisionField` makes
taxonomy or free-text record edits impossible to express. The v1 system of
record for community corrections is the Axum revision log, not the Django
PostgreSQL row; approved revisions change only the Axum snapshot and the
portal labels them "community-revised evidence". Database write-back remains
a documented future path (§20.8), not part of this contract.

---

## 20. Ekstensi — Antrean Revisi Bukti Relasi Publik

Bagian ini mendefinisikan ekstensi Modul 2 yang memungkinkan pengguna publik
mengusulkan koreksi ("revisi") terhadap bukti relasi sebuah spesies, yaitu
label `habitats` dan `characteristics`. Proposal masuk antrean moderasi;
pemilik data menyetujui atau menolak. Revisi yang disetujui diterapkan oleh
fungsi murni yang membentuk snapshot baru, lalu snapshot tersebut ditukar
secara atomik di `AppState`; permintaan `GET /relationships` berikutnya
menghitung ulang skor, edge, dan penjelasan dari data yang telah direvisi.

Prinsip kunci: **relationship adalah derived data**, sehingga merevisi
relationship berarti merevisi input (label bukti) dan membiarkan pipeline
menghitung ulang. Tidak ada relationship tersimpan yang diedit di tempat.

### 20.1 Tujuan dan Non-Tujuan

Tujuan v1:

1. Pengguna anonim dapat mengusulkan revisi bukti dari halaman spesies di
   portal Django.
2. Pemilik data (staff/admin/DLH terverifikasi) dapat meninjau proposal dan
   menyetujui atau menolaknya.
3. Revisi yang disetujui mengubah snapshot Axum; skor, edge, network, dan
   penjelasan dihitung ulang otomatis oleh pipeline yang tidak berubah.
4. Revisi bertahan setelah Axum restart melalui log append-only yang di-fold
   saat startup.
5. Semua logika domain baru di `species-relationships` tetap murni dan
   terdokumentasi; semua route baru mengikuti envelope API yang ada.

Non-tujuan v1:

| Non-tujuan | Batas yang disepakati |
| --- | --- |
| Revisi taksonomi | Genus/famili memengaruhi hierarki Django; hanya dua field himpunan bukti yang dapat direvisi. |
| Write-back ke PostgreSQL Django | Log revisi Axum menjadi system of record koreksi komunitas pada v1 (§20.8); tidak ada penulisan ke model `repository.Species`. |
| Bobot skor per pengguna | Query parameter bobot adalah tindak lanjut terpisah dan tidak membutuhkan antrean revisi. |
| Akun pengusul, notifikasi e-mail, edit proposal | Proposal anonim dan tidak dapat diubah setelah dikirim. |
| Rate limiting di Axum | Kontrol spam berada di lapisan form Django (honeypot + throttle, §20.7); Axum tetap tanpa dependency tambahan. |

Batasan yang dipertahankan dari rancangan induk:

| Batasan | Sumber | Kepatuhan |
| --- | --- | --- |
| Crate modul hanya bergantung pada `kalimantanbio-shared` | MASTERPLAN §16 | `species-relationships` hanya menambah fungsi domain revisi; `api-server` mengomposisikan lewat `pub fn`. |
| Pipeline tanpa I/O, clock, atau state global | §9–§10 | `validate_revision` / `apply_revision` murni; timestamp dan persistensi milik adapter. |
| Handler menyusun `pub fn` modul | AGENTS.md | Handler revisi memanggil `validate_revision`, `apply_revision`, dan `apply_approved_revisions`. |
| Signature berasal dari dokumen planning | AGENTS.md | Signature dideklarasikan di §17.2/§19.2 dan diimplementasikan persis. |
| Diagram memakai Mermaid | AGENTS.md | Semua diagram di §20 memakai `mermaid`. |

### 20.2 Arsitektur dan Alur

```mermaid
flowchart TD
    Browser["Browser Pengguna Publik"]
    Django["Portal Django (:8000) — UI & Gateway"]
    AxumRev["Route Revisi Axum (:3000)"]
    Queue["RevisionStore (RwLock Vec + log JSON)"]
    Apply["species_relationships::apply_revision (murni)"]
    Snapshot["AppState.species (Arc, ditukar atomik)"]
    Pipeline["Pipeline explore_relationships (tidak berubah)"]

    Browser -->|"POST /repository/:id/revisions/submit/ (form)"| Django
    Django -->|"POST /api/v1/species/:id/relationships/revisions"| AxumRev
    AxumRev -->|"validate_revision"| Queue
    Owner["Owner (staff/DLH/admin)"] -->|"review UI"| Django
    Django -->|"POST /api/v1/revisions/:id/approve (x-owner-key)"| AxumRev
    AxumRev -->|"apply_revision → Vec<Species> baru"| Apply
    Apply -->|"swap atomik"| Snapshot
    Snapshot --> Pipeline
```

```mermaid
sequenceDiagram
    participant U as Pengguna Publik
    participant D as Django
    participant A as Axum
    participant O as Owner

    U->>D: kirim form revisi (habitats + mangrove, alasan)
    D->>A: POST /api/v1/species/1/relationships/revisions
    A->>A: validate_revision (spesies ada, nilai/alasan valid)
    A-->>D: 201 revisi pending
    D-->>U: "dikirim untuk ditinjau"
    O->>D: buka antrean revisi, setujui #12
    D->>A: POST /api/v1/revisions/12/approve (x-owner-key)
    A->>A: apply_revision → snapshot baru, append log, swap Arc
    A-->>D: 200 revisi approved
    U->>D: GET halaman spesies 1
    D->>A: GET /api/v1/species/1/relationships
    A-->>D: 200 ExplorerResult (dihitung ulang)
```

### 20.3 Siklus Hidup Revisi

| Status | Ditentukan oleh | Makna |
| --- | --- | --- |
| `Pending` | submit publik | Menunggu review owner; belum mengubah data. |
| `Approved` | owner | Diterapkan ke snapshot dan diterapkan ulang pada setiap startup (fold log). |
| `Rejected` | owner | Tidak pernah diterapkan; disimpan untuk transparansi. |

Transisi bersifat ketat: hanya `Pending → Approved` dan `Pending → Rejected`.
Upaya transisi lain (misalnya approve dua kali) menghasilkan
`400 invalid_revision`.

### 20.4 Kontrak API Revisi

Route berikut melengkapi blok Module 2 pada §8. Semua route memakai sintaks
Axum 0.7 (`:param`, bukan `{param}`), envelope sukses
`{"status":"success","data":...}`, dan envelope error
`{"status":"error","code":...,"message":...}`.

| Method | Path | Audiens | Tujuan |
| --- | --- | --- | --- |
| `POST` | `/api/v1/species/:id/relationships/revisions` | publik | Submit proposal untuk spesies tersebut. |
| `GET` | `/api/v1/species/:id/relationships/revisions` | publik | Daftar revisi spesies (semua status, terbaru dulu) untuk panel transparansi. |
| `GET` | `/api/v1/revisions?status=pending\|approved\|rejected` | owner | Antrean review; filter status opsional. |
| `POST` | `/api/v1/revisions/:id/approve` | owner | Setujui dan terapkan revisi. |
| `POST` | `/api/v1/revisions/:id/reject` | owner | Tolak revisi; body boleh membawa `{"note": "..."}`. |

Payload submit:

```json
{
  "field": "habitats",
  "action": "add",
  "value": "mangrove",
  "reason": "IUCN profile lists mangrove habitat for this species.",
  "citation_url": "https://www.iucnredlist.org/species/..."
}
```

Aturan payload:

* `field`: `habitats` atau `characteristics`; nilai lain `400 invalid_revision`.
* `action`: `add` atau `remove`.
* `value`: dinormalisasi dengan shared `normalize_text`, 1–80 karakter. Untuk
  `characteristics`, UI menyarankan bentuk `key:value` (misalnya
  `growth_form:tree`), tetapi API hanya memvalidasi bentuk/panjang, bukan
  kosakata.
* `reason`: wajib, di-trim, 10–500 karakter.
* `citation_url`: opsional, harus diawali `http://` atau `https://`, maksimal
  300 karakter.

Respons:

* Submit sukses: `201` `{"status":"success","data":{"revision":{...}}}`
  dengan `"status":"pending"`.
* Approve/reject sukses: `200` dengan revisi yang diperbarui
  (`approved` / `rejected`).
* List sukses: `200` `{"status":"success","data":{"revisions":[...]}}`.

Error mapping:

| Kondisi | HTTP | `code` |
| --- | --- | --- |
| Payload tidak valid, `field`/`action` salah, nilai/reason/citation di luar kontrak, atau transisi bukan dari `pending` | `400` | `invalid_revision` |
| Header owner hilang/salah pada route owner | `401` | `invalid_owner_key` |
| Spesies target tidak ada | `404` | `species_not_found` |
| ID revisi tidak ada | `404` | `revision_not_found` |
| Snapshot tidak tersedia | `503` | `data_unavailable` |
| `OWNER_API_KEY` tidak diset saat route owner dipanggil | `503` | `owner_key_not_configured` |
| Penulisan log gagal | `500` | `revision_log_write_failed` |

Autentikasi owner memakai header `x-owner-key` yang dibandingkan dengan
`OWNER_API_KEY` dari environment (dibaca sekali saat startup, pola yang sama
dengan `CORS_ORIGIN`). Hanya backend Django yang mengetahui key tersebut;
browser tidak pernah menerimanya. Tidak ada mekanisme auth lain di Axum
karena identitas dan izin berada di Django.

Contoh JSON revisi:

```json
{
  "id": 12,
  "species_id": 1,
  "field": "habitats",
  "action": "add",
  "value": "mangrove",
  "reason": "...",
  "citation_url": "https://...",
  "status": "approved",
  "submitted_at": 1767250000,
  "reviewed_at": 1767260000,
  "review_note": null
}
```

Timestamp adalah Unix detik (`u64`), dicap oleh adapter `api-server`, bukan
oleh fungsi domain. Django memformatnya untuk tampilan.

### 20.5 Tipe Domain dan Fungsi Murni

Tipe publik berada pada §3.3. Fungsi berikut ditambahkan ke modul baru
`src/revision.rs` dan diekspor dari `lib.rs`:

| `pub fn` | Signature | Deskripsi |
| --- | --- | --- |
| `validate_revision` | `fn validate_revision(revision: &RelationshipRevision, species: &[Species]) -> Result<(), ExplorerError>` | **Uses SHARED `normalize_text`**: memastikan spesies target ada, nilai 1–80 karakter setelah normalisasi, reason 10–500, dan bentuk citation URL; menghasilkan `InvalidRevision` dengan pesan yang dapat ditindaklanjuti. |
| `apply_revision` | `fn apply_revision(input: &[Species], revision: &RelationshipRevision) -> Result<Vec<Species>, ExplorerError>` | **MODULE-SPECIFIC, PURE**: mengembalikan snapshot baru dengan himpunan target diperbarui (insert/remove). Idempoten: menambah nilai yang sudah ada atau menghapus nilai yang tidak ada tetap sukses. `SpeciesNotFound` bila ID tidak ada. |
| `apply_approved_revisions` | `fn apply_approved_revisions(input: &[Species], revisions: &[RelationshipRevision]) -> Vec<Species>` | **MODULE-SPECIFIC, PURE**: memfilter `Approved`, mengurutkan berdasarkan `id`, lalu mem-fold `apply_revision`; revisi untuk spesies yang sudah hilang dilewati. Dipakai oleh approval dan startup. |

Batas validasi: `VALUE_MAX_CHARS = 80`, `REASON_MIN_CHARS = 10`,
`REASON_MAX_CHARS = 500`, `CITATION_MAX_CHARS = 300`. `validate_revision`
tidak memeriksa status; handler yang memastikan transisi hanya dari
`Pending`.

Bentuk komposisi fold:

```rust
pub fn apply_approved_revisions(
    input: &[Species],
    revisions: &[RelationshipRevision],
) -> Vec<Species> {
    let mut approved: Vec<&RelationshipRevision> = revisions
        .iter()
        .filter(|r| r.status == RevisionStatus::Approved)
        .collect();
    approved.sort_by_key(|r| r.id);
    approved
        .into_iter()
        .fold(input.to_vec(), |species, revision| {
            apply_revision(&species, revision).unwrap_or(species)
        })
}
```

Aturan kemurnian ekstensi:

* Tidak ada `SystemTime`, berkas, jaringan, atau lock di
  `species-relationships`.
* `apply_revision` meng-clone dan mengembalikan data baru; tidak pernah
  memutasi `input`.
* Urutan eksplisit (`sort_by_key`) membuat fold deterministik.
* Serialisasi (`Serialize`/`Deserialize`) adalah satu-satunya penggunaan
  serde, konsisten dengan kontrak modul (§19.4).

Tidak ada perubahan pada `crates/shared`: `Species.habitats` dan
`Species.characteristics` sudah kanonik (`HashSet<String>`) dan
`normalize_text` sudah tersedia. Tidak ada dependency baru di crate mana pun;
persistensi memakai `serde_json` + `std::fs`, timestamp memakai `SystemTime`,
dan owner key memakai environment std.

### 20.6 Integrasi `api-server`

`AppState` berubah agar snapshot dapat ditukar dan antrean tersedia:

```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RevisionStore {
    pub next_id: u64,
    pub revisions: Vec<RelationshipRevision>,
}

#[derive(Clone)]
pub struct AppState {
    pub species: Arc<tokio::sync::RwLock<Arc<Result<Vec<Species>, String>>>>,
    pub revisions: Arc<tokio::sync::RwLock<RevisionStore>>,
    pub owner_key: Option<String>,
}
```

| Handler | Route | Perilaku |
| --- | --- | --- |
| `submit_revision` | `POST .../species/:id/relationships/revisions` | Parse DTO → normalisasi nilai/trim reason → bangun revisi `Pending` dengan `id` berikutnya dan `submitted_at` → `validate_revision` terhadap snapshot → push ke store → persist log → `201`. Push dibatalkan bila persist gagal. |
| `list_species_revisions` | `GET .../species/:id/relationships/revisions` | Filter store berdasarkan `species_id`, urutkan `id` menurun. Tidak memerlukan owner key. |
| `list_revisions` | `GET /api/v1/revisions` | Owner-only; filter status opsional; urutkan `id` menaik. |
| `approve_revision` | `POST /api/v1/revisions/:id/approve` | Owner-only; wajib `Pending`; baca snapshot (503 bila `Err`) → `apply_revision` → tandai `Approved` + `reviewed_at` → persist → tukar Arc snapshot. Persist gagal mengembalikan status ke `Pending`. |
| `reject_revision` | `POST /api/v1/revisions/:id/reject` | Owner-only; wajib `Pending`; tandai `Rejected` + `reviewed_at` + note opsional → persist. Snapshot tidak berubah. |

Persistensi dan startup:

* `load_species()` memuat snapshot dasar (database via `DATABASE_URL` atau
  fixture), membaca `REVISIONS_LOG` (default `relationship_revisions.json`),
  lalu mem-fold `apply_approved_revisions` sebelum snapshot dipakai.
* `persist_revisions` menulis seluruh store ke berkas sementara lalu
  `rename` (atomik pada POSIX). Skala tesis cukup untuk rewrite penuh per
  mutasi.
* Log yang korup/tidak terbaca menggagalkan startup secara eksplisit; data
  komunitas tidak boleh hilang diam-diam.
* Lock ordering: selalu `state.revisions` sebelum `state.species`. Approval
  memegang species write lock selama read → apply → persist → swap agar dua
  approval bersamaan tidak saling menimpa snapshot.
* `OWNER_API_KEY` kosong/tidak diset → route owner menjawab
  `503 owner_key_not_configured`; header salah → `401 invalid_owner_key`.
* `get_relationships` hanya berubah pada cara mengambil snapshot: read-lock,
  clone `Arc`, lepas lock, lalu jalankan pipeline seperti sebelumnya.
* CORS tidak berubah karena `build_cors` sudah mengizinkan `GET` + `POST`
  dari origin Django.

### 20.7 Portal Django

Portal adalah **gateway**: tidak pernah membaca/menulis log atau snapshot
secara langsung, hanya memanggil API Axum.

Pengaturan:

```python
AXUM_OWNER_KEY = env("AXUM_OWNER_KEY", default="")
```

Key kosong menonaktifkan tampilan review dengan pesan yang jelas; key tidak
pernah diekspos ke browser.

Klien `apps/repository/revision_client.py` (mencerminkan
`relationships_client.py`, `requests` + timeout + mapping error):

| Fungsi | Panggilan | Catatan |
| --- | --- | --- |
| `submit_revision` | POST publik | Mengembalikan objek revisi `pending`. |
| `list_species_revisions` | GET publik | Untuk panel di halaman spesies. |
| `list_revisions` | GET owner | Mengirim `x-owner-key`. |
| `review_revision` | POST approve/reject | Mengirim `x-owner-key`; decision divalidasi ke `approve`/`reject`. |

Error baru yang dipetakan: `invalid_revision` (400), `invalid_owner_key`
(401), `revision_not_found` (404), `owner_key_not_configured` (503), serta
`data_unavailable`/`invalid_response` untuk kegagalan jaringan dan respons
tidak valid.

Form dan izin:

* `RevisionProposalForm`: field/action (choices), value maks. 80, reason
  10–500, citation URL opsional maks. 300, honeypot `website` yang harus
  kosong. Validasi mencerminkan kontrak Rust agar pengguna mendapat error
  sebelum round-trip.
* `RevisionReviewForm`: note opsional maks. 500 untuk penolakan.
* `can_review_revisions(user)`: true untuk superuser, `Role.ADMIN`, atau
  `Role.DLH` yang terverifikasi, mengikuti pola `can_verify_species` /
  `is_verified_dlh`.

View dan URL:

| View | Route | Akses | Perilaku |
| --- | --- | --- | --- |
| `species_read_view` (diperluas) | `repository/<int:id>/` | publik | Context mendapat `revisions` + `revision_form`; kegagalan layanan menjadi banner. HTMX target `revisions` merender panel saja. |
| `species_revision_submit_view` | `repository/<int:id>/revisions/submit/` | publik (anonim boleh) | POST saja; honeypot + throttle; sukses memberi flash "submitted for review"; error layanan merender ulang form dengan pesan. |
| `revision_queue_view` | `repository/revisions/queue/` | staff/DLH/admin | Menampilkan pending lebih dulu, lalu riwayat keputusan. |
| `revision_review_view` | `repository/revisions/<int:id>/<str:decision>/` | staff/DLH/admin | `decision ∈ {approve, reject}`; memanggil `review_revision`; redirect ke antrean dengan flash. |

Template:

* `repository/species/_revision_form.html` — partial form, `hx-post` ke view
  submit, target `#revisions`.
* `repository/species/_revision_list.html` — panel status (pending/approved/
  rejected), alasan, citation, catatan reviewer, timestamp; entri approved
  diberi label "community-revised evidence".
* `repository/revisions/queue.html` — halaman antrean owner dengan tombol
  approve/reject dan riwayat.
* Semua string UI memakai `gettext`/`{% translate %}` dengan entri `en` dan
  `id`.

Kontrol spam v1:

1. Honeypot field yang tersembunyi dan ditolak bila terisi.
2. Throttle cache per IP maksimal 5 submission per jam melalui
   `django.core.cache` (Redis pada deployment, LocMem pada pengembangan).
3. Batas panjang ditegakkan di form dan di API.

### 20.8 Persistensi dan Source of Truth

**Keputusan v1:** log revisi JSON yang dimiliki `api-server` adalah system of
record untuk koreksi komunitas. Revisi approved hanya mengubah snapshot
relasi Axum, bukan baris `repository.Species` di PostgreSQL Django.

Konsekuensi yang diterima dan ditampilkan di UI:

* Fakta spesies di halaman portal (dari database Django) dan bukti relasi
  (dari snapshot Axum) dapat berbeda untuk spesies yang direvisi; panel
  memberi label approved sebagai "community-revised evidence".
* Jika baris database Django diedit langsung, fold startup tetap menerapkan
  revisi approved di atas basis baru; `Add` nilai yang sudah ada dan `Remove`
  nilai yang tidak ada adalah no-op (idempoten), sehingga fold tidak gagal.

**Jalur masa depan (non-tujuan v1):** jadikan RDBMS sebagai system of record
— revisi disimpan sebagai model Django, approval menulis melalui ORM, dan
Axum cukup membaca ulang database melalui endpoint reload. Ini menghilangkan
divergensi dengan biaya jalur tulis kedua; keputusan v1 ini dicatat agar
trade-off-nya jujur.

### 20.9 Prinsip Functional Programming pada Ekstensi

| Prinsip (§10) | Kepatuhan ekstensi |
| --- | --- |
| Pure functions | `validate_revision`, `apply_revision`, dan `apply_approved_revisions` total, bebas efek samping, hanya bergantung pada argumen. |
| Immutability | Approval membangun `Vec<Species>` baru; snapshot lama tidak dimutasi, hanya diganti melalui swap `Arc`. |
| Higher-order functions | Fold revisi memakai `filter` + `sort_by_key` + `fold`. |
| Function composition | `explore_relationships` tidak berubah dan mengomposisikan snapshot apa pun; fitur revisi tidak menyentuh pipeline. |
| I/O at the edges | Parsing HTTP, timestamp, berkas log, dan lock hanya ada di `api-server`, tidak di crate domain. |

### 20.10 Pengujian dan Verifikasi

Unit test domain (`species-relationships`):

1. `validate_revision` — happy path; spesies tidak dikenal; nilai
   kosong/terlalu panjang; reason pendek/terlalu panjang; citation salah.
2. `apply_revision` — add/remove pada himpunan yang benar; spesies lain tidak
   berubah; input asli tidak termutasi; idempoten; ID tidak dikenal error.
3. `apply_approved_revisions` — status campuran difilter; urutan `id`
   deterministik; spesies yang hilang dilewati.

Integration test route (`api-server`, gaya `tower::oneshot`):

1. Submit valid → `201`, status `pending`, `id` pertama `1`.
2. Field/action/reason tidak valid → `400 invalid_revision`; spesies tidak
   ada → `404 species_not_found`.
3. Route owner tanpa key → `401`; dengan key → `200`.
4. Approve → `200 approved`; `GET /relationships` berikutnya mencerminkan
   perubahan (misalnya bukti habitat bersama muncul dan skor berubah).
5. Approve revisi non-pending → `400 invalid_revision`.
6. Reject tidak mengubah data relasi.
7. Revisi approved bertahan setelah restart melalui fold log.
8. Snapshot `Err` + approve → `503 data_unavailable`.

Test Django (`apps/repository/tests/`):

1. `test_revision_client.py` — mapping 201/400/401/404/5xx, header owner,
   network error, JSON rusak.
2. `test_revision_views.py` — submit anonim, honeypot, throttle submit keenam,
   error layanan merender form, queue anonim/regular ditolak, staff/DLH/admin
   boleh, approve redirect, reject meneruskan note, halaman spesies bertahan
   saat layanan revisi down.

Command verifikasi:

```bash
cargo check --workspace
cargo doc --workspace --no-deps
cargo test --workspace
cargo clippy --workspace
```

```bash
docker compose exec django pytest borneo_biodiversity_portal/apps/repository
```

Smoke test end-to-end (setelah semua fase): jalankan
`cargo run --bin api-server` dengan `REVISIONS_LOG` kosong dan
`OWNER_API_KEY` diset; jalankan
portal; lalu jalankan alur §20.2 — submit dari halaman spesies, approve di
antrean, amati panel relasi dihitung ulang; restart Axum dan pastikan revisi
bertahan.

Bukti rubrik yang dikumpulkan saat pengujian: halaman rustdoc untuk fungsi
baru (20%), baris matriks komunikasi §17 yang diuji melalui komposisi
`api-server` (40%), dan route test yang menunjukkan siklus antrean.

### 20.11 Pembagian Kerja, Status, dan Protokol Git

| Fase | Cakupan | PIC | Status |
| --- | --- | --- | --- |
| 0 | Pembaruan dokumen planning (§8, §17, §19, §20) | Module 2 lead | Selesai |
| 1 | `species-relationships`: tipe, error, `revision.rs`, unit test | Anggota 1 — domain & validasi | Selesai (verifikasi lokal) |
| 2 | `api-server`: `AppState`, route, persistensi, fold restart, route test | Anggota 3 — API & integrasi | Selesai (verifikasi lokal) |
| 3 | Django: client, form, view, template, i18n, test | Portal team | Selesai (verifikasi lokal) |
| 4 | Smoke E2E + bukti rubrik + checklist | Semua | Sebagian — smoke API/klien selesai; walkthrough browser dan PR belum |

Dokumentasi yang diperbarui pada fase 0: `planning/MASTERPLAN.md` §8.2 (lima
route), modul ini §8/§17/§19/§20, `crates/species-relationships/AGENTS.md` dan
`crates/api-server/AGENTS.md` (layout, API, dan route), serta `CLAUDE.md`
portal (client revisi dan `AXUM_OWNER_KEY`).

Protokol Git (sesuai AGENTS.md — tanpa operasi git otonom):

1. Buat issue "Public relationship revision queue (Module 2 extension)".
2. Branch Rust: `module2/feat/crowd-sourced-relationship-revision`.
3. Commit atomik: `docs(planning): merge revision extension into Module 2`,
   `feat(species-relationships): revision types and pure functions`,
   `feat(api-server): revision store, routes, and log persistence`, dan
   `test(api-server): revision route integration tests`.
4. Branch Django: `feat/module2-crowd-sourced-relationship-revision`,
   menargetkan `production`; commit `feat(repository): revision client`,
   `feat(repository): proposal form and species-page panel`,
   `feat(repository): owner review queue`, dan
   `test(repository): revision client and view tests`.
5. Buka draft PR yang menautkan issue; jangan jalankan `git`/`gh` tanpa
   instruksi eksplisit dari owner.

### 20.12 Risiko dan Mitigasi

| Risiko | Mitigasi |
| --- | --- |
| Spam proposal anonim | Honeypot + throttle IP per jam (§20.7); batas panjang API sebagai backstop. |
| Divergensi bukti/halaman (§20.8) | Panel memberi label approved "community-revised"; keputusan divergensi terdokumentasi; write-back DB dicatat sebagai jalur masa depan. |
| Log korup atau crash saat menulis | Tulis temp + rename atomik; log tidak terbaca menggagalkan startup secara eksplisit. |
| Approval bersamaan | Satu `RwLock` dan urutan `revisions → species`; approval memegang species write lock selama read → apply → persist → swap. |
| Vocabulary `value` bebas | Normalisasi shared `normalize_text`; UI menyarankan label kanonis; karakteristik memakai petunjuk `key:value`. |
| Scope creep ke taksonomi | Non-tujuan §20.1 ditegakkan oleh enum `RevisionField`; field lain tidak dapat diekspresikan. |

### 20.13 Kriteria Selesai Ekstensi

* [ ] Seluruh command verifikasi §20.10 lulus di kedua repo.
* [ ] Alur submit publik → pending → approve → relasi dihitung ulang berjalan end-to-end dari UI portal.
* [ ] Revisi approved bertahan setelah restart Axum (fold log terverifikasi).
* [ ] Route owner menolak key anonim/salah; UI review hanya staff/DLH/admin.
* [ ] Setiap `pub fn` dan tipe publik baru memiliki rustdoc lengkap dan muncul di tabel §17.
* [ ] Tidak ada dependency baru, impor antarmodul, atau I/O di `species-relationships`.
* [ ] Pembaruan dokumen §8/§17/§19/§20 berada dalam PR yang sama dengan kode.
* [ ] Draft PR terbuka di kedua repo dan menautkan issue masing-masing.


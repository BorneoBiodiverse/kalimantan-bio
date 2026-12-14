//! Biner CLI yang menjalankan `species_search::parse_query` dan mencetak hasilnya sebagai JSON ke stdout.

use std::env;
use std::io;

/// Membaca kueri pencarian dari argumen CLI (atau stdin jika argumen kosong) lalu
/// mencetak hasil [`species_search::QueryFilters`] berformat JSON ke stdout.
///
/// # Argumen
///
/// * Tidak ada parameter fungsi (membaca `std::env::args()` atau `std::io::stdin()`).
///
/// # Nilai Kembalian
///
/// Unit `()`; keluar dengan kode status `1` jika serialisasi JSON gagal.
///
/// # Contoh
///
/// ```rust,ignore
/// let filters = species_search::parse_query("mamalia kritis tidak dilindungi");
/// assert_eq!(filters.class.as_deref(), Some("Mammalia"));
/// ```
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let query = if !args.is_empty() {
        args.join(" ")
    } else {
        io::read_to_string(io::stdin())
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    let filters = species_search::parse_query(&query);
    match serde_json::to_string(&filters) {
        Ok(json) => println!("{json}"),
        Err(err) => {
            eprintln!("Error serializing filters: {err}");
            std::process::exit(1);
        }
    }
}

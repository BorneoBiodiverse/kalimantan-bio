//! CLI binary exposing `species_search::parse_query` as JSON over stdout.

use std::env;
use std::io;

/// Reads a search query from CLI arguments (or stdin if empty) and prints the
/// parsed [`species_search::QueryFilters`] JSON to stdout.
///
/// # Arguments
///
/// * None (reads `std::env::args()` or `std::io::stdin()`).
///
/// # Returns
///
/// Unit `()`; exits with status code `1` on serialization errors.
///
/// # Example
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

#![warn(missing_docs)]
//! Module 5 - Biodiversity Knowledge & Citation Explorer.
//!
//! Connects biodiversity knowledge with scientific publications, research
//! topics, locations, and citations. Publication data is supplied by the
//! caller; this crate does not perform network or database I/O.

pub mod types;

mod citation;
mod explorer;
mod ingestion;
mod species;
mod timeline;

pub use citation::{export_citations, recommend_citations};
pub use explorer::{
    explore_knowledge, explore_knowledge_from_input, publications_for_species_entity,
    related_publications,
};
pub use ingestion::parse_publications;
pub use species::label_report_species;

#[cfg(test)]
mod tests;

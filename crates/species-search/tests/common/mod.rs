//! Shared in-memory `SpeciesBuilder` and test fixtures for unit and integration tests.
//!
//! Replaces JSON fixture file loading so tests stay fast,
//! deterministic, and compliant with the no-JSON-database requirement.

#![allow(dead_code)]

use kalimantanbio_shared::core::{Species, Taxonomy};

/// Pure fluent builder for constructing in-memory [`Species`] test records.
///
/// Every setter consumes `self` by value and returns a new `SpeciesBuilder`,
/// requiring no mutable bindings.
#[derive(Debug, Clone)]
pub struct SpeciesBuilder {
    species: Species,
}

impl SpeciesBuilder {
    /// Creates a new builder with sensible Kalimantan fauna defaults.
    ///
    /// # Arguments
    ///
    /// * `id` - Numeric species identifier.
    /// * `scientific_name` - Scientific binomial name.
    ///
    /// # Returns
    ///
    /// A [`SpeciesBuilder`] initialized with default taxonomy and metadata.
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// let sp = SpeciesBuilder::new(1, "Pongo pygmaeus")
    ///     .common_name("Orangutan Kalimantan")
    ///     .iucn("CR")
    ///     .build();
    /// ```
    pub fn new(id: u64, scientific_name: &str) -> Self {
        Self {
            species: Species {
                id,
                scientific_name: scientific_name.to_string(),
                common_name: scientific_name.to_string(),
                description: String::new(),
                species_type: "Native".to_string(),
                iucn: "LC".to_string(),
                cites: "Not Listed".to_string(),
                p106: "Bebas".to_string(),
                is_verified: true,
                image_url: None,
                taxonomy: Taxonomy {
                    kingdom: "Animalia".to_string(),
                    kingdom_id: 1,
                    phylum_division: "Chordata".to_string(),
                    phylum_division_id: 2,
                    class: "Mammalia".to_string(),
                    class_id: 3,
                    order: "Primates".to_string(),
                    order_id: 4,
                    family: "Hominidae".to_string(),
                    family_id: 5,
                    genus: "Pongo".to_string(),
                    genus_id: 6,
                },
                habitats: Default::default(),
                characteristics: Default::default(),
                observation_count: 1,
                recorded_individuals_total: 1,
                latest_observation_year: Some(2025),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                updated_at: "2026-01-01T00:00:00Z".to_string(),
            },
        }
    }

    /// Sets the species common name.
    pub fn common_name(self, name: &str) -> Self {
        Self {
            species: Species {
                common_name: name.to_string(),
                ..self.species
            },
        }
    }

    /// Sets the species description text.
    pub fn description(self, text: &str) -> Self {
        Self {
            species: Species {
                description: text.to_string(),
                ..self.species
            },
        }
    }

    /// Sets the species origin category (e.g. `"Endemic"`, `"Native"`, `"Invasive"`).
    pub fn species_type(self, origin: &str) -> Self {
        Self {
            species: Species {
                species_type: origin.to_string(),
                ..self.species
            },
        }
    }

    /// Sets the IUCN conservation status code (e.g. `"CR"`, `"EN"`, `"VU"`).
    pub fn iucn(self, code: &str) -> Self {
        Self {
            species: Species {
                iucn: code.to_string(),
                ..self.species
            },
        }
    }

    /// Sets the CITES appendix string (e.g. `"Appendix I"`, `"Not Listed"`, `"-"`).
    pub fn cites(self, appendix: &str) -> Self {
        Self {
            species: Species {
                cites: appendix.to_string(),
                ..self.species
            },
        }
    }

    /// Sets the P.106 protection status (e.g. `"Dilindungi"`, `"Tidak Dilindungi"`, `"Bebas"`).
    pub fn p106(self, status: &str) -> Self {
        Self {
            species: Species {
                p106: status.to_string(),
                ..self.species
            },
        }
    }

    /// Sets whether the species record is verified.
    pub fn verified(self, is_verified: bool) -> Self {
        Self {
            species: Species {
                is_verified,
                ..self.species
            },
        }
    }

    /// Sets the full taxonomic hierarchy names and IDs.
    #[allow(clippy::too_many_arguments)]
    pub fn taxonomy(
        self,
        kingdom_id: u64,
        kingdom: &str,
        phylum_division_id: u64,
        phylum_division: &str,
        class_id: u64,
        class: &str,
        order_id: u64,
        order: &str,
        family_id: u64,
        family: &str,
        genus_id: u64,
        genus: &str,
    ) -> Self {
        Self {
            species: Species {
                taxonomy: Taxonomy {
                    kingdom: kingdom.to_string(),
                    kingdom_id,
                    phylum_division: phylum_division.to_string(),
                    phylum_division_id,
                    class: class.to_string(),
                    class_id,
                    order: order.to_string(),
                    order_id,
                    family: family.to_string(),
                    family_id,
                    genus: genus.to_string(),
                    genus_id,
                },
                ..self.species
            },
        }
    }

    /// Consumes the builder and returns the constructed [`Species`].
    pub fn build(self) -> Species {
        self.species
    }
}

/// Builds the Bornean orangutan (`Pongo pygmaeus`) test fixture in memory.
pub fn orangutan() -> Species {
    SpeciesBuilder::new(1, "Pongo pygmaeus")
        .common_name("Orangutan Kalimantan")
        .description("Great ape endemic to Borneo, critically endangered.")
        .species_type("Endemic")
        .iucn("CR")
        .cites("Appendix I")
        .p106("Dilindungi")
        .verified(true)
        .taxonomy(
            1,
            "Animalia",
            2,
            "Chordata",
            3,
            "Mammalia",
            4,
            "Primates",
            5,
            "Hominidae",
            6,
            "Pongo",
        )
        .build()
}

/// Builds the tiger (`Panthera tigris`) test fixture in memory.
pub fn tiger() -> Species {
    SpeciesBuilder::new(2, "Panthera tigris")
        .common_name("Tiger")
        .description("Large cat species native to Asia, endangered.")
        .species_type("Native")
        .iucn("EN")
        .cites("Appendix I")
        .p106("Dilindungi")
        .verified(true)
        .taxonomy(
            1,
            "Animalia",
            2,
            "Chordata",
            3,
            "Mammalia",
            7,
            "Carnivora",
            8,
            "Felidae",
            9,
            "Panthera",
        )
        .build()
}

/// Builds the Sumatran orangutan (`Pongo abelii`) test fixture in memory.
pub fn orangutan_sumatra() -> Species {
    SpeciesBuilder::new(3, "Pongo abelii")
        .common_name("Orangutan Sumatra")
        .description("Great ape of the same genus as the Bornean orangutan, critically endangered.")
        .species_type("Native")
        .iucn("CR")
        .cites("Appendix I")
        .p106("Dilindungi")
        .verified(true)
        .taxonomy(
            1,
            "Animalia",
            2,
            "Chordata",
            3,
            "Mammalia",
            4,
            "Primates",
            5,
            "Hominidae",
            6,
            "Pongo",
        )
        .build()
}

/// Builds the Sunda clouded leopard (`Neofelis diardi`) test fixture in memory.
pub fn clouded_leopard() -> Species {
    SpeciesBuilder::new(4, "Neofelis diardi")
        .common_name("Sunda Clouded Leopard")
        .description("Wild cat of Borneo and Sumatra, same family as Panthera, vulnerable.")
        .species_type("Native")
        .iucn("VU")
        .cites("Appendix I")
        .p106("Dilindungi")
        .verified(true)
        .taxonomy(
            1,
            "Animalia",
            2,
            "Chordata",
            3,
            "Mammalia",
            7,
            "Carnivora",
            8,
            "Felidae",
            10,
            "Neofelis",
        )
        .build()
}

/// Builds `Rafflesia arnoldii` test fixture in memory.
pub fn rafflesia() -> Species {
    SpeciesBuilder::new(5, "Rafflesia arnoldii")
        .common_name("Corpse Flower")
        .description(
            "World's largest individual flower, parasitic plant endemic to Sumatra and Borneo.",
        )
        .species_type("Endemic")
        .iucn("CR")
        .cites("-")
        .p106("Dilindungi")
        .verified(true)
        .taxonomy(
            2,
            "Plantae",
            11,
            "Magnoliophyta",
            12,
            "Magnoliopsida",
            13,
            "Malpighiales",
            14,
            "Rafflesiaceae",
            15,
            "Rafflesia",
        )
        .build()
}

/// Returns the 5-species baseline in-memory dataset for integration tests.
pub fn sample_dataset() -> Vec<Species> {
    vec![
        orangutan(),
        tiger(),
        orangutan_sumatra(),
        clouded_leopard(),
        rafflesia(),
    ]
}

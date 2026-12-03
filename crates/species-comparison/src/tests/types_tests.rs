use super::*;

#[test]
fn default_weights_match_the_agreed_scale() {
    let weights = ScoringWeights::default();
    assert_eq!(weights.taxonomy, 0.40);
    assert_eq!(weights.conservation, 0.30);
    assert_eq!(weights.species_type, 0.15);
    assert_eq!(weights.distribution, 0.15);
}

#[test]
fn default_weights_sum_to_one() {
    let w = ScoringWeights::default();
    let sum = w.taxonomy + w.conservation + w.species_type + w.distribution;
    // Binary floats make 0.40 + 0.30 + 0.15 + 0.15 land slightly above 1.0,
    // so the check uses the same 1e-9 tolerance as the shared
    // `validate_weights_sum_to_one` contract.
    assert!(
        (sum - 1.0).abs() < 1e-9,
        "weights sum to {sum}, expected 1.0"
    );
}

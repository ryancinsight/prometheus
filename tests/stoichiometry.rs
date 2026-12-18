//! Stoichiometry oracles: `transpose(nu) * M = 0` for a mass-conserving network.

pub mod common;

use aequitas::systems::si::quantities::{AmountOfSubstance, Mass};
use aequitas::systems::si::units::{Gram, KilogramPerMole};
use eunomia::RealField;
use prometheus::{InvalidStoichiometry, MisshapedMasses, MolarMass, StoichiometricMatrix};

#[test]
fn water_formation_conserves_mass_exactly_f64() {
    let (nu, masses) = common::water_formation::<f64>();
    let residuals = nu.mass_residuals(&masses).expect("matching species count");
    assert_eq!(residuals.len(), 1);
    // -2*2 + -1*32 + 2*18 = 0; integers are binary64-exact, so the bit
    // pattern is the structural zero rather than a rounded near-zero.
    assert_eq!(residuals[0].as_base().to_bits(), 0.0f64.to_bits());
    assert!(
        nu.conserves_mass(&masses, MolarMass::from_base(0.0))
            .expect("matching species count")
    );
}

#[test]
fn water_formation_conserves_mass_exactly_f32() {
    let (nu, masses) = common::water_formation::<f32>();
    let residuals = nu.mass_residuals(&masses).expect("matching species count");
    assert_eq!(residuals[0].as_base().to_bits(), 0.0f32.to_bits());
    assert!(
        nu.conserves_mass(&masses, MolarMass::from_base(0.0))
            .expect("matching species count")
    );
}

#[test]
fn unbalanced_network_reports_nonzero_residual() {
    // H2 → H2O without oxygen: mass cannot balance.
    let nu = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [(0, 0, -1.0), (1, 0, 1.0)])
        .expect("in-range");
    let masses = [MolarMass::from_base(2.0), MolarMass::from_base(18.0)];
    let residual = nu.mass_residuals(&masses).expect("matching")[0];
    assert_eq!(residual.as_base().to_bits(), 16.0f64.to_bits());
    assert!(
        !nu.conserves_mass(&masses, MolarMass::from_base(0.0))
            .expect("matching")
    );
}

#[test]
fn rejects_empty_and_out_of_range_entries() {
    assert!(matches!(
        StoichiometricMatrix::<f64>::try_from_entries(0, 1, []),
        Err(InvalidStoichiometry::Empty)
    ));
    assert!(matches!(
        StoichiometricMatrix::<f64>::try_from_entries(1, 0, []),
        Err(InvalidStoichiometry::Empty)
    ));
    assert!(matches!(
        StoichiometricMatrix::<f64>::try_from_entries(1, 1, [(1, 0, 1.0)]),
        Err(InvalidStoichiometry::IndexOutOfRange {
            species: Some(1),
            reaction: None,
            n_species: 1,
            n_reactions: 1,
        })
    ));
}

#[test]
fn rejects_misshaped_molar_mass_vector() {
    let nu = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [(0, 0, -1.0), (1, 0, 1.0)])
        .expect("in-range");
    assert_eq!(
        nu.mass_residuals(&[MolarMass::from_base(1.0)]),
        Err(MisshapedMasses {
            n_species: 2,
            supplied: 1,
        })
    );
}

#[test]
fn public_matrix_accepts_current_eunomia_bound() {
    fn client<T: RealField>(matrix: &StoichiometricMatrix<T>) -> usize {
        matrix.n_species()
    }

    let matrix = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [])
        .expect("invariant: positive dimensions and an empty sparse payload form a valid matrix");
    assert_eq!(client(&matrix), 2);
}

#[test]
fn misshaped_masses_display_both_lengths() {
    let first = MisshapedMasses {
        n_species: 3,
        supplied: 5,
    };
    let second = MisshapedMasses {
        n_species: 7,
        supplied: 2,
    };
    assert_eq!(
        common::error_text(&first),
        "mass balance received 5 molar masses for 3 species"
    );
    assert_eq!(
        common::error_text(&second),
        "mass balance received 2 molar masses for 7 species"
    );
}

#[test]
fn empty_stoichiometry_displays_its_invariant() {
    assert_eq!(
        common::error_text(&InvalidStoichiometry::Empty),
        "a stoichiometric matrix needs at least one species and one reaction"
    );
}

/// A → B with M(A) = 2 kg/mol and M(B) = 1 kg/mol. The residual is −1 kg/mol.
fn unbalanced_ab() -> (StoichiometricMatrix<f64>, [MolarMass<f64>; 2]) {
    let nu = StoichiometricMatrix::try_from_entries(2, 1, [(0, 0, -1.0), (1, 0, 1.0)])
        .expect("in-range");
    let masses = [MolarMass::from_base(2.0), MolarMass::from_base(1.0)];
    (nu, masses)
}

#[test]
fn mass_residual_is_a_molar_mass_and_matches_the_scalar_sum() {
    let (nu, masses) = unbalanced_ab();
    let residual = nu.mass_residuals(&masses).expect("matching")[0];
    // −1·2 + 1·1 = −1 kg/mol, the same bits the unwrapped product produced.
    assert_eq!(residual.as_base().to_bits(), (-1.0_f64).to_bits());

    let half_kilogram = MolarMass::<f64>::from_base(0.5);
    let one_kilogram = MolarMass::<f64>::from_base(1.0);
    assert_eq!(
        half_kilogram.as_base().to_bits(),
        MolarMass::<f64>::from_unit::<KilogramPerMole>(0.5)
            .as_base()
            .to_bits()
    );
    assert!(!nu.conserves_mass(&masses, half_kilogram).expect("matching"));
    assert!(nu.conserves_mass(&masses, one_kilogram).expect("matching"));

    // 0.5 g/mol is Mass(0.5 g) / 1 mol, not the bare number 0.5.
    let half_gram_per_mole: MolarMass<f64> =
        Mass::from_unit::<Gram>(0.5) / AmountOfSubstance::from_base(1.0);
    assert_ne!(
        half_gram_per_mole.as_base().to_bits(),
        half_kilogram.as_base().to_bits()
    );
    assert_eq!(
        nu.conserves_mass(&masses, half_gram_per_mole)
            .expect("matching"),
        residual.as_base().abs() <= *half_gram_per_mole.as_base()
    );
    assert_eq!(
        nu.conserves_mass(&masses, half_kilogram).expect("matching"),
        residual.as_base().abs() <= *half_kilogram.as_base()
    );
}

#[test]
fn out_of_range_stoichiometry_displays_the_faulting_indices() {
    let out_of_range =
        |species, reaction, n_species, n_reactions| InvalidStoichiometry::IndexOutOfRange {
            species,
            reaction,
            n_species,
            n_reactions,
        };
    assert_eq!(
        common::error_text(&out_of_range(Some(4), None, 3, 2)),
        "entry outside the 3-species, 2-reaction matrix: species 4"
    );
    assert_eq!(
        common::error_text(&out_of_range(None, Some(9), 6, 8)),
        "entry outside the 6-species, 8-reaction matrix: reaction 9"
    );
    assert_eq!(
        common::error_text(&out_of_range(Some(11), Some(12), 5, 4)),
        "entry outside the 5-species, 4-reaction matrix: species 11, reaction 12"
    );
    assert_eq!(
        common::error_text(&out_of_range(None, None, 9, 10)),
        "entry outside the 9-species, 10-reaction matrix"
    );
}

#[test]
fn rejects_non_finite_coefficients_and_overflowing_duplicate_sums() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            StoichiometricMatrix::<f64>::try_from_entries(2, 3, [(1, 2, bad)]).err(),
            Some(InvalidStoichiometry::NonFiniteCoefficient {
                species: 1,
                reaction: 2,
            })
        );
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            StoichiometricMatrix::<f32>::try_from_entries(2, 1, [(0, 0, bad)]).err(),
            Some(InvalidStoichiometry::NonFiniteCoefficient {
                species: 0,
                reaction: 0,
            })
        );
    }

    assert_eq!(
        StoichiometricMatrix::<f64>::try_from_entries(2, 2, [(1, 0, f64::MAX), (1, 0, f64::MAX)])
            .err(),
        Some(InvalidStoichiometry::NonFiniteCoefficient {
            species: 1,
            reaction: 0,
        })
    );
    assert_eq!(
        StoichiometricMatrix::<f64>::try_from_entries(2, 2, [(0, 1, -f64::MAX), (0, 1, -f64::MAX)])
            .err(),
        Some(InvalidStoichiometry::NonFiniteCoefficient {
            species: 0,
            reaction: 1,
        })
    );
    assert_eq!(
        StoichiometricMatrix::<f32>::try_from_entries(1, 1, [(0, 0, f32::MAX), (0, 0, f32::MAX)])
            .err(),
        Some(InvalidStoichiometry::NonFiniteCoefficient {
            species: 0,
            reaction: 0,
        })
    );

    let summed = StoichiometricMatrix::<f64>::try_from_entries(1, 1, [(0, 0, -1.0), (0, 0, -1.0)])
        .expect("finite duplicate sum");
    assert_eq!(summed.coefficient(0, 0).to_bits(), (-2.0_f64).to_bits());
}

#[test]
fn non_finite_coefficient_displays_the_faulting_indices() {
    assert_eq!(
        common::error_text(&InvalidStoichiometry::NonFiniteCoefficient {
            species: 2,
            reaction: 4,
        }),
        "stoichiometric coefficient at species 2, reaction 4 must be finite"
    );
    assert_eq!(
        common::error_text(&InvalidStoichiometry::NonFiniteCoefficient {
            species: 0,
            reaction: 7,
        }),
        "stoichiometric coefficient at species 0, reaction 7 must be finite"
    );
}

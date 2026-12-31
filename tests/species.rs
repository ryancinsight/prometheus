//! The Species and Concentration boundary oracles.
//!
//! The first ensures the molar-mass dimension is correct by construction: the
//! binding `let mass: Mass<f64>` only compiles if `MolarMass` is exactly
//! `Mass / AmountOfSubstance`, so the type-level law is the oracle and the
//! numeric assertion is a value-semantic check on top of it.

pub mod common;

use aequitas::systems::si::quantities::{
    AmountOfSubstance, Mass, MolarConcentration, MolarMass as AequitasMolarMass,
};
use eunomia::{Tol, assert_close};
use prometheus::{Concentration, InvalidConcentration, MolarMass, NonPositiveMolarMass, Species};

#[test]
fn molar_mass_times_amount_is_mass() {
    // Water: 18 g/mol = 0.018 kg/mol in the SI base unit.
    let water = Species::<f64>::new("water", MolarMass::from_base(0.018))
        .expect("0.018 kg/mol is a valid molar mass");
    let amount = AmountOfSubstance::from_base(2.0); // 2 mol

    // Type-level oracle: this binding compiles only when `MolarMass` is the
    // quotient `Mass / AmountOfSubstance`.
    let mass: Mass<f64> = water.molar_mass() * amount;

    assert_close!(*mass.as_base(), 0.036, Tol::eps_scaled(8.0));

    // The prometheus name is the aequitas quantity, not a local duplicate.
    let same: AequitasMolarMass<f64> = water.molar_mass();
    assert_eq!(
        same.as_base().to_bits(),
        water.molar_mass().as_base().to_bits()
    );
}

#[test]
fn species_rejects_non_positive_molar_mass() {
    assert_eq!(
        Species::<f64>::new("zero", MolarMass::from_base(0.0)),
        Err(NonPositiveMolarMass)
    );
    assert_eq!(
        Species::<f64>::new("negative", MolarMass::from_base(-0.001)),
        Err(NonPositiveMolarMass)
    );
    assert_eq!(
        Species::<f64>::new("nan", MolarMass::from_base(f64::NAN)),
        Err(NonPositiveMolarMass)
    );
    assert_eq!(
        Species::<f64>::new("inf", MolarMass::from_base(f64::INFINITY)),
        Err(NonPositiveMolarMass)
    );
}

#[test]
fn concentration_accepts_non_negative_and_rejects_invalid() {
    let zero = Concentration::<f64>::new(MolarConcentration::from_base(0.0))
        .expect("zero concentration is the empty-species state");
    assert_close!(*zero.get().as_base(), 0.0, Tol::eps_scaled(8.0));

    let positive = Concentration::<f64>::new(MolarConcentration::from_base(1.5))
        .expect("positive concentration is valid");
    assert_close!(*positive.get().as_base(), 1.5, Tol::eps_scaled(8.0));

    assert_eq!(
        Concentration::<f64>::new(MolarConcentration::from_base(-0.1)),
        Err(InvalidConcentration)
    );
    assert_eq!(
        Concentration::<f64>::new(MolarConcentration::from_base(f64::NAN)),
        Err(InvalidConcentration)
    );
    assert_eq!(
        Concentration::<f64>::new(MolarConcentration::from_base(f64::INFINITY)),
        Err(InvalidConcentration)
    );
}

#[test]
fn non_positive_molar_mass_displays_its_invariant() {
    assert_eq!(
        common::error_text(&NonPositiveMolarMass),
        "molar mass must be strictly positive and finite"
    );
}

#[test]
fn invalid_concentration_displays_its_invariant() {
    assert_eq!(
        common::error_text(&InvalidConcentration),
        "concentration must be finite and non-negative"
    );
}

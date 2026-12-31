//! Reaction-enthalpy oracles: a hand-computed heat release and the derived
//! dimension `ReactionRate × MolarEnergy == VolumetricPowerDensity`.

pub mod common;

use aequitas::systems::si::quantities::{MolarEnergy, ReactionRate, VolumetricPowerDensity};
use eunomia::{Tol, assert_close};
use prometheus::{MisshapedEnthalpies, heat_release};

#[test]
fn heat_release_is_positive_for_exothermic_and_negative_for_endothermic() {
    // Exothermic: ΔH = -100 J/mol at r = 2 mol·m⁻³·s⁻¹ releases +200 W/m³.
    let delta_h = MolarEnergy::from_base(-100.0);
    let rate = ReactionRate::from_base(2.0);
    // The binding is the type-level oracle: it compiles only because
    // ReactionRate × MolarEnergy is exactly VolumetricPowerDensity.
    let q_f64: VolumetricPowerDensity<f64> =
        heat_release(&[rate], &[delta_h]).expect("parallel lengths");
    assert_close!(*q_f64.as_base(), 200.0, Tol::eps_scaled(8.0));

    let q_f32: VolumetricPowerDensity<f32> = heat_release(
        &[ReactionRate::from_base(2.0_f32)],
        &[MolarEnergy::from_base(-100.0_f32)],
    )
    .expect("parallel lengths");
    assert_eq!(q_f32.as_base().to_bits(), 200.0_f32.to_bits());

    // Endothermic: ΔH = +100 J/mol at r = 2 mol·m⁻³·s⁻¹ absorbs 200 W/m³ (-200 W/m³).
    let endo = heat_release(&[rate], &[MolarEnergy::from_base(100.0)]).expect("parallel lengths");
    assert_close!(*endo.as_base(), -200.0, Tol::eps_scaled(8.0));

    // Physical oracle: H₂ + ½O₂ → H₂O(g), ΔH° = -241.8 kJ/mol, r > 0 ⇒ q > 0.
    let h2o_heat = heat_release(
        &[ReactionRate::from_base(2.0_f64)],
        &[MolarEnergy::from_base(-241_800.0)],
    )
    .expect("parallel lengths");
    assert!(*h2o_heat.as_base() > 0.0);
    assert_close!(*h2o_heat.as_base(), 483_600.0, Tol::eps_scaled(8.0));
}

#[test]
fn heat_release_sums_across_reactions() {
    let rates = [ReactionRate::from_base(1.0), ReactionRate::from_base(3.0)];
    let enthalpies = [MolarEnergy::from_base(10.0), MolarEnergy::from_base(-20.0)];
    let q = heat_release(&rates, &enthalpies).expect("parallel lengths");
    // -(1·10 + 3·(-20)) = -(10 - 60) = +50 W/m³.
    assert_close!(*q.as_base(), 50.0, Tol::eps_scaled(8.0));

    let q_f32 = heat_release(
        &[
            ReactionRate::from_base(1.0_f32),
            ReactionRate::from_base(3.0_f32),
        ],
        &[
            MolarEnergy::from_base(10.0_f32),
            MolarEnergy::from_base(-20.0_f32),
        ],
    )
    .expect("parallel lengths");
    assert_eq!(q_f32.as_base().to_bits(), 50.0_f32.to_bits());
}

#[test]
fn zero_enthalpy_cancels_the_heat_release() {
    let rates = [
        ReactionRate::from_base(5.0_f64),
        ReactionRate::from_base(5.0_f64),
    ];
    let enthalpies = [
        MolarEnergy::from_base(7.0_f64),
        MolarEnergy::from_base(-7.0_f64),
    ];
    let q = heat_release(&rates, &enthalpies).expect("parallel lengths");
    assert_eq!(q.as_base().to_bits(), 0.0_f64.to_bits());

    let empty = heat_release::<f32>(&[], &[]).expect("empty parallel slices");
    assert_eq!(empty.as_base().to_bits(), 0.0_f32.to_bits());
}

#[test]
fn rejects_misshaped_enthalpies() {
    let rates = [ReactionRate::from_base(1.0)];
    assert_eq!(
        heat_release(&rates, &[]),
        Err(MisshapedEnthalpies {
            n_rates: 1,
            n_enthalpies: 0,
        })
    );
}

#[test]
fn misshaped_enthalpies_display_both_lengths() {
    let first = MisshapedEnthalpies {
        n_rates: 3,
        n_enthalpies: 5,
    };
    let second = MisshapedEnthalpies {
        n_rates: 7,
        n_enthalpies: 2,
    };
    assert_eq!(
        common::error_text(&first),
        "heat release received 5 enthalpies for 3 rates"
    );
    assert_eq!(
        common::error_text(&second),
        "heat release received 2 enthalpies for 7 rates"
    );
}

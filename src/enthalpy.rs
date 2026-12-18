//! Reaction enthalpy and volumetric heat release.
//!
//! A reaction's molar enthalpy `ΔHⱼ` (J/mol) times its rate `rⱼ`
//! (mol·m⁻³·s⁻¹) is a volumetric power (W/m³); negating and summing over
//! reactions gives the total heat-release rate `q = -Σⱼ rⱼ ΔHⱼ` — positive
//! for exothermic reactions (`ΔHⱼ < 0`) and negative for endothermic ones
//! (`ΔHⱼ > 0`), matching the source term a thermal balance adds
//! (`ρ c_p dT/dt = … + q`). Both terms are typed aequitas quantities, and the
//! product dimension is derived by aequitas multiplication rather than
//! asserted.

use aequitas::systems::si::quantities::{MolarEnergy, ReactionRate, VolumetricPowerDensity};
use eunomia::RealField;

/// A heat-release call received rate and enthalpy vectors of different
/// lengths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MisshapedEnthalpies {
    /// Number of reactions implied by the rate vector.
    pub n_rates: usize,
    /// Number of enthalpies supplied.
    pub n_enthalpies: usize,
}

impl core::fmt::Display for MisshapedEnthalpies {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self {
            n_rates,
            n_enthalpies,
        } = self;
        write!(
            f,
            "heat release received {n_enthalpies} enthalpies for {n_rates} rates"
        )
    }
}

impl core::error::Error for MisshapedEnthalpies {}

/// Total volumetric heat-release rate: `q = -Σⱼ rⱼ ΔHⱼ`.
///
/// `rates` and `enthalpies` are parallel, one entry per reaction. Under the
/// standard thermochemical convention (`ΔHⱼ < 0` for an exothermic reaction),
/// a positive rate yields a positive heat release (a heating source term for a
/// thermal balance), and an endothermic reaction yields a negative one. The
/// result has dimension power per volume, derived as
/// `ReactionRate × MolarEnergy`, so an enthalpy with the wrong dimension is a
/// compile error rather than a unit convention (the typed counterpart of the
/// mass-action and molar-mass oracles).
///
/// # Errors
///
/// Returns [`MisshapedEnthalpies`] when the two slices' lengths differ.
pub fn heat_release<T: RealField>(
    rates: &[ReactionRate<T>],
    enthalpies: &[MolarEnergy<T>],
) -> Result<VolumetricPowerDensity<T>, MisshapedEnthalpies> {
    if rates.len() != enthalpies.len() {
        return Err(MisshapedEnthalpies {
            n_rates: rates.len(),
            n_enthalpies: enthalpies.len(),
        });
    }

    let zero = VolumetricPowerDensity::from_base(T::ZERO);
    let enthalpy_rate = rates
        .iter()
        .zip(enthalpies)
        .fold(zero, |acc, (rate, enthalpy)| acc + *rate * *enthalpy);

    // Subtracting from zero preserves `+0.0` on exact cancellation (including
    // empty inputs) while flipping nonzero sums to the heat-release sign.
    Ok(zero - enthalpy_rate)
}

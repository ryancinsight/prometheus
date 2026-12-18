//! Mass-action reaction rates.
//!
//! A mass-action rate is `r = k · ∏ᵢ cᵢ^(νᵢ)`, taken over the reactants only.
//! With `r` in `mol·m⁻³·s⁻¹` and each `cᵢ` in `mol·m⁻³`, the overall order
//! `n = Σᵢ νᵢ` fixes the rate-constant dimension `[k] = [r]/[c]ⁿ =
//! mol¹⁻ⁿ·m³ⁿ⁻³·s⁻¹`: `s⁻¹` first order, `m³·mol⁻¹·s⁻¹` second order, and so
//! on. `k` is therefore a *typed* aequitas quantity, never a bare scalar, and
//! its dimension is checked against the reaction's total order
//! ([ADR 0002]; atlas ADR 0058): a temperature cannot be passed where a rate
//! constant is meant, a frequency cannot be passed where a first-order
//! constant is meant, and a first-order constant cannot drive a second-order
//! reaction.
//!
//! The temperature dependence that produces `k(T)` is Proteus's contract
//! (ADR 0055 R4) and is never reimplemented here.
//!
//! [ADR 0002]: https://github.com/ryancinsight/prometheus/blob/main/docs/adr/0002-rate-constant-typing.md

use aequitas::Quantity;
use aequitas::systems::si::quantities::ReactionRate;
use eunomia::RealField;

use crate::concentration::Concentration;

mod dimension;

pub use dimension::RateConstantDimension;

/// Second-order rate-constant dimension, aequitas `SecondOrderRateCoefficient`.
///
/// `m³·mol⁻¹·s⁻¹` with [`BaseSemantics`](aequitas::dimension::BaseSemantics),
/// the same dimension `ReactionRate / MolarConcentration²` derives.
pub use aequitas::systems::si::dimensions::SecondOrderRateCoefficient as SecondOrderConstantDimension;
/// Third-order rate-constant dimension, aequitas `ThirdOrderRateCoefficient`.
///
/// `m⁶·mol⁻²·s⁻¹` with [`BaseSemantics`](aequitas::dimension::BaseSemantics).
pub use aequitas::systems::si::dimensions::ThirdOrderRateCoefficient as ThirdOrderConstantDimension;

/// A reaction order: the non-negative integer exponent on one species
/// concentration in the mass-action product.
///
/// The newtype is the same size as `u32`. It is not a species index, so a
/// network reactant cannot swap the two integers. The mass-action kernel
/// reads [`Order::get`] once per reactant and exponentiates that raw integer.
#[repr(transparent)]
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Order(u32);

impl Order {
    /// Exponent zero: the species is absent from the product.
    pub const ZERO: Self = Self(0);

    /// Exponent `exponent`.
    pub const fn new(exponent: u32) -> Self {
        Self(exponent)
    }

    /// The exponent as a `u32`.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl From<u32> for Order {
    #[inline]
    fn from(exponent: u32) -> Self {
        Self::new(exponent)
    }
}

/// First-order rate constant, in s⁻¹.
///
/// This is aequitas [`FirstOrderRateConstant`](aequitas::systems::si::quantities::FirstOrderRateConstant).
/// Untagged reciprocal time is also a [`Frequency`](aequitas::systems::si::quantities::Frequency),
/// so it is not a first-order constant. A nuclear
/// [`DecayConstant`](aequitas::systems::si::quantities::DecayConstant) converts
/// only through [`FirstOrderRateConstant::from_decay_constant`](aequitas::systems::si::quantities::FirstOrderRateConstant::from_decay_constant).
///
/// Aequitas multiplication and division drop the semantic marker, so
/// `ReactionRate / MolarConcentration` is untagged reciprocal time and does
/// not implement [`RateConstantDimension`]. Build this constant with
/// `from_base` or `from_unit` (`PerSecond`, `PerMinute`, `PerHour`).
pub type FirstOrderConstant<T> = aequitas::systems::si::quantities::FirstOrderRateConstant<T>;
/// Second-order rate constant, in m³·mol⁻¹·s⁻¹.
///
/// This is aequitas [`SecondOrderRateCoefficient`](aequitas::systems::si::quantities::SecondOrderRateCoefficient).
pub type SecondOrderConstant<T> = aequitas::systems::si::quantities::SecondOrderRateCoefficient<T>;
/// Third-order rate constant, in m⁶·mol⁻²·s⁻¹.
///
/// This is aequitas [`ThirdOrderRateCoefficient`](aequitas::systems::si::quantities::ThirdOrderRateCoefficient).
pub type ThirdOrderConstant<T> = aequitas::systems::si::quantities::ThirdOrderRateCoefficient<T>;

/// A rate constant was dimensioned for an overall order that differs from the
/// sum of the reactant orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateOrderMismatch {
    /// Overall order the coefficient's dimension belongs to.
    pub coefficient_order: i32,
    /// Sum of the reactant orders, saturating at `u64::MAX`.
    pub reactant_order: u64,
}

impl core::fmt::Display for RateOrderMismatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "rate constant of order {} cannot drive a reaction of order {}",
            self.coefficient_order, self.reactant_order
        )
    }
}

impl core::error::Error for RateOrderMismatch {}

/// A rate-law call received an invalid rate constant or mismatched reactant
/// orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidRate {
    /// The rate coefficient was `NaN` or infinite.
    NonFiniteRate,
    /// The rate coefficient was negative.
    NegativeRate,
    /// The rate coefficient's dimension belongs to a different overall order
    /// than the sum of the reactant orders.
    OrderMismatch(RateOrderMismatch),
}

impl core::fmt::Display for InvalidRate {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NonFiniteRate => f.write_str("rate coefficient must be finite"),
            Self::NegativeRate => f.write_str("rate coefficient must be non-negative"),
            Self::OrderMismatch(mismatch) => core::fmt::Display::fmt(mismatch, f),
        }
    }
}

impl core::error::Error for InvalidRate {}

/// Reject a non-finite or negative rate coefficient, matching
/// `ReactionNetwork::new`'s validation policy.
fn check_coefficient<T: RealField>(coefficient: T) -> Result<(), InvalidRate> {
    if !coefficient.is_finite() {
        return Err(InvalidRate::NonFiniteRate);
    }
    if coefficient < T::ZERO {
        return Err(InvalidRate::NegativeRate);
    }
    Ok(())
}

/// A rate constant whose reaction order was read from its dimension.
///
/// Built from a typed [`Quantity`] whose dimension implements
/// [`RateConstantDimension`], it erases the order-dependent dimension into a
/// runtime order so that constants of different orders can share one
/// container, such as the reaction list of a network. A dimension outside the
/// range
/// [`RateConstantDimension`] admits does not convert:
///
/// ```compile_fail,E0271
/// # use aequitas::Quantity;
/// # use aequitas::dimension::{BaseSemantics, Dimension};
/// # use prometheus::rate::RateConstant;
/// # use typenum::{N1, N3, Negate, PInt, Prod, Shleft, Sum, U1, U2, U32, Z0};
/// type Amount = Negate<PInt<Sum<Shleft<U1, U32>, U2>>>;
/// type Huge = Quantity<f64, Dimension<Prod<Amount, N3>, Z0, N1, Z0, Z0, Amount, Z0, BaseSemantics>>;
/// let _ = RateConstant::from(Huge::from_base(1.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateConstant<T> {
    coefficient: T,
    order: i32,
}

impl<T> RateConstant<T> {
    /// Overall reaction order this constant is dimensioned for.
    #[must_use]
    pub const fn order(&self) -> i32 {
        self.order
    }
}

impl<T: Copy> RateConstant<T> {
    /// Scalar value in the base SI unit of its order-dependent dimension.
    ///
    /// # Examples
    ///
    /// ```
    /// use prometheus::rate::{FirstOrderConstant, RateConstant};
    ///
    /// let k = RateConstant::from(FirstOrderConstant::from_base(0.5_f64));
    /// assert_eq!(k.order(), 1);
    /// assert_eq!(k.base().to_bits(), 0.5_f64.to_bits());
    /// ```
    #[must_use]
    pub const fn base(&self) -> T {
        self.coefficient
    }
}

impl<T, D: RateConstantDimension> From<Quantity<T, D>> for RateConstant<T> {
    fn from(coefficient: Quantity<T, D>) -> Self {
        Self {
            coefficient: coefficient.into_base(),
            order: D::ORDER,
        }
    }
}

/// Add one reactant order to a running sum, saturating at `u64::MAX`.
///
/// Its own function so the saturation edges are tested at the step: a sum
/// reaches `u64::MAX` only past `2³²` orders.
fn accumulate_order(total: u64, order: u32) -> u64 {
    total.saturating_add(u64::from(order))
}

/// Compare a declared overall order with the sum of the reactant orders.
///
/// The sum is formed in `u64`, saturating, so no input wraps; a negative
/// declared order equals no sum.
pub(crate) fn check_order(
    declared: i32,
    reactant_orders: impl IntoIterator<Item = u32>,
) -> Result<(), RateOrderMismatch> {
    let reactant_order = reactant_orders.into_iter().fold(0_u64, accumulate_order);
    if u64::try_from(declared).is_ok_and(|declared| declared == reactant_order) {
        Ok(())
    } else {
        Err(RateOrderMismatch {
            coefficient_order: declared,
            reactant_order,
        })
    }
}

/// Compute a mass-action reaction rate: `r = k · ∏ᵢ cᵢ^(νᵢ)`.
///
/// `coefficient` is the already-evaluated rate constant, typed with its
/// order-dependent dimension (`FirstOrderConstant`, `SecondOrderConstant`,
/// `ThirdOrderConstant`, or `ReactionRate` itself for zero order). Each
/// `(νᵢ, cᵢ)` term is a reaction order paired with that species' validated
/// [`Concentration`]. The result is a [`ReactionRate`], the net production in
/// mol·m⁻³·s⁻¹.
///
/// A species absent from the reaction has order zero and is omitted. The
/// coefficient must be finite and non-negative (matching
/// `ReactionNetwork::new`), and its dimension must match the reaction's total
/// order `Σ νᵢ`: a dimension that is no rate constant does not compile, and a
/// bad coefficient or order mismatch returns [`InvalidRate`].
///
/// # Errors
///
/// Returns [`InvalidRate::NonFiniteRate`] when `coefficient` is `NaN` or
/// infinite, [`InvalidRate::NegativeRate`] when `coefficient` is negative, and
/// [`InvalidRate::OrderMismatch`] when the order of `coefficient`'s dimension
/// differs from the sum of the reactant orders.
///
/// # Examples
///
/// ```
/// use aequitas::systems::si::quantities::{MolarConcentration, ReactionRate};
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{FirstOrderConstant, Order, mass_action_rate};
///
/// // First order: A -> B, rate = k·c_A with k in s⁻¹.
/// let k = FirstOrderConstant::from_base(0.5);
/// let c = Concentration::new(MolarConcentration::from_base(2.0))?;
/// let rate: ReactionRate<f64> = mass_action_rate(k, &[(Order::new(1), c)])?;
/// assert_eq!(*rate.as_base(), 1.0);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
///
/// A first-order constant cannot drive a second-order reaction:
///
/// ```
/// use aequitas::systems::si::quantities::MolarConcentration;
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{
///     FirstOrderConstant, InvalidRate, Order, RateOrderMismatch, mass_action_rate,
/// };
///
/// let k = FirstOrderConstant::from_base(0.5);
/// let c = Concentration::new(MolarConcentration::from_base(2.0))?;
/// assert!(matches!(
///     mass_action_rate(k, &[(Order::new(2), c)]),
///     Err(InvalidRate::OrderMismatch(RateOrderMismatch {
///         coefficient_order: 1,
///         reactant_order: 2,
///     })),
/// ));
/// # Ok::<(), prometheus::concentration::InvalidConcentration>(())
/// ```
///
/// A quantity that is no rate constant does not compile, where the
/// first-order constant above does. A duration, an acoustic frequency, and a
/// nuclear decay constant are three such quantities:
///
/// ```compile_fail,E0277
/// use aequitas::systems::si::quantities::Time;
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{Order, mass_action_rate};
///
/// # fn check(c: Concentration<f64>) {
/// let not_a_constant = Time::from_base(0.5);
/// let _ = mass_action_rate(not_a_constant, &[(Order::new(1), c)]);
/// # }
/// ```
///
/// ```compile_fail,E0271
/// use aequitas::systems::si::quantities::Frequency;
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{Order, mass_action_rate};
///
/// # fn check(c: Concentration<f64>) {
/// let drive = Frequency::from_base(20.0e3);
/// let _ = mass_action_rate(drive, &[(Order::new(1), c)]);
/// # }
/// ```
///
/// ```compile_fail,E0277
/// use aequitas::systems::si::quantities::DecayConstant;
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{Order, mass_action_rate};
///
/// # fn check(c: Concentration<f64>) {
/// let lambda = DecayConstant::from_base(0.5);
/// let _ = mass_action_rate(lambda, &[(Order::new(1), c)]);
/// # }
/// ```
pub fn mass_action_rate<T, D>(
    coefficient: Quantity<T, D>,
    reactants: &[(Order, Concentration<T>)],
) -> Result<ReactionRate<T>, InvalidRate>
where
    T: RealField,
    D: RateConstantDimension,
{
    check_coefficient(*coefficient.as_base())?;
    check_order(D::ORDER, reactants.iter().map(|(order, _)| order.get()))
        .map_err(InvalidRate::OrderMismatch)?;
    let factor = mass_action_product(
        *coefficient.as_base(),
        reactants
            .iter()
            .map(|(order, concentration)| (*concentration.get().as_base(), order.get())),
    );
    Ok(ReactionRate::from_base(factor))
}

/// First-order mass-action rate: `r = k·c`, with the result dimension derived
/// by aequitas multiplication rather than asserted.
///
/// `FirstOrderConstant × MolarConcentration` is exactly `ReactionRate`.
/// Aequitas multiplication normalizes the semantic marker, and the tagged
/// first-order constant times a molar concentration is the untagged reaction
/// rate, so this binding compiles only for those two dimensions. A frequency,
/// a temperature, or a wrong-order constant is a compile error.
///
/// # Errors
///
/// Returns [`InvalidRate::NonFiniteRate`] when `coefficient` is `NaN` or
/// infinite and [`InvalidRate::NegativeRate`] when `coefficient` is negative.
///
/// # Examples
///
/// ```
/// use aequitas::systems::si::quantities::{MolarConcentration, ReactionRate};
/// use prometheus::concentration::Concentration;
/// use prometheus::rate::{FirstOrderConstant, first_order_rate};
///
/// let k = FirstOrderConstant::from_base(0.5);
/// let c = Concentration::new(MolarConcentration::from_base(2.0))?;
/// let rate: ReactionRate<f64> = first_order_rate(k, c)?;
/// assert_eq!(*rate.as_base(), 1.0);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
pub fn first_order_rate<T: RealField>(
    coefficient: FirstOrderConstant<T>,
    concentration: Concentration<T>,
) -> Result<ReactionRate<T>, InvalidRate> {
    check_coefficient(*coefficient.as_base())?;
    Ok(coefficient * concentration.get())
}

/// The mass-action product `k · ∏ᵢ cᵢ^νᵢ`: a rate coefficient scaled by each
/// reactant base raised to its reaction order.
///
/// Each term is a `(base, order)` pair, where the base is a molar
/// concentration or a component of the integrated state vector, so the same
/// product serves the typed [`mass_action_rate`], the reaction network's
/// derivative, and its analytic Jacobian (which re-forms the product with one
/// exponent decremented). Integer exponentiation is multiplication-only, so
/// the product stays defined at zero concentration and the Jacobian never
/// divides.
///
/// Every `u32` order is honoured exactly: the factor is `base^order`, sign
/// included, never a power of a clamped exponent.
#[inline]
pub(crate) fn mass_action_product<T, I>(coefficient: T, terms: I) -> T
where
    T: RealField,
    I: IntoIterator<Item = (T, u32)>,
{
    terms.into_iter().fold(coefficient, |acc, (base, order)| {
        acc * reaction_power(base, order)
    })
}

/// `base^order` for the full `u32` order range, by multiplication only.
///
/// [`eunomia::FloatElement::powi`], a supertrait method of [`RealField`],
/// takes an `i32`, which cannot hold an order above
/// `i32::MAX`. For such an order, `order = 2·half + parity` with
/// `half ≤ i32::MAX`, so the factor is `(base^half)² · base^parity`; the
/// recursion therefore ends after one halving. Every step is a product in `T`,
/// so a zero base stays defined and the parity of a negative base is kept.
///
/// A chain of products forming `base^order` carries `order − 1` rounding
/// factors whatever its shape, so, absent overflow and underflow and when
/// `(order − 1)·u < 1`, the relative error is at most `γ(order − 1)` with
/// `γ(m) = m·u / (1 − m·u)` and `u` the unit roundoff. `γ(m)` is undefined at
/// `m·u = 1` and negative above it, so no bound exists for `m·u ≥ 1`: at
/// `f32`, `u = 2⁻²⁴` excludes every order above `2²⁴`.
#[inline]
fn reaction_power<T: RealField>(base: T, order: u32) -> T {
    if let Ok(exponent) = i32::try_from(order) {
        T::powi(base, exponent)
    } else {
        let half = reaction_power(base, order >> 1);
        let square = half * half;
        if order & 1 == 0 {
            square
        } else {
            square * base
        }
    }
}

#[cfg(test)]
mod tests;

# Changelog

All notable changes are documented here, following a keep-a-changelog shape.

## [Unreleased]

## [0.5.1] - 2026-12-30

### Fixed

- [patch] Delegated `mass_action_product` and `ImplicitSystem::jacobian` to
  `eunomia::carried_power_product` (`eunomia 0.14.3`), recovering representable
  products across intermediate overflow, underflow, and subnormal power
  rounding while preserving the ordinary normal-range fast path (#131).
- [patch] Migrated test `assert_close` helpers onto `eunomia::assert_close!`
  and `eunomia::Tol` (`ryancinsight/eunomia#326`).

## [0.5.0] - 2026-12-29

### Changed

- [major] `heat_release` returns `q = -Σⱼ rⱼ ΔHⱼ` (positive for exothermic
  reactions with `ΔHⱼ < 0`, negative for endothermic ones), matching the
  source term a thermal balance adds (`#117`).
- [major] `InvalidStoichiometry` adds `NonFiniteCoefficient { species,
  reaction }`, and `StoichiometricMatrix::try_from_entries` rejects non-finite
  coefficients and overflowing duplicate slot sums (`#119`).
- [major] `mass_action_rate` and `first_order_rate` take validated
  `Concentration<T>` values, reject non-finite or negative rate constants to
  match `ReactionNetwork::new`, and return `Result<ReactionRate<T>,
  InvalidRate>` (`#118`).

## [0.3.0] - 2026-12-17

### Added

- `ReactionNetwork::reaction_rates` writes each reaction's mass-action rate
  into a caller-owned `[ReactionRate<T>]`, the vector `heat_release` consumes.
  It shares the mass-action product with `evaluate`. `n_reactions` reports the
  length of that buffer.
- `Order` and `SpeciesIndex` newtypes, and `Reactant { species, order }`, so a
  reactant cannot swap its species and its order.

### Changed

- [major] `FirstOrderConstant<T>` is aequitas `FirstOrderRateConstant<T>`. An
  untagged reciprocal time, which is also a `Frequency`, is not a first-order
  rate constant, and neither is a `DecayConstant` (use
  `FirstOrderConstant::from_decay_constant`). Orders other than 1 stay
  `BaseSemantics`. `SecondOrderConstant` and `ThirdOrderConstant` are the
  aequitas `SecondOrderRateCoefficient` and `ThirdOrderRateCoefficient`, the
  same types as the dimensions previously derived here. `mass_action_rate`
  takes `(Order, MolarConcentration<T>)`. See
  [ADR 0002](docs/adr/0002-rate-constant-typing.md) and the
  [migration guide](docs/migration.md).
- [major] `Reaction<T>` is `(RateConstant<T>, Vec<Reactant>)`. A
  `(usize, u32)` reactant list no longer compiles.
- [major] `mass_residuals` returns `Vec<MolarMass<T>>` and `conserves_mass`
  compares that residual with a `MolarMass<T>` tolerance. `MolarMass` is
  re-exported from aequitas; the local `MolarMassDimension` derivation is
  gone. `StateDimensionMismatch` records `expected_output`.

## [0.2.0] - 2026-12-16

### Changed

- [major] The optional reaction network adapter now implements the Horae 0.7
  `ExplicitSystem` trait. Update callers using the adapter to Horae 0.7.

## [0.1.0] - 2026-12-14

First crates.io release, as `prometheus-kinetics` (library path `prometheus`).

### Added

- `Display` and `core::error::Error` for `InvalidNetwork`,
  `StateDimensionMismatch`, `InvalidStoichiometry`, `MisshapedMasses`,
  `MisshapedRates`, `MisshapedEnthalpies`, `InvalidConcentration` and
  `NonPositiveMolarMass`.
- `rate::RateConstantDimension`: the dimensions `mol^(1-n)·m^(3n-3)·s⁻¹` of a
  mass-action rate constant of overall order `n`, with `ORDER` read from the
  amount exponent. The exponent lies in `-(2³¹-2)` to `2³¹-1`, so the order is
  an `i32`; every other dimension has no implementation, and the trait is
  sealed, so no downstream type can implement it. See
  [ADR 0002](docs/adr/0002-rate-constant-typing.md).
- `RateConstant<T>`: a rate constant that keeps its value and the reaction
  order read from its dimension, built from a typed quantity with `.into()`.
  See [ADR 0002](docs/adr/0002-rate-constant-typing.md).
- `network::Reaction<T>`: the `(RateConstant<T>, Vec<(usize, Order)>)` pair
  that `ReactionNetwork::new` takes for each reaction.
- Phase 0 core: a `Species` type carrying a strictly positive molar mass (typed
  as `Mass / AmountOfSubstance`, verified by a type-level oracle), and a
  validated `Concentration` boundary that rejects negative, `NaN`, and infinite
  molar concentrations.
- Sparse `StoichiometricMatrix` over Leto COO storage, with the mass-conservation
  oracle νᵀ M = 0 exercised on the water-formation network at `f32` and `f64`.
- Mass-action rate laws with arbitrary integer reaction order, verified
  against zeroth-, first-, second-, and third-order closed forms. Rate
  constants are typed aequitas quantities (`FirstOrderConstant`,
  `SecondOrderConstant`, `ThirdOrderConstant`) rather than bare scalars, and
  `first_order_rate` derives its `ReactionRate` result by aequitas
  multiplication so a wrong-order constant is a compile error. The rate
  coefficient's temperature dependence is Proteus's contract (ADR 0055 R4)
  and is not reimplemented here.
- Net production `omega = nu · r` on the stoichiometric matrix, returning
  typed `ReactionRate` values, with a hand-computed water-formation network
  and the element-conservation identity `sum M_i omega_i = 0` as oracles.
- Reaction enthalpy `q = Σ rⱼ ΔHⱼ` (`heat_release`) as the typed coupling term
  a thermal balance consumes; the `ReactionRate × MolarEnergy ==
  VolumetricPowerDensity` dimension is derived, not asserted.
- Zero-dimensional integration through Horae: `ReactionNetwork` implements
  `horae::ExplicitSystem` computing `dC/dt = ν·r` from its stoichiometric
  matrix and per-reaction mass-action rates, with fixed-step RK4 recovering
  the first-order, second-order (`2A → B`), and reversible-equilibrium
  (`c_B/c_A → K_eq`) closed forms; the refinement oracle recovers RK4's fourth
  order, and the balanced-network invariants (mass conservation and
  non-negativity) hold under integration.

### Changed

- Check the rate-constant dimension against the reaction order in
  `mass_action_rate`. A rate constant's dimension is
  `mol^(1-n)·m^(3n-3)·s⁻¹` for overall order `n`; the function now returns
  `Result<ReactionRate<T>, RateOrderMismatch>`, rejects a coefficient of
  another order, and no longer compiles for a quantity that is no rate
  constant. A rate-constant dimension has an amount exponent from `-(2³¹-2)`
  to `2³¹-1`, so its order is an `i32`. `ReactionNetwork::new` takes
  `RateConstant<T>` per reaction (built from a typed quantity with `.into()`)
  and returns `InvalidNetwork::OrderMismatch` on a mismatch;
  `InvalidNetwork::NonFiniteRate` no longer covers negative coefficients,
  which are `NegativeRate`, and `InvalidNetwork` is `#[non_exhaustive]`. This
  is a breaking change (0.1.0 to 0.2.0): a return type, a generic bound and
  an enum change. See
  [ADR 0002](docs/adr/0002-rate-constant-typing.md) and the
  [migration guide](docs/migration.md).
- Advance the public provider cohort to Eunomia 0.13. The manifest requires
  `aequitas` 0.11.0, `eunomia` 0.13.1, the optional `leto` 0.53.0 and the
  optional `horae-time` 0.6.0, and the lock resolves all four from the
  crates.io registry; Leto no longer comes from a git revision. Each is a
  pre-1.0 minor whose types appear in Prometheus's public API (`RealField`
  bounds, Aequitas quantities, the Horae `ExplicitSystem`/`ImplicitSystem`
  implementations), so a consumer moves them together: code generic over an
  earlier Eunomia `RealField`, or passing Aequitas quantities of another line,
  no longer satisfies Prometheus's public bounds. The Eunomia floor is 0.13.1
  rather than 0.13.0 because 0.13.0 took the exact wide-accumulator path for
  every complex float product (about 19x slower); 0.13.1 gives the same
  results. Prometheus needed no source change: it performs no unit
  conversion, complex arithmetic or integer division, so Eunomia 0.13's
  single-rounding `UnitScalar`, `Complex<T>` bound and integer
  division-by-zero panic do not reach it, and every test passes unchanged.
  `scripts/lockfile.py` now diagnoses an overlay-flattened lock only when the
  manifest still declares a first-party git dependency, since a registry-only
  graph legitimately has none. See
  [ADR 0001](docs/adr/0001-provider-cohort-contract.md) and the
  [migration guide](docs/migration.md).
- The optional time-integration dependency is declared as the registry package
  `horae-time` (the `horae` name belongs to another crates.io owner). Its library
  name stays `horae`, so every `use horae::` path is unchanged.

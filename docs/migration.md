# Migration

## 0.3.0: tagged first-order constants, named reactants, molar-mass residuals

`prometheus-kinetics` 0.3.0 changes the public kinetics boundary. The numeric
results of a call that still type-checks are unchanged.

The consumer that pins 0.2.0 today is panacea
`verification/compartment-pk`. It builds a `ReactionNetwork` with
`vec![(0, 1)]` reactants and constructs `StateDimensionMismatch` without
`expected_output`; both need the updates below, and its
`FirstOrderConstant::from_base` calls stay valid. kwavers and CFDrs are the
kinetics consumers named by the typing issues and do not yet depend on this
crate. When they do, a `Frequency` will not pass as a first-order constant.

### First-order constants

`FirstOrderConstant<T>` is aequitas `FirstOrderRateConstant<T>`, not
`ReciprocalTime<T>`. A `Frequency`, a bare `ReciprocalTime`, and a
`DecayConstant` no longer convert. Build the constant with `from_base` or
`from_unit::<PerSecond>` / `PerMinute` / `PerHour`. A nuclear decay constant
crosses through `FirstOrderConstant::from_decay_constant`.

`ReactionRate / MolarConcentration` is untagged reciprocal time, because
aequitas multiplication drops the semantic marker. That quotient is also a
`Frequency`, so it is not a rate constant. Retag an intentional quotient with
`FirstOrderConstant::from_base`.

`SecondOrderConstant` and `ThirdOrderConstant` are now the aequitas names
`SecondOrderRateCoefficient` and `ThirdOrderRateCoefficient`. Those are the
same types as the dimensions this crate used to derive.

```ignore
// Before
let k = ReciprocalTime::from_base(0.5);
let rate = mass_action_rate(k, &[(1, c)])?;
// After
let k = FirstOrderConstant::from_base(0.5);
let rate = mass_action_rate(k, &[(Order::new(1), c)])?;
```

### Reactants

`Order` is a newtype over `u32`. A network reaction's reactant list is
`Vec<Reactant>`, not `Vec<(usize, u32)>`. `Reactant::new` takes a
`SpeciesIndex` and an `Order`.

```ignore
// Before
vec![(FirstOrderConstant::from_base(0.04).into(), vec![(0, 1)])]
// After
vec![(
    FirstOrderConstant::from_base(0.04).into(),
    vec![Reactant::new(SpeciesIndex::new(0), Order::new(1))],
)]
```

### Mass balance and per-reaction rates

`mass_residuals` returns `Vec<MolarMass<T>>`. `conserves_mass` takes
`tolerance: MolarMass<T>`. `MolarMass` is aequitas's quantity; values already
built with `MolarMass::from_base` keep their base-unit numbers.
`species::MolarMassDimension` is removed.

`ReactionNetwork::reaction_rates` writes each reaction's mass-action rate into
a caller-owned `&mut [ReactionRate<T>]`. `StateDimensionMismatch` carries
`expected_output`, the length that call required.

```ignore
// Before
let residuals: Vec<f64> = nu.mass_residuals(&masses)?;
let conserved = nu.conserves_mass(&masses, 1.0e-12)?;
// After
let residuals: Vec<MolarMass<f64>> = nu.mass_residuals(&masses)?;
let conserved = nu.conserves_mass(&masses, MolarMass::from_base(1.0e-12))?;
```

## Rate-constant order check

`mass_action_rate` checks the rate constant against the reaction order
([ADR 0002](adr/0002-rate-constant-typing.md)) and returns
`Result<ReactionRate<T>, RateOrderMismatch>`: handle the error or `?` it. The
coefficient must be a rate-constant quantity (`ReactionRate`,
`FirstOrderConstant`, `SecondOrderConstant`, `ThirdOrderConstant`, or another
dimension `mol^(1-n)·m^(3n-3)·s⁻¹`) whose order `n` equals the sum of the
reactant orders. A generic caller adds the bound `D: RateConstantDimension` to
the dimension parameter of the quantity it passes; the amount exponent of such
a dimension lies in `-(2³¹-2)` to `2³¹-1`.
`RateConstantDimension` is sealed: a type of your own cannot implement it, so
a coefficient reaches `mass_action_rate` only as an aequitas quantity of one of
those dimensions.

```ignore
// Before
let rate = mass_action_rate(k, &[(1, c)]);
// After
let rate = mass_action_rate(k, &[(1, c)])?;
```

`ReactionNetwork::new` takes a `RateConstant<T>` per reaction: convert the typed
quantity with `.into()`; a bare scalar no longer compiles. Match
`InvalidNetwork::NegativeRate` for a negative coefficient (`NonFiniteRate`
covers only `NaN` and infinity) and `OrderMismatch` for a coefficient of
another order. `InvalidNetwork` is `#[non_exhaustive]`, so a `match` on it
needs a wildcard arm.

```ignore
// Before
ReactionNetwork::new(nu, vec![(0.04, vec![(0, 1)])])?;
// After
ReactionNetwork::new(
    nu,
    vec![(FirstOrderConstant::from_base(0.04).into(), vec![(0, 1)])],
)?;
```

## Provider cohort: Eunomia 0.13, Aequitas 0.11, Horae Time 0.6 and Leto 0.53

Prometheus public generic types bind their scalar to Eunomia's `RealField`,
and its public signatures use Aequitas quantity types. Update a consumer as one
dependency-cohort change. The manifest requires `aequitas` 0.11.0, `eunomia`
0.13.1, the optional `leto` 0.53.0 and the optional `horae-time` 0.6.0.

1. Require the provider lines the manifest names: Eunomia 0.13 (0.13.1 or
   later) and Aequitas 0.11. Quantity types such as `ReactionRate<T>`,
   `MolarEnergy<T>` and `VolumetricPowerDensity<T>` appear in public
   signatures, and an Aequitas line other than 0.11 supplies different nominal
   types, as an Eunomia line other than 0.13 supplies a different `RealField`.
   A consumer that names `horae-time` directly requires Horae Time 0.6, the
   line behind the `ExplicitSystem` and `ImplicitSystem` implementations of
   `ReactionNetwork<T>`. The sparse storage behind `StoichiometricMatrix<T>`
   is Leto 0.53; no Leto type appears in a public signature, so a consumer
   that names `leto` selects the same line as cohort policy.
2. Import `RealField` from Eunomia 0.13.
3. Recompile generic bounds that mention `prometheus::StoichiometricMatrix<T>`
   or another Prometheus public type with `T: eunomia::RealField`.
4. Regenerate the standalone lockfile and verify that one Eunomia, one
   Aequitas, one Horae Time and one Leto source each resolve throughout the
   consumer graph.
   The Prometheus lockfile takes all four from the crates.io registry.

Prometheus's own results do not change with this cohort: it performs no unit
conversion, complex arithmetic or integer division, which is where the Eunomia
0.13 behaviour changes lie.

Before:

```ignore
// `RealField` resolves from Eunomia 0.12.
fn client<T: eunomia::RealField>(_: &prometheus::StoichiometricMatrix<T>) {}
```

After:

```rust
use eunomia::RealField; // Eunomia 0.13
use prometheus::StoichiometricMatrix;

fn client<T: RealField>(_: &StoichiometricMatrix<T>) {}
```

Prometheus provides no legacy trait adapter. Updating only Prometheus while a
consumer retains Eunomia 0.12 leaves two distinct `RealField` traits and fails
with `E0277` at the public type bound.

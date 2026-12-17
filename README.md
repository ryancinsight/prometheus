# Prometheus

Species mass balance for the [Atlas](https://github.com/ryancinsight/atlas)
stack. Prometheus owns the transformation side of chemical kinetics —
species identity, stoichiometry, mass-action rate laws, net production, and
reaction enthalpy — and its zero-dimensional integration. It owns neither the
transport of species (the balance domain carries that discretization) nor the
rate-coefficient temperature response (Proteus owns `k(T)`; atlas ADR 0055
and ADR 0058).

The registry name is `prometheus-kinetics` because `prometheus` on crates.io
is the metrics client; the import path is restored to `prometheus` via
`[lib] name`.

Prometheus public generic types use the Eunomia 0.13 scalar contract, its public
signatures use Aequitas 0.11 quantity types and Horae Time 0.6 systems, and its
sparse storage is the Leto 0.53 contract. Consumers moving from the earlier provider line follow the
[provider cohort migration](docs/migration.md); [ADR
0001](docs/adr/0001-provider-cohort-contract.md) records the breaking nominal
trait transition.

## Scope

Phase 0 is homogeneous reaction networks and their zero-dimensional
integration. Reactive-transport discretization, combustion closure,
heterogeneous and surface reactions, plasma chemistry, electrochemistry, and
phase equilibrium are later phases, and none is scaffolded.

A rate constant is a typed aequitas quantity whose dimension encodes its
reaction order, `mol^(1-n)·m^(3n-3)·s⁻¹` for overall order `n`. Order 1 is
aequitas `FirstOrderRateConstant`, not an untagged frequency. Mass-action
rates and `ReactionNetwork` reject a constant whose order differs from the sum
of the reactant orders with a typed error, and a quantity that is no rate
constant does not compile ([ADR 0002](docs/adr/0002-rate-constant-typing.md)).
Network reactants name a `SpeciesIndex` and an `Order`, so those two integers
cannot be exchanged.

For stiff networks, `ReactionNetwork` implements Horae's `ImplicitSystem`
contract. It assembles the analytic mass-action Jacobian into a caller-owned
buffer, so damped-Newton Backward Euler stepping performs no steady-state
allocation. The Robertson stiff-kinetics trajectory is validated over the
original test interval against an independently computed reference.

## Verification

Every claim carries an analytical oracle — a closed form, a conservation law,
or a published benchmark — because new construction has no reference
implementation to difference against. The Phase 0 oracles are enumerated in
ADR 0058, including the stiff Robertson benchmark and the non-negativity and
mass-conservation invariants.

## License

MIT OR Apache-2.0.

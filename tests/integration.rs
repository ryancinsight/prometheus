//! Zero-dimensional integration oracles.
//!
//! Each case integrates a reaction network through Horae's fixed-step RK4 and
//! checks a closed form: first-order decay, second-order decay (self reaction),
//! and reversible equilibrium. The network computes `dC/dt = ν · r` from its
//! stoichiometry and per-reaction mass-action rates.

pub mod common;

use aequitas::systems::si::quantities::Time;
use horae::integration::tableau::Rk4;
use horae::integration::{
    BackwardEuler, ImplicitWorkspace, ResidualTolerance, StepWorkspace, step_implicit_into,
    step_into,
};
use horae::system::{ExplicitSystem, ImplicitSystem};
use horae::time::{Instant, StepSize};
use prometheus::rate::{FirstOrderConstant, Order, SecondOrderConstant, ThirdOrderConstant};
use prometheus::{
    Reactant, ReactionNetwork, SpeciesIndex, StateDimensionMismatch, StoichiometricMatrix,
};

fn reactant(species: usize, order: u32) -> Reactant {
    Reactant::new(SpeciesIndex::new(species), Order::new(order))
}

fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= tolerance,
        "integrated {actual:.6} vs expected {expected:.6} (error {error:.2e})"
    );
}

/// Advance `state` by `n_steps` fixed steps of size `h` through RK4.
///
/// `state` and the internal output buffer are caller-owned `f64` slices; the
/// stepper's workspace is borrowed across the loop so no step allocates.
fn integrate_fixed<System>(system: &System, state: &mut [f64], n_steps: usize, h: f64)
where
    System: ExplicitSystem<f64>,
    System::Error: core::fmt::Debug,
{
    let start = Instant::new(Time::from_base(0.0)).expect("finite start");
    let step = StepSize::new(Time::from_base(h)).expect("finite step");
    let mut workspace = StepWorkspace::<f64, 4>::new(state.len()).expect("nonzero dimension");

    let mut output = vec![0.0; state.len()];
    let mut time = start;
    for _ in 0..n_steps {
        let report = step_into(system, Rk4, time, step, state, &mut output, &mut workspace)
            .expect("step advances");
        state.copy_from_slice(&output);
        time = report.end();
    }
}

/// Advance `state` with Horae's allocation-free damped-Newton backward Euler
/// stepper. The output and implicit workspace are allocated once for the
/// complete march, not inside the stepping loop.
fn integrate_implicit_fixed<System>(
    system: &System,
    state: &mut [f64],
    n_steps: usize,
    h: f64,
    tolerance: f64,
) where
    System: ImplicitSystem<f64>,
    System::Error: core::fmt::Debug,
{
    let start = Instant::new(Time::from_base(0.0)).expect("finite start");
    let step = StepSize::new(Time::from_base(h)).expect("finite step");
    let mut workspace = ImplicitWorkspace::<f64>::new(state.len()).expect("nonzero dimension");

    let mut output = vec![0.0; state.len()];
    let mut time = start;
    for _ in 0..n_steps {
        let report = step_implicit_into(
            system,
            BackwardEuler,
            time,
            step,
            state,
            &mut output,
            &mut workspace,
            ResidualTolerance::absolute(tolerance),
        )
        .expect("implicit step advances");
        state.copy_from_slice(&output);
        time = report.end();
    }
}

fn robertson() -> ReactionNetwork<f64> {
    // A -> B; 2B -> B + C; B + C -> A + C. This is the reaction scheme in
    // Robertson (1966), as reproduced by the INdAM-Bari ROBER test report.
    let nu = StoichiometricMatrix::try_from_entries(
        3,
        3,
        [
            (0, 0, -1.0),
            (1, 0, 1.0),
            (1, 1, -1.0),
            (2, 1, 1.0),
            (0, 2, 1.0),
            (1, 2, -1.0),
        ],
    )
    .expect("in-range Robertson stoichiometry");
    ReactionNetwork::new(
        nu,
        vec![
            (
                FirstOrderConstant::from_base(0.04).into(),
                vec![reactant(0, 1)],
            ),
            (
                SecondOrderConstant::from_base(3e7).into(),
                vec![reactant(1, 2)],
            ),
            (
                SecondOrderConstant::from_base(1e4).into(),
                vec![reactant(1, 1), reactant(2, 1)],
            ),
        ],
    )
    .expect("valid Robertson network")
}

#[test]
fn first_order_decay_matches_closed_form() {
    // A -> B: d[A]/dt = -k[A], so c_A(t) = c_A0 exp(-k t).
    let nu = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [(0, 0, -1.0), (1, 0, 1.0)])
        .expect("in-range stoichiometry");
    let network = ReactionNetwork::new(
        nu,
        vec![(
            FirstOrderConstant::from_base(1.0).into(),
            vec![reactant(0, 1)],
        )],
    )
    .expect("valid network");

    let mut state = [1.0, 0.0];
    integrate_fixed(&network, &mut state, 100, 0.01);
    assert_close(state[0], (-1.0_f64).exp(), 1e-6);
}

#[test]
fn second_order_decay_matches_closed_form() {
    // 2A -> B: d[A]/dt = -2k[A]^2, so 1/c_A(t) = 1/c_A0 + 2 k t.
    let nu = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [(0, 0, -2.0), (1, 0, 1.0)])
        .expect("in-range stoichiometry");
    let network = ReactionNetwork::new(
        nu,
        vec![(
            SecondOrderConstant::from_base(1.0).into(),
            vec![reactant(0, 2)],
        )],
    )
    .expect("valid network");

    let mut state = [1.0, 0.0];
    integrate_fixed(&network, &mut state, 100, 0.01);
    // c_A(1) = 1 / (1 + 2·1·1) = 1/3.
    assert_close(state[0], 1.0 / 3.0, 1e-6);
}

#[test]
fn reversible_equilibrium_reaches_keq() {
    // A <-> B with forward k_f = 1 and reverse k_r = 0.5: K_eq = 2.
    let nu = StoichiometricMatrix::<f64>::try_from_entries(
        2,
        2,
        [(0, 0, -1.0), (1, 0, 1.0), (0, 1, 1.0), (1, 1, -1.0)],
    )
    .expect("in-range stoichiometry");
    let network = ReactionNetwork::new(
        nu,
        vec![
            (
                FirstOrderConstant::from_base(1.0).into(),
                vec![reactant(0, 1)],
            ),
            (
                FirstOrderConstant::from_base(0.5).into(),
                vec![reactant(1, 1)],
            ),
        ],
    )
    .expect("valid network");

    let mut state = [1.0, 0.0];
    // t = 20 with k_f = 1 is many equilibration time scales; the integrator
    // drives A + B toward the closed-system equilibrium A:B = 1:2.
    integrate_fixed(&network, &mut state, 2000, 0.01);
    assert_close(state[1] / state[0], 2.0, 1e-4);
}

#[test]
fn network_rejects_out_of_range_reactant() {
    let nu = StoichiometricMatrix::<f64>::try_from_entries(1, 1, [(0, 0, -1.0)])
        .expect("in-range stoichiometry");
    assert!(matches!(
        ReactionNetwork::new(
            nu,
            vec![(
                FirstOrderConstant::from_base(1.0).into(),
                vec![reactant(1, 1)]
            )]
        ),
        Err(prometheus::InvalidNetwork::ReactantOutOfRange {
            reaction: 0,
            species: 1,
            n_species: 1,
        })
    ));
}

#[test]
fn rk4_recovers_fourth_order() {
    // The first-order decay is smooth, so refining the step size must recover
    // RK4's declared fourth order: err(h) / err(h/2) = 2^4 = 16.
    let nu = StoichiometricMatrix::<f64>::try_from_entries(2, 1, [(0, 0, -1.0), (1, 0, 1.0)])
        .expect("in-range stoichiometry");
    let network = ReactionNetwork::new(
        nu,
        vec![(
            FirstOrderConstant::from_base(1.0).into(),
            vec![reactant(0, 1)],
        )],
    )
    .expect("valid network");
    let exact = (-1.0_f64).exp();

    let mut errors = [0.0_f64; 3];
    for (slot, (h, steps)) in [(0.02, 50), (0.01, 100), (0.005, 200)]
        .into_iter()
        .enumerate()
    {
        let mut state = [1.0, 0.0];
        integrate_fixed(&network, &mut state, steps, h);
        errors[slot] = (state[0] - exact).abs();
    }

    // The leading term is C.h^4, so each halving divides the error by sixteen;
    // the recovered order is the base-2 logarithm of the ratio.
    let order_coarse = (errors[0] / errors[1]).log2();
    let order_fine = (errors[1] / errors[2]).log2();
    assert!(
        (order_coarse - 4.0).abs() < 0.5,
        "expected order 4, saw {order_coarse}"
    );
    assert!(
        (order_fine - 4.0).abs() < 0.5,
        "expected order 4, saw {order_fine}"
    );
}

/// A 100-species / 500-reaction sparse network, checked against a naive dense
/// `omega = nu * r` reference and a structural count of the swept terms.
///
/// This is the suite's only large-mechanism case: the Robertson 3×3 fixture
/// cannot distinguish a CSC column sweep from a full dense rescan, while this
/// one exercises the assembler at a size where an index or stride bug would
/// show. The `swept` count pins the traversal to the nonzeros (so the
/// assembler never visits the 50 000 dense cells); the *asymptotic* claim that
/// one evaluation costs `O(nnz)` is a complexity argument this value oracle
/// does not by itself prove — there is no benchmark harness here to measure it.
#[test]
fn sparse_large_network_evaluate_matches_dense_reference() {
    const N_SPECIES: usize = 100;
    const N_REACTIONS: usize = 500;
    const COEFFICIENT_STEP: [f64; 5] = [0.0, 0.1, 0.2, 0.3, 0.4];

    // Deterministic sparse pattern: three stoichiometric entries and two
    // reactant terms per reaction, for nnz on the order of 1500 of 50 000
    // dense cells.
    let mut entries = Vec::with_capacity(N_REACTIONS * 3);
    let mut reactions = Vec::with_capacity(N_REACTIONS);
    for reaction in 0..N_REACTIONS {
        let a = reaction % N_SPECIES;
        let b = (reaction * 37 + 11) % N_SPECIES;
        let c = (reaction * 53 + 29) % N_SPECIES;
        entries.push((a, reaction, -2.0));
        entries.push((b, reaction, -1.0));
        entries.push((c, reaction, 2.0));
        let coefficient = 0.5 + COEFFICIENT_STEP[reaction % 5];
        reactions.push((coefficient, vec![(a, 2_u32), (b, 1_u32)]));
    }

    let nu =
        StoichiometricMatrix::try_from_entries(N_SPECIES, N_REACTIONS, entries.iter().copied())
            .expect("in-range sparse stoichiometry");

    // The column accessor enumerates only stored nonzeros, so the assembler's
    // traversal is bounded by nnz rather than by the dense shape.
    let swept: usize = (0..N_REACTIONS)
        .map(|reaction| nu.column(reaction).count())
        .sum();
    assert!(
        swept < N_SPECIES * N_REACTIONS / 10,
        "column sweep visited {swept} of {} cells",
        N_SPECIES * N_REACTIONS
    );

    // Dense reference: assemble nu row-major (species × reaction) and form the
    // production the definitional way, rescanning every cell.
    let mut dense = vec![0.0_f64; N_SPECIES * N_REACTIONS];
    for (species, reaction, coefficient) in &entries {
        dense[species * N_REACTIONS + reaction] += *coefficient;
    }

    let mut state = vec![0.0_f64; N_SPECIES];
    let mut concentration = 1.0;
    for component in &mut state {
        *component = concentration;
        concentration += 0.01;
    }

    let mut omega = vec![0.0_f64; N_SPECIES];
    for (reaction, (coefficient, reactants)) in reactions.iter().enumerate() {
        let mut rate = *coefficient;
        // One factor per unit of reaction order, so the reference never
        // narrows the `u32` order and shares no code with `reaction_power`.
        for (species, order) in reactants {
            for _ in 0..*order {
                rate *= state[*species];
            }
        }
        for (species, production) in omega.iter_mut().enumerate() {
            *production += dense[species * N_REACTIONS + reaction] * rate;
        }
    }

    // Every reaction has reactant orders 2 + 1, so its constant is third order.
    let reactions = reactions
        .into_iter()
        .map(|(coefficient, reactants)| {
            (
                ThirdOrderConstant::from_base(coefficient).into(),
                reactants
                    .into_iter()
                    .map(|(species, order)| reactant(species, order))
                    .collect(),
            )
        })
        .collect();
    let network = ReactionNetwork::new(nu, reactions).expect("valid sparse network");
    let start = Instant::new(Time::from_base(0.0)).expect("finite start");
    let mut derivative = vec![0.0_f64; N_SPECIES];
    network
        .evaluate(start, &state, &mut derivative)
        .expect("dimensions match");

    for (actual, expected) in derivative.iter().zip(&omega) {
        assert_close(*actual, *expected, 1e-9);
    }
}

/// 2 H2 + O2 -> 2 H2O forward network, wrapping the shared binary-exact
/// stoichiometry fixture in a reaction network.
fn water_formation() -> (ReactionNetwork<f64>, [f64; 3]) {
    let (matrix, masses) = common::water_formation::<f64>();
    let network = ReactionNetwork::new(
        matrix,
        vec![(
            ThirdOrderConstant::from_base(0.5).into(),
            vec![reactant(0, 2), reactant(1, 1)],
        )],
    )
    .expect("valid network");
    (network, masses.map(|mass| *mass.as_base()))
}

#[test]
fn balanced_network_conserves_mass_under_integration() {
    // sum_i M_i omega_i = 2(-2r) + 32(-r) + 18(2r) = 0 holds at every stage,
    // so the linear invariant sum M_i c_i is preserved by the RK step up to
    // rounding.
    let (network, masses) = water_formation();
    let mut state = [2.0, 1.0, 0.0];
    let initial: f64 = state.iter().zip(&masses).map(|(c, m)| c * m).sum();

    // t = 10 exhausts the stoichiometric charge; the integrator slows as the
    // rate approaches zero.
    integrate_fixed(&network, &mut state, 1000, 0.01);

    let final_mass: f64 = state.iter().zip(&masses).map(|(c, m)| c * m).sum();
    assert_close(initial, 36.0, 0.0);
    assert_close(final_mass, initial, 1e-12);
}

#[test]
fn concentrations_remain_nonnegative() {
    let (network, _) = water_formation();
    let mut state = [2.0, 1.0, 0.0];
    integrate_fixed(&network, &mut state, 1000, 0.01);

    for concentration in state {
        assert!(
            concentration >= 0.0,
            "concentration went negative: {concentration}"
        );
    }
}

#[test]
fn reaction_network_jacobian_matches_robertson_equations() {
    let network = robertson();
    let time = Instant::new(Time::from_base(0.0)).expect("finite fixture");
    let state = [0.7, 1e-5, 0.29999];
    let mut jacobian = [0.0_f64; 9];
    network
        .jacobian(time, &state, &mut jacobian)
        .expect("Jacobian forms");

    // The expected matrix is ∂f/∂y for the published Robertson equations.
    let expected = [
        -0.04,
        1e4 * state[2],
        1e4 * state[1],
        0.04,
        -6e7 * state[1] - 1e4 * state[2],
        -1e4 * state[1],
        0.0,
        6e7 * state[1],
        0.0,
    ];
    for (actual, expected) in jacobian.into_iter().zip(expected) {
        let scale = actual.abs().max(expected.abs()).max(1.0);
        assert!((actual - expected).abs() <= 16.0 * f64::EPSILON * scale);
    }
}

#[test]
fn backward_euler_validates_robertson_stiff_trajectory() {
    // The INdAM-Bari ROBER report (§10.2–§10.4) identifies Robertson (1966),
    // gives the reaction equations, and records the original interval as
    // 0 ≤ t ≤ 40. The reference below is an independent Radau integration of
    // that cited problem at tighter tolerances; the fixed-step method is
    // checked at t = 40 with its first-order discretization bound visible.
    //
    // Sources:
    // https://archimede.uniba.it/~testset/report/rober.pdf
    // https://scipython.com/books/book2/chapter-8-scipy/examples/solving-a-system-of-stiff-odes/
    let network = robertson();
    let mut state = [1.0, 0.0, 0.0];
    integrate_implicit_fixed(&network, &mut state, 40_000, 0.001, 1e-10);

    let reference = [
        0.715_827_068_719_463_6,
        9.185_534_764_559_855e-6,
        0.284_163_745_745_772_9,
    ];
    // Backward Euler is first order. At h = 10⁻³ the derived O(h) global
    // discretization bound is below 5·10⁻⁴ on this finite interval; the
    // reference digits themselves are much more precise.
    for (actual, expected) in state.into_iter().zip(reference) {
        assert_close(actual, expected, 5e-4);
    }
    assert_close(state.iter().sum(), 1.0, 1e-12);
    assert!(state.into_iter().all(|concentration| concentration >= 0.0));
}

#[test]
fn state_dimension_mismatch_displays_expected_and_received_lengths() {
    let network = robertson();
    let time = Instant::new(Time::from_base(0.0)).expect("finite fixture");

    let mut derivative = [0.0_f64; 4];
    let from_evaluate = network
        .evaluate(time, &[1.0, 0.0], &mut derivative)
        .expect_err("a two-entry state does not fit three species");
    assert_eq!(
        common::error_text(&from_evaluate),
        "network of 3 species expects state length 3 and output length 3; received state 2, output 4"
    );

    let literal = StateDimensionMismatch {
        n_species: 5,
        state: 7,
        output: 11,
        expected_output: 5,
    };
    assert_eq!(
        common::error_text(&literal),
        "network of 5 species expects state length 5 and output length 5; received state 7, output 11"
    );
}

#[test]
fn state_dimension_mismatch_from_jacobian_reports_the_jacobian_output() {
    let network = robertson();
    let time = Instant::new(Time::from_base(0.0)).expect("finite fixture");
    let mut jacobian = [0.0_f64; 5];
    let error = network
        .jacobian(time, &[1.0, 0.0, 0.0], &mut jacobian)
        .expect_err("five entries do not hold a three-by-three Jacobian");
    assert_eq!(
        common::error_text(&error),
        "network of 3 species expects state length 3 and output length 9; received state 3, output 5"
    );
}

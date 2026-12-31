//! Homogeneous reaction networks as Horae explicit and implicit systems.
//!
//! Horae owns the time-stepping; Prometheus supplies the right-hand side. A
//! [`ReactionNetwork`] implements Horae's system seams by computing the net
//! production `ω = ν · r` from the stored stoichiometry and per-reaction
//! mass-action rates. Its analytic Jacobian is assembled from the same
//! mass-action representation, so implicit consumers do not need a separate
//! reaction-system implementation.

use alloc::vec::Vec;
use core::fmt;

use aequitas::systems::si::quantities::{MolarConcentration, ReactionRate};
use eunomia::RealField;
use horae::system::{ExplicitSystem, ImplicitSystem};
use horae::time::Instant;

use crate::rate::{Order, RateConstant, RateOrderMismatch, check_order, mass_action_product};
use crate::stoichiometry::StoichiometricMatrix;

/// A reaction network was supplied with an inconsistent reaction list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidNetwork {
    /// The reaction list length differs from the matrix's reaction dimension.
    ReactionCountMismatch {
        /// Reaction count implied by the stoichiometric matrix.
        n_reactions: usize,
        /// Reaction count supplied to the constructor.
        supplied: usize,
    },
    /// A reactant indexed a species outside the declared range.
    ReactantOutOfRange {
        /// The reaction carrying the bad index.
        reaction: usize,
        /// The out-of-range species index.
        species: usize,
        /// Declared species count.
        n_species: usize,
    },
    /// A rate coefficient was `NaN` or infinite.
    NonFiniteRate {
        /// The reaction carrying the bad coefficient.
        reaction: usize,
    },
    /// A rate coefficient was negative.
    NegativeRate {
        /// The reaction carrying the bad coefficient.
        reaction: usize,
    },
    /// A rate coefficient's dimension belongs to a different overall order
    /// than the sum of its reactant orders.
    OrderMismatch {
        /// The reaction carrying the mismatched coefficient.
        reaction: usize,
        /// The coefficient's order and the reactant order sum.
        mismatch: RateOrderMismatch,
    },
}

impl fmt::Display for InvalidNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReactionCountMismatch {
                n_reactions,
                supplied,
            } => write!(
                f,
                "the reaction list has {supplied} entries but the stoichiometric matrix has {n_reactions} reactions"
            ),
            Self::ReactantOutOfRange {
                reaction,
                species,
                n_species,
            } => write!(
                f,
                "reaction {reaction} has a reactant on species {species} but the network declares {n_species} species"
            ),
            Self::NonFiniteRate { reaction } => {
                write!(f, "reaction {reaction} has a non-finite rate coefficient")
            }
            Self::NegativeRate { reaction } => {
                write!(f, "reaction {reaction} has a negative rate coefficient")
            }
            // Inline text, no `source()`: the acceptance puts the carried orders
            // in this message, and a chain printer would repeat them.
            Self::OrderMismatch { reaction, mismatch } => {
                write!(f, "reaction {reaction}: {mismatch}")
            }
        }
    }
}

impl core::error::Error for InvalidNetwork {}

/// A system was evaluated with state or output slices that do not match the
/// network's species count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateDimensionMismatch {
    /// Species count declared by the network.
    pub n_species: usize,
    /// Length of the state slice supplied.
    pub state: usize,
    /// Length of the derivative, Jacobian, or reaction-rate slice supplied.
    pub output: usize,
    /// Length that slice must have: the species count for a derivative,
    /// its square for a Jacobian, or the reaction count for per-reaction rates.
    pub expected_output: usize,
}

impl fmt::Display for StateDimensionMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            n_species,
            state,
            output,
            expected_output,
        } = self;
        write!(
            f,
            "network of {n_species} species expects state length {n_species} and output length {expected_output}; received state {state}, output {output}"
        )
    }
}

impl core::error::Error for StateDimensionMismatch {}

/// Index of a species in a network state vector.
///
/// Distinct from [`Order`], so the two integers of a reactant cannot be
/// exchanged. It occupies the same space as `usize`.
#[repr(transparent)]
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpeciesIndex(usize);

impl SpeciesIndex {
    /// Species position `index` in the state vector.
    ///
    /// The index is checked against the network's species count when the
    /// network is built, not here.
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    /// The index as a `usize`.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

impl From<usize> for SpeciesIndex {
    #[inline]
    fn from(index: usize) -> Self {
        Self::new(index)
    }
}

/// One reactant of a network reaction: which species, raised to which order.
///
/// The fields are named and have different types. Writing the order where the
/// species belongs does not compile:
///
/// ```compile_fail,E0308
/// use prometheus::network::{Reactant, SpeciesIndex};
/// use prometheus::rate::Order;
///
/// let _ = Reactant {
///     species: Order::new(1),
///     order: SpeciesIndex::new(0),
/// };
/// ```
///
/// ```
/// use prometheus::network::{Reactant, SpeciesIndex};
/// use prometheus::rate::Order;
///
/// let reactant = Reactant::new(SpeciesIndex::new(3), Order::new(2));
/// assert_eq!(reactant.species.get(), 3);
/// assert_eq!(reactant.order.get(), 2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reactant {
    /// Species this term consumes.
    pub species: SpeciesIndex,
    /// Exponent on that species' concentration.
    pub order: Order,
}

impl Reactant {
    /// Reactant of `species` raised to `order`.
    #[must_use]
    pub const fn new(species: SpeciesIndex, order: Order) -> Self {
        Self { species, order }
    }
}

/// One reaction: its typed rate constant and its reactant terms.
///
/// A `(species, order)` pair of bare integers is not a reactant list:
///
/// ```compile_fail,E0308
/// use prometheus::network::Reaction;
/// use prometheus::rate::{FirstOrderConstant, RateConstant};
///
/// let coefficient: RateConstant<f64> = FirstOrderConstant::from_base(1.0).into();
/// let _reaction: Reaction<f64> = (coefficient, vec![(0_usize, 1_u32)]);
/// ```
pub type Reaction<T> = (RateConstant<T>, Vec<Reactant>);

/// A homogeneous reaction network: `dC/dt = ν · r` with mass-action rates.
///
/// Each reaction carries a typed [`RateConstant`] (its value and the overall
/// order its dimension belongs to) and the [`Reactant`] terms whose product
/// the coefficient scales. The derivative is the net production over the
/// stoichiometric matrix, computed allocation-free by accumulating directly
/// into the derivative slice. [`Self::reaction_rates`] writes that same
/// per-reaction rate into a caller-owned buffer.
#[derive(Clone, Debug)]
pub struct ReactionNetwork<T: RealField> {
    stoichiometry: StoichiometricMatrix<T>,
    reactions: Vec<Reaction<T>>,
}

impl<T: RealField> ReactionNetwork<T> {
    /// Construct a network from a stoichiometric matrix and per-reaction
    /// mass-action data.
    ///
    /// `reactions[j]` is `(rate_coefficient, reactants)` where each reactant
    /// names its [`SpeciesIndex`] and [`Order`]; the coefficient is the
    /// reaction rate constant converted from its typed quantity (`s⁻¹` first
    /// order, `m³·mol⁻¹·s⁻¹` second order, and so on), whose order must equal
    /// the sum of the reactant orders.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidNetwork`] on a reaction-count mismatch, an
    /// out-of-range reactant index, a non-finite or negative rate coefficient,
    /// or a coefficient whose order differs from its reactant order sum.
    pub fn new(
        stoichiometry: StoichiometricMatrix<T>,
        reactions: Vec<Reaction<T>>,
    ) -> Result<Self, InvalidNetwork> {
        let n_species = stoichiometry.n_species();
        let n_reactions = stoichiometry.n_reactions();

        if reactions.len() != n_reactions {
            return Err(InvalidNetwork::ReactionCountMismatch {
                n_reactions,
                supplied: reactions.len(),
            });
        }

        for (reaction, (coefficient, reactants)) in reactions.iter().enumerate() {
            let value = coefficient.base();
            if !value.is_finite() {
                return Err(InvalidNetwork::NonFiniteRate { reaction });
            }
            if value < T::ZERO {
                return Err(InvalidNetwork::NegativeRate { reaction });
            }
            check_order(
                coefficient.order(),
                reactants.iter().map(|reactant| reactant.order.get()),
            )
            .map_err(|mismatch| InvalidNetwork::OrderMismatch { reaction, mismatch })?;
            for reactant in reactants {
                let species = reactant.species.get();
                if species >= n_species {
                    return Err(InvalidNetwork::ReactantOutOfRange {
                        reaction,
                        species,
                        n_species,
                    });
                }
            }
        }

        Ok(Self {
            stoichiometry,
            reactions,
        })
    }

    /// Number of species in the network.
    #[must_use]
    pub fn n_species(&self) -> usize {
        self.stoichiometry.n_species()
    }

    /// Number of reactions in the network.
    #[must_use]
    pub fn n_reactions(&self) -> usize {
        self.stoichiometry.n_reactions()
    }

    /// Mass-action rate of every reaction, written into `out`.
    ///
    /// `state[i]` is the molar concentration of species `i`. `out[j]` receives
    /// reaction `j`'s rate, the same mass-action product
    /// [`ExplicitSystem::evaluate`] adds into the species derivative. The
    /// caller owns `out`, so an integrator reuses the buffer. Those rates are
    /// what [`crate::heat_release`] consumes.
    ///
    /// Concentrations are read in their base unit once per reactant, at the
    /// boundary of the product. The product itself runs on raw scalars.
    ///
    /// # Errors
    ///
    /// Returns [`StateDimensionMismatch`] when `state.len()` is not the species
    /// count or `out.len()` is not the reaction count.
    pub fn reaction_rates(
        &self,
        state: &[MolarConcentration<T>],
        out: &mut [ReactionRate<T>],
    ) -> Result<(), StateDimensionMismatch> {
        let n_species = self.n_species();
        let n_reactions = self.n_reactions();
        if state.len() != n_species || out.len() != n_reactions {
            return Err(StateDimensionMismatch {
                n_species,
                state: state.len(),
                output: out.len(),
                expected_output: n_reactions,
            });
        }

        for (out_rate, (coefficient, reactants)) in out.iter_mut().zip(&self.reactions) {
            let rate =
                mass_action_state_rate(coefficient.base(), reactants, state, |concentration| {
                    *concentration.as_base()
                });
            *out_rate = ReactionRate::from_base(rate);
        }
        Ok(())
    }
}

/// `k · ∏ cᵢ^νᵢ` with each state component projected to its scalar once.
///
/// `component` is the boundary conversion: the identity for a raw Horae state,
/// and the base-unit read for a typed concentration slice. The product then
/// runs on those scalars.
#[inline]
fn mass_action_state_rate<T, S, F>(
    coefficient: T,
    reactants: &[Reactant],
    state: &[S],
    mut component: F,
) -> T
where
    T: RealField,
    F: FnMut(&S) -> T,
{
    mass_action_product(
        coefficient,
        reactants.iter().map(|reactant| {
            (
                component(&state[reactant.species.get()]),
                reactant.order.get(),
            )
        }),
    )
}

impl<T: RealField> ExplicitSystem<T> for ReactionNetwork<T> {
    type Error = StateDimensionMismatch;

    fn evaluate(
        &self,
        _time: Instant<T>,
        state: &[T],
        derivative: &mut [T],
    ) -> Result<(), Self::Error> {
        let n_species = self.n_species();
        if state.len() != n_species || derivative.len() != n_species {
            return Err(StateDimensionMismatch {
                n_species,
                state: state.len(),
                output: derivative.len(),
                expected_output: n_species,
            });
        }

        derivative.fill(T::ZERO);
        for (reaction, (coefficient, reactants)) in self.reactions.iter().enumerate() {
            let rate = mass_action_state_rate(coefficient.base(), reactants, state, |value| *value);
            for (species, nu) in self.stoichiometry.column(reaction) {
                derivative[species] += *nu * rate;
            }
        }
        Ok(())
    }
}

impl<T: RealField> ImplicitSystem<T> for ReactionNetwork<T> {
    fn jacobian(
        &self,
        _time: Instant<T>,
        state: &[T],
        jacobian: &mut [T],
    ) -> Result<(), Self::Error> {
        let n_species = self.n_species();
        let expected_jacobian = n_species * n_species;
        if state.len() != n_species || jacobian.len() != expected_jacobian {
            return Err(StateDimensionMismatch {
                n_species,
                state: state.len(),
                output: jacobian.len(),
                expected_output: expected_jacobian,
            });
        }

        jacobian.fill(T::ZERO);
        for (reaction, (coefficient, reactants)) in self.reactions.iter().enumerate() {
            for (term, reactant) in reactants.iter().enumerate() {
                let order = reactant.order.get();
                if order == 0 {
                    continue;
                }
                let differentiated_species = reactant.species.get();

                // Differentiate the product directly instead of dividing by a
                // concentration. Passing the order factor inside the carried
                // product prevents `coefficient * order` from overflowing
                // before the remaining reactant factors are applied.
                let derivative_rate = mass_action_product(
                    coefficient.base(),
                    core::iter::once((T::from_f64(f64::from(order)), 1)).chain(
                        reactants.iter().enumerate().map(|(factor, other)| {
                            let exponent = if factor == term {
                                order.saturating_sub(1)
                            } else {
                                other.order.get()
                            };
                            (state[other.species.get()], exponent)
                        }),
                    ),
                );

                for (species, nu) in self.stoichiometry.column(reaction) {
                    jacobian[species * n_species + differentiated_species] += *nu * derivative_rate;
                }
            }
        }
        Ok(())
    }
}

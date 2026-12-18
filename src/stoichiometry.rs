//! Sparse stoichiometric matrix over Leto.
//!
//! Convention: `nu` is species-by-reaction, with a negative coefficient for a
//! reactant of reaction `j` and a positive coefficient for a product. Net
//! production rates are then `omega = nu * r`, and a mass-conserving network
//! satisfies `transpose(nu) * M = 0` exactly, where `M` is the vector of
//! species molar masses.

use alloc::vec::Vec;
use core::fmt;

use aequitas::systems::si::quantities::ReactionRate;
use eunomia::RealField;
use leto::{CooArray, CscArray, SparseStorage, SparseStorageMut};

use crate::species::MolarMass;

/// A sparse stoichiometric matrix with shape species-by-reaction.
///
/// Stored as a Leto CSC array so each reaction's nonzero coefficients form one
/// contiguous run in ascending species order — the traversal the derivative and
/// Jacobian assemblers walk. Construction goes through an entry-wise COO
/// intermediate, so the sparse layout is the substrate's rather than a
/// hand-rolled parallel.
#[derive(Clone, Debug)]
pub struct StoichiometricMatrix<T: RealField> {
    matrix: CscArray<T>,
}

/// A stoichiometric matrix was rejected at construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidStoichiometry {
    /// Zero species or zero reactions is not a network.
    Empty,
    /// An entry indexed a species or reaction outside the declared shape.
    IndexOutOfRange {
        /// Species index that was out of range, when that was the fault.
        species: Option<usize>,
        /// Reaction index that was out of range, when that was the fault.
        reaction: Option<usize>,
        /// Declared species count.
        n_species: usize,
        /// Declared reaction count.
        n_reactions: usize,
    },
    /// A coefficient or the sum of duplicate entries at a slot was `NaN` or
    /// infinite.
    NonFiniteCoefficient {
        /// Species index of the offending entry.
        species: usize,
        /// Reaction index of the offending entry.
        reaction: usize,
    },
}

/// A mass-conservation check received a molar-mass vector whose length does
/// not match the matrix's species dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MisshapedMasses {
    /// Species count implied by the matrix.
    pub n_species: usize,
    /// Length of the molar-mass slice supplied by the caller.
    pub supplied: usize,
}

impl fmt::Display for MisshapedMasses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            n_species,
            supplied,
        } = self;
        write!(
            f,
            "mass balance received {supplied} molar masses for {n_species} species"
        )
    }
}

impl core::error::Error for MisshapedMasses {}

impl fmt::Display for InvalidStoichiometry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => {
                f.write_str("a stoichiometric matrix needs at least one species and one reaction")
            }
            Self::IndexOutOfRange {
                species,
                reaction,
                n_species,
                n_reactions,
            } => {
                write!(
                    f,
                    "entry outside the {n_species}-species, {n_reactions}-reaction matrix"
                )?;
                let mut separator = ": ";
                if let Some(species) = species {
                    write!(f, "{separator}species {species}")?;
                    separator = ", ";
                }
                if let Some(reaction) = reaction {
                    write!(f, "{separator}reaction {reaction}")?;
                }
                Ok(())
            }
            Self::NonFiniteCoefficient { species, reaction } => write!(
                f,
                "stoichiometric coefficient at species {species}, reaction {reaction} must be finite"
            ),
        }
    }
}

impl core::error::Error for InvalidStoichiometry {}

/// A net-production call received a rate vector whose length does not match
/// the matrix's reaction dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MisshapedRates {
    /// Reaction count implied by the matrix.
    pub n_reactions: usize,
    /// Length of the reaction-rate slice supplied by the caller.
    pub supplied: usize,
}

impl fmt::Display for MisshapedRates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            n_reactions,
            supplied,
        } = self;
        write!(
            f,
            "net production received {supplied} rates for {n_reactions} reactions"
        )
    }
}

impl core::error::Error for MisshapedRates {}

impl<T: RealField> StoichiometricMatrix<T> {
    /// Build the matrix from `(species, reaction, coefficient)` triplets.
    ///
    /// Duplicate entries for the same `(species, reaction)` are summed by the
    /// Leto COO setter, so a caller that emits the same slot twice does not
    /// get a silently doubled coefficient from an append-only construction.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidStoichiometry::Empty`] when either dimension is zero,
    /// [`InvalidStoichiometry::IndexOutOfRange`] when any index falls outside
    /// the declared shape, and [`InvalidStoichiometry::NonFiniteCoefficient`]
    /// when a coefficient or a summed duplicate slot is `NaN` or infinite.
    pub fn try_from_entries<I>(
        n_species: usize,
        n_reactions: usize,
        entries: I,
    ) -> Result<Self, InvalidStoichiometry>
    where
        I: IntoIterator<Item = (usize, usize, T)>,
    {
        if n_species == 0 || n_reactions == 0 {
            return Err(InvalidStoichiometry::Empty);
        }

        let mut coo = CooArray::new(n_species, n_reactions);
        for (species, reaction, coefficient) in entries {
            if species >= n_species || reaction >= n_reactions {
                return Err(InvalidStoichiometry::IndexOutOfRange {
                    species: (species >= n_species).then_some(species),
                    reaction: (reaction >= n_reactions).then_some(reaction),
                    n_species,
                    n_reactions,
                });
            }
            if !coefficient.is_finite() {
                return Err(InvalidStoichiometry::NonFiniteCoefficient { species, reaction });
            }
            // Sum with any prior contribution at this slot so construction is
            // associative in the order of the iterator, and reject overflow
            // before a non-finite coefficient enters the sparse store.
            let prior = coo.get(species, reaction).unwrap_or(T::ZERO);
            let sum = prior + coefficient;
            if !sum.is_finite() {
                return Err(InvalidStoichiometry::NonFiniteCoefficient { species, reaction });
            }
            coo.set(species, reaction, sum);
        }

        // `CscArray::from_coo` is the orientation-preserving conversion; Leto's
        // `CooArray::to_csc` delegates through `CsrArray::to_csc`, which is a
        // *transpose* (it swaps both dimensions and coordinates), so it would
        // store `nu^T` and misattribute reactions to species.
        Ok(Self {
            matrix: CscArray::from_coo(coo),
        })
    }

    /// Number of species (row count).
    #[must_use]
    pub fn n_species(&self) -> usize {
        self.matrix.nrows()
    }

    /// Number of reactions (column count).
    #[must_use]
    pub fn n_reactions(&self) -> usize {
        self.matrix.ncols()
    }

    /// The nonzero entries of reaction `reaction` as `(species, coefficient)`
    /// pairs, in ascending species order.
    ///
    /// Assembling `nu · r` over this column touches only the reaction's
    /// nonzero species, so a full product costs `O(nnz)` across all reactions
    /// rather than `O(n_species · n_reactions)`. Use [`Self::coefficient`] for
    /// a one-off element; this accessor is what a per-reaction sweep wants.
    pub fn column(&self, reaction: usize) -> impl Iterator<Item = (usize, &T)> {
        self.matrix.col_entries(reaction)
    }

    /// The coefficient at `(species, reaction)`, or zero when the slot is
    /// absent from the sparse store.
    #[must_use]
    pub fn coefficient(&self, species: usize, reaction: usize) -> T {
        self.matrix.get(species, reaction).unwrap_or(T::ZERO)
    }

    /// Every nonzero `(species, reaction, coefficient)` triplet, grouped by
    /// reaction column in ascending species order.
    fn entries(&self) -> impl Iterator<Item = (usize, usize, &T)> {
        (0..self.n_reactions()).flat_map(move |reaction| {
            self.column(reaction)
                .map(move |(species, coefficient)| (species, reaction, coefficient))
        })
    }

    /// Mass-conservation residual per reaction: sum over species of
    /// `nu[species, reaction] * molar_mass[species]`.
    ///
    /// Each stoichiometric coefficient is dimensionless, so the residual has
    /// the dimension of molar mass. A balanced network yields the zero vector
    /// exactly when the coefficients and molar masses are representable
    /// without rounding; otherwise the residual is bounded by the
    /// floating-point accumulation.
    ///
    /// # Errors
    ///
    /// Returns [`MisshapedMasses`] when `molar_masses.len()` differs from
    /// [`Self::n_species`].
    pub fn mass_residuals(
        &self,
        molar_masses: &[MolarMass<T>],
    ) -> Result<Vec<MolarMass<T>>, MisshapedMasses> {
        if molar_masses.len() != self.n_species() {
            return Err(MisshapedMasses {
                n_species: self.n_species(),
                supplied: molar_masses.len(),
            });
        }

        let mut residuals = alloc::vec![MolarMass::from_base(T::ZERO); self.n_reactions()];
        for (species, reaction, coefficient) in self.entries() {
            // The coefficient is a dimensionless stoichiometric number stored
            // as the scalar. Quantity × scalar keeps the molar-mass dimension
            // and the same product the unwrapped form computed.
            residuals[reaction] += molar_masses[species] * *coefficient;
        }
        Ok(residuals)
    }

    /// Whether every reaction's mass residual is within `tolerance` of zero.
    ///
    /// `tolerance` is a molar mass, the dimension of the residual. A number of
    /// grams per mole and the same number of kilograms per mole are different
    /// tolerances.
    ///
    /// # Errors
    ///
    /// Propagates [`MisshapedMasses`] from [`Self::mass_residuals`].
    pub fn conserves_mass(
        &self,
        molar_masses: &[MolarMass<T>],
        tolerance: MolarMass<T>,
    ) -> Result<bool, MisshapedMasses> {
        let residuals = self.mass_residuals(molar_masses)?;
        Ok(residuals.iter().all(|residual| residual.abs() <= tolerance))
    }

    /// Net production rate of every species: `omega_i = sum_j nu_ij * r_j`.
    ///
    /// `rates` holds one reaction rate per reaction column, in mol·m⁻³·s⁻¹.
    /// Each stoichiometric coefficient is dimensionless, scaling its reaction's
    /// rate into that species' production, so the result is again mol·m⁻³·s⁻¹
    /// and carries [`ReactionRate`] at the type level rather than a bare
    /// scalar.
    ///
    /// # Errors
    ///
    /// Returns [`MisshapedRates`] when `rates.len()` differs from
    /// [`Self::n_reactions`].
    pub fn net_production(
        &self,
        rates: &[ReactionRate<T>],
    ) -> Result<Vec<ReactionRate<T>>, MisshapedRates> {
        if rates.len() != self.n_reactions() {
            return Err(MisshapedRates {
                n_reactions: self.n_reactions(),
                supplied: rates.len(),
            });
        }

        let mut omega = alloc::vec![ReactionRate::from_base(T::ZERO); self.n_species()];
        for (species, reaction, coefficient) in self.entries() {
            omega[species] += rates[reaction] * *coefficient;
        }
        Ok(omega)
    }
}

//! Turning a [`PlayerView`] into numbers, in Rust, with no Python per
//! battle per step:
//!
//! - [`Basic`]: one small `f32` vector for a plain network. The default
//!   observation.
//! - The [`Encoder`] trait, for code of your own (it has an example), with
//!   the resolved view ([`ViewCtx`], [`MonRef`]) to read.
//!
//! Which features to encode is the modeler's choice.

pub mod basic;
pub mod ctx;

use std::sync::Arc;

pub use basic::Basic;
pub use ctx::{MonRef, MoveInfo, MoveKnowledge, Types, ViewCtx};

use pikapro_view::PlayerView;

use crate::tables::Tables;

/// Encodes a player's view into a flat `f32` buffer.
///
/// It takes a [`PlayerView`], never a `Battle`: an encoder can't leak
/// hidden information by construction. It runs on the pool's worker
/// threads, once per side per step, so it must be deterministic and
/// shouldn't allocate.
///
/// To write one, resolve the view with [`ViewCtx::new`] and read its rows
/// ([`MonRef`]'s helpers give HP, types, moves and items as the player
/// knows them):
///
/// ```
/// use pikapro_rl::encode::ctx::ROWS;
/// use pikapro_rl::encode::{Encoder, ViewCtx, flag};
/// use pikapro_rl::tables::Tables;
/// use pikapro_view::PlayerView;
///
/// /// Whether each Pokémon is on the field, and its HP: the player's six,
/// /// then the foe's.
/// struct ActiveAndHp;
///
/// impl Encoder for ActiveAndHp {
///     fn size(&self) -> usize {
///         2 * ROWS * 2
///     }
///
///     fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]) {
///         let ctx = ViewCtx::new(view, tables);
///         for (mon, out) in ctx.mons.as_flattened().iter().zip(out.chunks_exact_mut(2)) {
///             out[0] = flag(mon.is_active());
///             out[1] = mon.hp_frac();
///         }
///     }
/// }
/// ```
///
/// [`EnvConfig::observation`](crate::env::EnvConfig::observation) takes it, as
/// `Observation::new(ActiveAndHp)`.
pub trait Encoder: Send + Sync {
    /// Values written per side: the length of `out` in [`Encoder::encode`].
    fn size(&self) -> usize;

    /// Writes `view` into `out` (exactly [`Encoder::size`] values). Every
    /// value must be written: buffers are reused across steps without
    /// clearing.
    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]);
}

impl<E: Encoder + ?Sized> Encoder for Arc<E> {
    fn size(&self) -> usize {
        (**self).size()
    }

    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]) {
        (**self).encode(view, tables, out)
    }
}

impl<E: Encoder + ?Sized> Encoder for Box<E> {
    fn size(&self) -> usize {
        (**self).size()
    }

    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]) {
        (**self).encode(view, tables, out)
    }
}

/// Writes a one-hot: `out[k] = 1` (nothing if `k` is out of range).
#[inline]
pub fn one_hot(out: &mut [f32], k: usize) {
    if let Some(x) = out.get_mut(k) {
        *x = 1.0;
    }
}

/// `1.0` or `0.0`.
#[inline]
pub fn flag(b: bool) -> f32 {
    // Looked up: x86-64 makes a conversion of a `bool` (or a choice between
    // two floats) a branch, and most flags are hard to predict.
    static FLAGS: [f32; 2] = [0.0, 1.0];
    FLAGS[usize::from(b)]
}

#[cfg(test)]
mod tests;

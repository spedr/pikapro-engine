//! The `basic_ids` observation: [`Basic`], then each row's identities as
//! exact integer tokens, for a network that embeds them.
//!
//! `basic` describes a Pokémon by what its species, ability, item and moves
//! *do* (types, base power, category), never by which they are: two sets
//! with the same types and similar moves look the same to it, and the item
//! and ability aren't in it at all. `basic_ids` keeps every `basic` value
//! (same offsets, same names) and appends:
//!
//! | block | values |
//! |---|---|
//! | each of the 12 rows (own 0..5, foe 0..5) | `species_id`, `ability_id`, `item_id`, `move0_id` .. `move3_id` |
//! | each side's active slots (own, then foe) | `slot0_row`, `slot1_row` |
//!
//! **Tokens.** An id value is a small integer stored exactly in the `f32`
//! (every token is below 2^24), so `obs[..., Basic::SIZE..].astype(int)`
//! recovers it losslessly:
//!
//! | token | meaning |
//! |---|---|
//! | [`PAD`] (0) | no Pokémon in this row |
//! | [`UNKNOWN`] (1) | not revealed yet (a foe's ability, item or move) |
//! | [`NONE`] (2) | known to be nothing: no item (none held, or lost or consumed), an empty move slot |
//! | [`OFFSET`] + `id` | the dex entry `id` ([`SpeciesId`], [`AbilityId`], [`ItemId`], [`MoveId`]) |
//!
//! `id` indexes the table `pikapro.names(table, format)` lists, and comes
//! from pikapro-data's append-only ID ledgers (`crates/pikapro-data/src/ids`):
//! an ID keeps its meaning across Showdown versions and new entries only
//! append, so an embedding table sized for today's dex can grow for a new
//! regulation without remapping the rows it has already learnt. Gen 9 and
//! Champions share one ID space.
//!
//! A `slot*_row` value is `1 + row` of the Pokémon in that active slot
//! (rows as in [`ViewCtx`]), 0 for an empty slot (and for slots the format
//! doesn't have): which of the active rows is on the left matters for
//! targets in doubles, and `basic`'s `active` flag doesn't say.
//!
//! Everything is as the player knows it ([`MonRef`]'s facts): its own
//! Pokémon's identities are exact; a foe's are what the log (or an Open
//! Team Sheet) has shown, the rest [`UNKNOWN`].

use pikapro::{MAX_ACTIVE, MAX_MOVES};
use pikapro_data::{AbilityId, ItemId, MoveId, SpeciesId};
use pikapro_view::{AbilityState, ItemState, PlayerView};

use super::Encoder;
use super::basic::Basic;
use super::ctx::{MonRef, MoveKnowledge, ROWS, ViewCtx};
use crate::tables::Tables;

/// The token of an empty row (and of an empty active slot's `slot*_row`).
pub const PAD: u16 = 0;
/// The token of an identity not revealed yet.
pub const UNKNOWN: u16 = 1;
/// The token of an identity known to be nothing: no item, an empty move
/// slot.
pub const NONE: u16 = 2;
/// Added to a dex ID to make its token: the first token of a real entry.
pub const OFFSET: u16 = 3;

/// The identity fields of one row, in order.
pub const FIELDS: [&str; 3 + MAX_MOVES] =
    ["species_id", "ability_id", "item_id", "move0_id", "move1_id", "move2_id", "move3_id"];
/// Values per row.
const ROW: usize = FIELDS.len();

/// The token of a dex ID.
#[inline]
const fn token(id: u16) -> u16 {
    id + OFFSET
}

/// The `basic_ids` observation (see the module documentation): [`Basic`]
/// followed by [`BasicIds::ID_SIZE`] identity tokens.
#[derive(Clone, Copy, Debug, Default)]
pub struct BasicIds;

impl BasicIds {
    /// Identity values per player: the rows' fields, then the slots.
    pub const ID_SIZE: usize = 2 * ROWS * ROW + 2 * MAX_ACTIVE;
    /// Values per player.
    pub const SIZE: usize = Basic::SIZE + BasicIds::ID_SIZE;
    /// Where the identity values start (they run to the end).
    pub const ID_START: usize = Basic::SIZE;

    /// The name of every value, in order: [`Basic::columns`], then
    /// `own0.species_id`, `foe3.move1_id`, `own_side.slot0_row`.
    pub fn columns() -> Vec<String> {
        let mut names = Basic::columns();
        names.reserve(BasicIds::ID_SIZE);
        for who in ["own", "foe"] {
            for row in 0..ROWS {
                names.extend(FIELDS.map(|f| format!("{who}{row}.{f}")));
            }
        }
        for who in ["own_side", "foe_side"] {
            names.extend((0..MAX_ACTIVE).map(|s| format!("{who}.slot{s}_row")));
        }
        names
    }

    /// The number of tokens each kind of id can take in `tables`' format:
    /// `(species, abilities, items, moves)`, each [`OFFSET`] plus its dex
    /// table's length (an embedding table this big covers every token).
    pub fn vocab(tables: &Tables) -> (usize, usize, usize, usize) {
        let dex = tables.dex;
        let n = |len: usize| len + usize::from(OFFSET);
        (n(dex.species.len()), n(dex.abilities.len()), n(dex.items.len()), n(dex.moves.len()))
    }
}

fn species_token(id: Option<SpeciesId>) -> u16 {
    id.map_or(UNKNOWN, |s| token(s.0))
}

fn ability_token(a: AbilityState) -> u16 {
    match a {
        AbilityState::Known(AbilityId(id)) => token(id),
        AbilityState::Unknown => UNKNOWN,
    }
}

fn item_token(i: ItemState) -> u16 {
    match i {
        ItemState::Known(ItemId(id)) => token(id),
        ItemState::Unknown => UNKNOWN,
        // It holds nothing now: whatever it held is gone.
        ItemState::NoItem | ItemState::Gone { .. } => NONE,
    }
}

fn move_token(m: MoveKnowledge) -> u16 {
    match m {
        MoveKnowledge::Known(MoveId(id)) => token(id),
        MoveKnowledge::Unknown => UNKNOWN,
        MoveKnowledge::Empty => NONE,
    }
}

/// One row's tokens into `o` (its [`ROW`] values).
fn id_row(m: &MonRef<'_>, o: &mut [f32]) {
    if !m.present() {
        o.fill(f32::from(PAD));
        return;
    }
    o[0] = f32::from(species_token(m.species()));
    o[1] = f32::from(ability_token(m.ability()));
    o[2] = f32::from(item_token(m.item()));
    for (k, mv) in m.moves().iter().enumerate() {
        o[3 + k] = f32::from(move_token(mv.slot));
    }
}

impl Encoder for BasicIds {
    fn size(&self) -> usize {
        BasicIds::SIZE
    }

    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]) {
        let ctx = ViewCtx::new(view, tables);
        let (basic, ids) = out.split_at_mut(Basic::SIZE);
        Basic::write(&ctx, tables, basic);
        for (side, rows) in ctx.mons.iter().enumerate() {
            for (row, m) in rows.iter().enumerate() {
                id_row(m, &mut ids[(side * ROWS + row) * ROW..][..ROW]);
            }
        }
        let slots = &mut ids[2 * ROWS * ROW..];
        for side in 0..2 {
            for s in 0..MAX_ACTIVE {
                let row = ctx.slot_rows[side][s].map_or(0, |r| u16::from(r) + 1);
                slots[side * MAX_ACTIVE + s] = f32::from(row);
            }
        }
    }
}

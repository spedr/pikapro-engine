//! The `basic` observation: one small `f32` vector a plain MLP can read.
//!
//! Twelve Pokémon rows (the player's six, then the foe's), the two sides,
//! then the field. No ids: everything is a flag or a number near 0..1.
//!
//! | block | values |
//! |---|---|
//! | Pokémon | `present`, `active`, `fainted`, `hp` (fraction), `status_*` (6), `boost_*` (7, stage / 6), `type_*` (18), `gimmick` (Mega Evolved or Terastallized) |
//! | each of its 4 moves | `known`, `base_power` (/ 200), `type_*` (18), `physical`, `special`, `status`, `pp` (fraction), `disabled` |
//! | each side | `team_size` (/ 6), `fainted` (over the team size), `gimmick_used`, then one value per side condition (layers over its maximum) |
//! | field | `weather_*` (7), `terrain_*` (4), `trick_room`, `gravity`, `magic_room`, `wonder_room`, `turn` (min(turn, 100) / 100), `request_*` (4) |
//!
//! Foe rows follow [`ViewCtx`](super::ViewCtx): what isn't known yet is 0, and `hp` is the
//! shown percentage.
//!
//! It is written for speed, with helpers private to this crate. For an
//! encoder of your own, start from the example at [`Encoder`] instead.

use pikapro::MAX_MOVES;
use pikapro::state::{SideCondition, Terrain, Weather};
use pikapro_data::{MoveId, Type};
use pikapro_view::{OwnRequest, PlayerView, PublicSide};

use super::ctx::{MonRef, ROWS, Rows, each_row, revealed_moves};
use super::{Encoder, flag, one_hot};
use crate::tables::Tables;

const STATUSES: [&str; 6] = ["brn", "frz", "par", "psn", "tox", "slp"];
const BOOSTS: [&str; 7] = ["atk", "def", "spa", "spd", "spe", "accuracy", "evasion"];
const CATEGORIES: [&str; 3] = ["physical", "special", "status"];
const WEATHERS: [&str; 7] = ["sun", "rain", "sand", "snow", "harsh_sun", "heavy_rain", "strong_winds"];
const TERRAINS: [&str; 4] = ["electric", "grassy", "misty", "psychic"];
const PSEUDO: [&str; 4] = ["trick_room", "gravity", "magic_room", "wonder_room"];
const REQUESTS: [&str; 4] = ["wait", "team_preview", "move", "force_switch"];
/// The side conditions, in [`SideCondition::ALL`]'s order.
const CONDITIONS: [&str; SideCondition::ALL.len()] = [
    "reflect",
    "light_screen",
    "aurora_veil",
    "tailwind",
    "safeguard",
    "mist",
    "wide_guard",
    "quick_guard",
    "stealth_rock",
    "spikes",
    "toxic_spikes",
    "sticky_web",
    "fire_pledge",
    "grass_pledge",
    "water_pledge",
];

/// The types of a one-hot: Stellar is never a Pokémon's or a move's type.
const TYPES: usize = Type::COUNT;
/// One move slot: `known`, `base_power`, the type, the category, `pp` and
/// `disabled`.
const MOVE: usize = 1 + 1 + TYPES + CATEGORIES.len() + 1 + 1;
/// One Pokémon row.
const MON: usize = 4 + STATUSES.len() + BOOSTS.len() + TYPES + 1 + MAX_MOVES * MOVE;
/// One side.
const SIDE: usize = 3 + SideCondition::ALL.len();
/// The field.
const FIELD: usize = WEATHERS.len() + TERRAINS.len() + PSEUDO.len() + 1 + REQUESTS.len();

/// The most layers a side condition has.
const fn max_layers(c: SideCondition) -> u8 {
    match c {
        SideCondition::Spikes => 3,
        SideCondition::ToxicSpikes => 2,
        _ => 1,
    }
}

/// The name of the type in a one-hot's `k`-th place.
fn type_name(k: usize) -> String {
    Type::ALL[k].name().to_ascii_lowercase()
}

/// A weather's place in the `weather_*` one-hot.
const fn weather_index(w: Weather) -> usize {
    match w {
        Weather::Sun => 0,
        Weather::Rain => 1,
        Weather::Sand => 2,
        Weather::Snow => 3,
        Weather::HarshSun => 4,
        Weather::HeavyRain => 5,
        Weather::StrongWinds => 6,
    }
}

/// A terrain's place in the `terrain_*` one-hot.
const fn terrain_index(t: Terrain) -> usize {
    match t {
        Terrain::Electric => 0,
        Terrain::Grassy => 1,
        Terrain::Misty => 2,
        Terrain::Psychic => 3,
    }
}

/// The `basic` observation (see the module documentation), and its column
/// names. Its size is the same in every format.
#[derive(Clone, Copy, Debug, Default)]
pub struct Basic;

impl Basic {
    /// Values per player.
    pub const SIZE: usize = 2 * ROWS * MON + 2 * SIDE + FIELD;

    /// The name of every value, in order: `own0.hp`,
    /// `foe3.move1_base_power`, `foe_side.spikes`, `field.weather_rain`.
    pub fn columns() -> Vec<String> {
        let mut names = Vec::with_capacity(Basic::SIZE);
        for who in ["own", "foe"] {
            for row in 0..ROWS {
                let p = format!("{who}{row}");
                names.extend(["present", "active", "fainted", "hp"].map(|n| format!("{p}.{n}")));
                names.extend(STATUSES.map(|n| format!("{p}.status_{n}")));
                names.extend(BOOSTS.map(|n| format!("{p}.boost_{n}")));
                names.extend((0..TYPES).map(|t| format!("{p}.type_{}", type_name(t))));
                names.push(format!("{p}.gimmick"));
                for k in 0..MAX_MOVES {
                    let m = format!("{p}.move{k}");
                    names.push(format!("{m}_known"));
                    names.push(format!("{m}_base_power"));
                    names.extend((0..TYPES).map(|t| format!("{m}_type_{}", type_name(t))));
                    names.extend(CATEGORIES.map(|n| format!("{m}_{n}")));
                    names.push(format!("{m}_pp"));
                    names.push(format!("{m}_disabled"));
                }
            }
        }
        for who in ["own_side", "foe_side"] {
            names.extend(["team_size", "fainted", "gimmick_used"].map(|n| format!("{who}.{n}")));
            names.extend(CONDITIONS.map(|n| format!("{who}.{n}")));
        }
        names.extend(WEATHERS.map(|n| format!("field.weather_{n}")));
        names.extend(TERRAINS.map(|n| format!("field.terrain_{n}")));
        names.extend(PSEUDO.map(|n| format!("field.{n}")));
        names.push("field.turn".into());
        names.extend(REQUESTS.map(|n| format!("field.request_{n}")));
        names
    }
}

/// The row of a Pokémon (`o`: zero). Inlined into each of [`each_row`]'s
/// kinds of row, where the sources a kind doesn't have fold away.
///
/// The CPU guesses badly which Pokémon have a status or a second type, so
/// there is no branch on either: without one, the one-hot sets a place that is
/// overwritten afterwards.
#[inline(always)]
fn mon_row(m: &MonRef<'_>, tables: &Tables, o: &mut [f32; MON]) {
    // Status 0 (none) sets `o[HP]`, which the HP written below overwrites.
    const HP: usize = 3;
    one_hot(&mut o[HP..=HP + STATUSES.len()], m.status() as usize);
    o[0] = 1.0;
    o[1] = flag(m.is_active());
    o[2] = flag(m.is_fainted());
    o[HP] = m.hp_frac();
    let at = HP + 1 + STATUSES.len();
    // Off the field its stages are 0, as the row is.
    if m.is_active() {
        for (o, b) in o[at..at + BOOSTS.len()].iter_mut().zip(m.boosts()) {
            *o = f32::from(b) / 6.0;
        }
    }
    let at = at + BOOSTS.len();
    if let Some(t) = m.types_inline(tables) {
        // Stellar and `???` are past the one-hot, and write nothing. No
        // second type sets the place after the types, which the gimmick
        // flag below overwrites.
        one_hot(&mut o[at..at + TYPES], t.set.primary as usize);
        one_hot(&mut o[at..=at + TYPES], t.set.secondary.map_or(TYPES, |t| t as usize).min(TYPES));
        if let Some(a) = t.added {
            one_hot(&mut o[at..at + TYPES], a as usize);
        }
    }
    let at = at + TYPES;
    o[at] = flag(m.terastallized() | m.is_mega());
    // What a foe revealed is written after all the rows ([`foe_moves`]).
    if m.only_revealed() {
        return;
    }
    let (moves, _) = o[at + 1..].as_chunks_mut::<MOVE>();
    m.each_known_move(tables, |i, id, pp, disabled| {
        if let Some(o) = moves.get_mut(i) {
            move_slot(tables, o, id, pp, disabled);
        }
    });
}

/// A known move slot (`o`: zero).
#[inline(always)]
fn move_slot(tables: &Tables, o: &mut [f32; MOVE], id: MoveId, pp: f32, disabled: bool) {
    let facts = tables.move_facts(id);
    o[0] = 1.0;
    o[1] = f32::from(facts.base_power) / 200.0;
    one_hot(&mut o[2..2 + TYPES], usize::from(facts.ty));
    one_hot(&mut o[2 + TYPES..2 + TYPES + CATEGORIES.len()], usize::from(facts.category));
    o[MOVE - 2] = pp;
    o[MOVE - 1] = flag(disabled);
}

/// The move slots of the foe rows `rows` that [`mon_row`] leaves. How many
/// moves a foe has revealed is hard to predict, so there is one loop over
/// all of them, not one per row.
fn foe_moves(view: &PlayerView<'_>, tables: &Tables, rows: &mut [[f32; MON]]) {
    const FIRST: usize = MON - MAX_MOVES * MOVE;
    revealed_moves(view, tables, |row, i, id, pp| {
        if let Some(o) = rows.get_mut(row).and_then(|o| o[FIRST..].as_chunks_mut::<MOVE>().0.get_mut(i)) {
            move_slot(tables, o, id, pp, false);
        }
    });
}

/// The Pokémon rows of an observation (zero until written), the player's
/// first.
struct MonRows<'o> {
    tables: &'o Tables,
    out: &'o mut [[f32; MON]],
}

impl<'a> Rows<'a> for MonRows<'_> {
    #[inline(always)]
    fn row(&mut self, m: MonRef<'a>) {
        let side = usize::from(!m.own);
        mon_row(&m, self.tables, &mut self.out[side * ROWS + m.row as usize]);
    }
}

/// Writes `value` to `out[*at]` and moves on.
#[inline(always)]
fn push(out: &mut [f32], at: &mut usize, value: f32) {
    out[*at] = value;
    *at += 1;
}

fn side_row(s: &PublicSide, o: &mut [f32]) {
    let size = s.team_size.min(ROWS as u8);
    let mut at = 0;
    push(o, &mut at, f32::from(size) / 6.0);
    push(o, &mut at, if size > 0 { f32::from(s.fainted.min(size)) / f32::from(size) } else { 0.0 });
    push(o, &mut at, flag(s.tera_used | s.mega_used));
    // A condition the side doesn't have is 0, as the row is; most have none.
    if s.conditions.iter().fold(0, |up, c| up | c.layers) == 0 {
        return;
    }
    for (o, c) in o[at..].iter_mut().zip(SideCondition::ALL) {
        let layers = s.conditions[c as usize].layers;
        if layers > 0 {
            *o = f32::from(layers.min(max_layers(c))) / f32::from(max_layers(c));
        }
    }
}

fn field_row(view: &PlayerView<'_>, o: &mut [f32]) {
    let f = view.field();
    // No weather, or no terrain, sets the place after its one-hot, which the
    // next write overwrites.
    let mut at = WEATHERS.len();
    one_hot(&mut o[..=at], f.weather.map_or(WEATHERS.len(), weather_index));
    o[at] = 0.0;
    one_hot(&mut o[at..=at + TERRAINS.len()], f.terrain.map_or(TERRAINS.len(), terrain_index));
    at += TERRAINS.len();
    for on in [f.trick_room, f.gravity, f.magic_room, f.wonder_room].map(|t| t.is_some()) {
        push(o, &mut at, flag(on));
    }
    push(o, &mut at, f32::from(view.turn().min(100)) / 100.0);
    let request = match view.own.request {
        OwnRequest::Wait => 0,
        OwnRequest::TeamPreview { .. } => 1,
        OwnRequest::Move => 2,
        OwnRequest::ForceSwitch { .. } => 3,
    };
    one_hot(&mut o[at..], request);
}

impl Encoder for Basic {
    fn size(&self) -> usize {
        Basic::SIZE
    }

    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]) {
        out.fill(0.0);
        let (rows, rest) = out.split_at_mut(2 * ROWS * MON);
        let rows = rows.as_chunks_mut::<MON>().0;
        each_row(view, tables, &mut MonRows { tables, out: rows });
        foe_moves(view, tables, &mut rows[ROWS..]);
        side_row(view.my_side(), &mut rest[..SIDE]);
        side_row(view.foe_side(), &mut rest[SIDE..2 * SIDE]);
        field_row(view, &mut rest[2 * SIDE..]);
    }
}

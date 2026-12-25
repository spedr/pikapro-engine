//! Which moves have code of their own at each step of a move.
//!
//! Every step of a move asks many hooks that only a few moves have (its
//! `onTry`, `onTryHit`, `onHit`, `basePowerCallback`, ...), each a `match`
//! on the move with an arm for each of those moves. Compiled, such a `match`
//! compares the move with some ids in the middle first, and which way that
//! comparison goes is a coin flip, though the answer is nearly always "no
//! arm". [`has`] answers for all the hooks of a step at once, with one
//! load.
//!
//! The table is made at compile time. A hook that only answers yes or no is
//! a `const fn`, asked for every move ([`answered`]); [`HOOKS`] lists the
//! others with the moves they name, and a test compares that list with their
//! source. Where a step is skipped through [`run`] or [`skipped`], debug
//! builds also run its hooks on a copy and check that they do nothing. A
//! step that is only asked about with [`has`] has no such check: a new hook
//! of it that isn't in [`HOOKS`] is never called, and nothing says so.

use pikapro_data::MoveId;
use pikapro_data::gen9::moves as ids;

use super::{
    conditions, field, itemmoves, manipulation, multiturn, order, pledges, power, protect, status, switching, volatiles,
};
use crate::battle::Battle;
use crate::typing;

/// A move's own `onTry` and `onPrepareHit` (`moves::try_spread_move_hit`).
pub(crate) const TRY: u32 = 1 << 0;
/// Its `onTryImmunity`.
pub(crate) const TRY_IMMUNITY: u32 = 1 << 1;
/// Its `onTryHit`.
pub(crate) const TRY_HIT: u32 = 1 << 2;
/// Its `onHit`, and what `moves::run_move_effects` does for it alone.
pub(crate) const ON_HIT: u32 = 1 << 3;
/// Its `onAfterHit`.
pub(crate) const AFTER_HIT: u32 = 1 << 4;
/// Its `onModifyTarget`, `onModifyType` and `onModifyMove`, and Struggle.
pub(crate) const MODIFY: u32 = 1 << 5;
/// Its `onTryMove`.
pub(crate) const TRY_MOVE: u32 = 1 << 6;
/// Its `selfBoost`, `onAfterMoveSecondarySelf` and `onMoveFail`.
pub(crate) const AFTER_USE: u32 = 1 << 7;
/// Its `beforeMoveCallback` and `onAfterMove`, and what `moves::run_move` does
/// for it alone.
pub(crate) const RUN: u32 = 1 << 8;
/// Its `damageCallback` or fixed `damage`.
pub(crate) const FIXED_DAMAGE: u32 = 1 << 9;
/// Its `basePowerCallback`.
pub(crate) const POWER: u32 = 1 << 10;
/// Its `beforeTurnCallback` and `priorityChargeCallback`.
pub(crate) const QUEUE: u32 = 1 << 11;
/// The request can show another target than its own.
pub(crate) const REQUEST_TARGET: u32 = 1 << 12;
/// Its `onDisableMove`.
pub(crate) const OWN_DISABLE: u32 = 1 << 13;
/// It breaks protection (`breaksProtect`).
pub(crate) const BREAK: u32 = 1 << 14;
/// A status move a module implements (`moves::hit_steps`).
pub(crate) const HANDLED: u32 = 1 << 15;
/// What the damage calculation does for it alone: `willCrit`, the stats it
/// overrides or ignores, its `onBasePower`.
pub(crate) const CALC: u32 = 1 << 16;
/// A pledge.
pub(crate) const PLEDGE: u32 = 1 << 17;

/// A step, one of its hooks (`module::function`) and the moves the hook
/// names.
type Hook = (u32, &'static str, &'static [MoveId]);

#[rustfmt::skip]
const HOOKS: &[Hook] = &[
    (TRY, "manipulation::on_try", &[
        ids::CLANGOROUS_SOUL, ids::DARK_VOID, ids::FILLET_AWAY, ids::REST, ids::SPIT_UP, ids::STOCKPILE,
        ids::SWALLOW,
    ]),
    (TRY, "power::on_try", &[ids::AURA_WHEEL, ids::HYPERSPACE_FURY]),
    (TRY, "multiturn::on_try", &[
        ids::COMEUPPANCE, ids::COUNTER, ids::DOOM_DESIRE, ids::FUTURE_SIGHT, ids::METAL_BURST, ids::MIRROR_COAT,
    ]),
    (TRY, "volatiles::try_move", &[ids::FAKE_OUT, ids::FIRST_IMPRESSION]),
    (TRY, "conditions::try_move", &[ids::MAGNET_RISE, ids::NO_RETREAT]),
    (TRY, "switching::on_try", &[ids::TELEPORT]),
    (TRY, "field::try_move", &[ids::AURORA_VEIL, ids::QUICK_GUARD, ids::STEEL_ROLLER, ids::WIDE_GUARD]),
    (TRY, "order::on_try", &[
        ids::FOLLOW_ME, ids::LAST_RESORT, ids::ME_FIRST, ids::RAGE_POWDER, ids::ROUND, ids::SLEEP_TALK,
        ids::SNORE, ids::SUCKER_PUNCH, ids::THUNDERCLAP, ids::UPPER_HAND,
    ]),
    (TRY, "itemmoves::on_try", &[ids::BELCH, ids::POLTERGEIST, ids::STUFF_CHEEKS]),
    (TRY, "conditions::prepare_hit", &[ids::DESTINY_BOND, ids::ENDURE]),
    (TRY, "order::prepare_hit", &[ids::ALLY_SWITCH]),
    (TRY, "itemmoves::prepare_hit", &[ids::FLING]),
    (TRY_IMMUNITY, "power::try_immunity", &[ids::DREAM_EATER, ids::ENDEAVOR]),
    (TRY_IMMUNITY, "conditions::try_immunity", &[
        ids::ATTRACT, ids::BLOCK, ids::CAPTIVATE, ids::LEECH_SEED, ids::MEAN_LOOK, ids::OCTOLOCK,
        ids::SPIDER_WEB,
    ]),
    (TRY_IMMUNITY, "itemmoves::try_immunity", &[ids::SWITCHEROO, ids::TRICK, ids::WORRY_SEED]),
    (TRY_HIT, "volatiles::try_hit", &[ids::DISABLE, ids::STRUGGLE]),
    (TRY_HIT, "conditions::try_hit", &[ids::CURSE, ids::SHED_TAIL, ids::SUBSTITUTE, ids::YAWN]),
    (TRY_HIT, "field::move_try_hit", &[ids::BRICK_BREAK, ids::PSYCHIC_FANGS, ids::RAGING_BULL]),
    (TRY_HIT, "slots::try_hit", &[ids::HEALING_WISH, ids::LUNAR_DANCE, ids::REVIVAL_BLESSING]),
    (TRY_HIT, "order::try_hit", &[ids::HELPING_HAND]),
    (TRY_HIT, "manipulation::try_hit", &[
        ids::CELEBRATE, ids::CLANGOROUS_SOUL, ids::ELECTRIFY, ids::FILLET_AWAY, ids::LOCK_ON, ids::PSYCHO_SHIFT,
        ids::SPLASH,
    ]),
    (TRY_HIT, "itemmoves::try_hit", &[
        ids::ENTRAINMENT, ids::GASTRO_ACID, ids::POLTERGEIST, ids::ROLE_PLAY, ids::SIMPLE_BEAM, ids::WORRY_SEED,
    ]),
    (TRY_HIT, "multiturn::try_hit", &[ids::UPROAR]),
    (ON_HIT, "manipulation::on_hit", &[
        ids::ACUPRESSURE, ids::BELLY_DRUM, ids::CLANGOROUS_SOUL, ids::CLEAR_SMOG, ids::CONVERSION,
        ids::CONVERSION_2, ids::CURSE, ids::FILLET_AWAY, ids::FLORAL_HEALING, ids::FORESTS_CURSE,
        ids::GUARD_SPLIT, ids::GUARD_SWAP, ids::HEAL_BELL, ids::HEAL_PULSE, ids::HEART_SWAP,
        ids::JUNGLE_HEALING, ids::LOCK_ON, ids::LUNAR_BLESSING, ids::MAGIC_POWDER, ids::MOONLIGHT,
        ids::MORNING_SUN, ids::PAIN_SPLIT, ids::POWER_SPLIT, ids::POWER_SWAP, ids::PSYCH_UP, ids::REFLECT_TYPE,
        ids::REST, ids::SHORE_UP, ids::SOAK, ids::SPEED_SWAP, ids::STRENGTH_SAP, ids::SWALLOW, ids::SYNTHESIS,
        ids::TAKE_HEART, ids::TOPSY_TURVY, ids::TRICK_OR_TREAT,
    ]),
    (ON_HIT, "field::on_hit", &[ids::FIRE_PLEDGE, ids::GRASS_PLEDGE, ids::STEEL_ROLLER, ids::WATER_PLEDGE]),
    (ON_HIT, "hazards::on_hit", &[ids::DEFOG, ids::TIDY_UP]),
    (ON_HIT, "itemmoves::on_hit", &[
        ids::BUG_BITE, ids::CORROSIVE_GAS, ids::DOODLE, ids::ENTRAINMENT, ids::FLING, ids::INCINERATE,
        ids::PLUCK, ids::RECYCLE, ids::ROLE_PLAY, ids::SIMPLE_BEAM, ids::SKILL_SWAP, ids::STUFF_CHEEKS,
        ids::SWITCHEROO, ids::TRICK, ids::WORRY_SEED,
    ]),
    (ON_HIT, "slots::self_destruct_if_hit", &[ids::HEALING_WISH, ids::LUNAR_DANCE]),
    (ON_HIT, "switching::on_hit", &[ids::PARTING_SHOT]),
    (ON_HIT, "moves::own_on_hit", &[ids::PARTING_SHOT, ids::SHELL_SIDE_ARM]),
    (ON_HIT, "moves::run_move_effects", &[ids::CURSE]),
    (AFTER_HIT, "field::after_hit", &[ids::ICE_SPINNER]),
    (AFTER_HIT, "hazards::after_hit", &[ids::CEASELESS_EDGE, ids::MORTAL_SPIN, ids::RAPID_SPIN, ids::STONE_AXE]),
    (AFTER_HIT, "itemmoves::after_hit", &[ids::COVET, ids::KNOCK_OFF, ids::THIEF]),
    (MODIFY, "multiturn::modify_target", &[ids::COMEUPPANCE, ids::METAL_BURST]),
    (MODIFY, "conditions::modify_move", &[ids::CURSE]),
    (MODIFY, "power::on_modify_move", &[
        ids::BEAT_UP, ids::BLEAKWIND_STORM, ids::BLIZZARD, ids::EXPANDING_FORCE, ids::GROWTH, ids::HURRICANE,
        ids::PHOTON_GEYSER, ids::PRESENT, ids::SANDSEAR_STORM, ids::SHELL_SIDE_ARM, ids::TERA_BLAST,
        ids::TERA_STARSTORM, ids::TERRAIN_PULSE, ids::THUNDER, ids::WEATHER_BALL, ids::WILDBOLT_STORM,
    ]),
    (MODIFY, "multiturn::modify_move", &[ids::ROLLOUT]),
    (MODIFY, "moves::use_move", &[ids::STRUGGLE]),
    (TRY_MOVE, "power::try_move", &[ids::BURN_UP, ids::DOUBLE_SHOCK, ids::ECHOED_VOICE]),
    (TRY_MOVE, "conditions::pollen_puff_try_move", &[ids::POLLEN_PUFF]),
    (AFTER_USE, "power::after_use_move", &[
        ids::CLANGING_SCALES, ids::FELL_STINGER, ids::ORDER_UP, ids::RELIC_SONG, ids::SCALE_SHOT,
    ]),
    (AFTER_USE, "power::move_fail", &[ids::AXE_KICK, ids::HIGH_JUMP_KICK, ids::STEEL_BEAM, ids::SUPERCELL_SLAM]),
    (RUN, "moves::run_move_inner", &[ids::BLOOD_MOON, ids::CURSE, ids::GIGATON_HAMMER, ids::STRUGGLE]),
    (RUN, "multiturn::before_move_callback", &[ids::FOCUS_PUNCH]),
    (RUN, "manipulation::after_move", &[ids::SPARKLING_ARIA, ids::SPIT_UP]),
    (RUN, "multiturn::after_move", &[ids::BEAK_BLAST]),
    (FIXED_DAMAGE, "multiturn::damage_callback", &[
        ids::COMEUPPANCE, ids::COUNTER, ids::METAL_BURST, ids::MIRROR_COAT,
    ]),
    (FIXED_DAMAGE, "power::damage_callback", &[ids::ENDEAVOR]),
    (FIXED_DAMAGE, "effects::fixed_damage", &[
        ids::DRAGON_RAGE, ids::FINAL_GAMBIT, ids::NIGHT_SHADE, ids::RUINATION, ids::SEISMIC_TOSS,
        ids::SONIC_BOOM, ids::SUPER_FANG,
    ]),
    (POWER, "power::base_power_callback", &[
        ids::ACROBATICS, ids::ASSURANCE, ids::AVALANCHE, ids::BEAT_UP, ids::CRUSH_GRIP, ids::DRAGON_ENERGY,
        ids::ECHOED_VOICE, ids::ELECTRO_BALL, ids::ERUPTION, ids::FLAIL, ids::FURY_CUTTER, ids::GRASS_KNOT,
        ids::GYRO_BALL, ids::HARD_PRESS, ids::HEAT_CRASH, ids::HEAVY_SLAM, ids::HEX, ids::INFERNAL_PARADE,
        ids::LAST_RESPECTS, ids::LOW_KICK, ids::PAYBACK, ids::POWER_TRIP, ids::RAGE_FIST, ids::REVERSAL,
        ids::RISING_VOLTAGE, ids::STOMPING_TANTRUM, ids::STORED_POWER, ids::TEMPER_FLARE, ids::TERA_BLAST,
        ids::WATER_SPOUT,
    ]),
    (POWER, "manipulation::base_power", &[ids::SPIT_UP]),
    (POWER, "effects::base_power", &[ids::TRIPLE_AXEL, ids::TRIPLE_KICK, ids::WATER_SHURIKEN]),
    (POWER, "multiturn::base_power", &[ids::ROLLOUT]),
    (POWER, "order::base_power_callback", &[ids::ROUND]),
    (QUEUE, "multiturn::priority_charge_action", &[ids::BEAK_BLAST, ids::CHILLY_RECEPTION, ids::FOCUS_PUNCH]),
    (QUEUE, "multiturn::before_turn_action", &[ids::COUNTER, ids::MIRROR_COAT]),
    (REQUEST_TARGET, "conditions::request_target", &[ids::CURSE, ids::POLLEN_PUFF, ids::TERA_STARSTORM]),
    (OWN_DISABLE, "itemmoves::own_disable_move", &[
        ids::BELCH, ids::FAKE_OUT, ids::FIRST_IMPRESSION, ids::LAST_RESORT, ids::STUFF_CHEEKS,
    ]),
];

/// The steps whose yes-or-no hooks say yes for `m`.
const fn answered(m: MoveId) -> u32 {
    let mut own = 0;
    if protect::handles(m) {
        own |= TRY;
    }
    if conditions::handles(m) {
        own |= TRY_HIT;
    }
    if manipulation::skips_data_boosts(m) || conditions::has_on_hit(m) || order::handles_hit(m) || order::has_self(m) {
        own |= ON_HIT;
    }
    if typing::has_own_type(m) {
        own |= MODIFY;
    }
    if multiturn::is_two_turn(m) {
        own |= TRY_MOVE;
    }
    if pledges::is_pledge(m) {
        own |= POWER | PLEDGE;
    }
    if protect::breaks_protect(m) {
        own |= BREAK;
    }
    if protect::handles(m)
        || status::handles(m)
        || volatiles::handles(m)
        || switching::handles(m)
        || manipulation::handles(m)
        || power::handles(m)
        || field::handles(m)
        || order::handles(m)
        || itemmoves::handles(m)
    {
        own |= HANDLED;
    }
    if power::will_crit(m)
        || power::uses_target_attack(m)
        || power::offensive_stat(m).is_some()
        || power::defensive_stat(m).is_some()
        || power::ignores_defensive(m)
        || power::ignores_burn(m)
        || power::has_own_base_power(m)
    {
        own |= CALC;
    }
    own
}

/// The table's size: a power of two, so that a masked id needs no bounds
/// check. The stand-ins that are no dex move (`recharge`, the locked-move
/// effect: the last ids there are) fall on its unused end.
const SIZE: usize = 1024;
const _: () = {
    let unused = pikapro_data::gen9::DEX.moves.len();
    assert!(super::volatiles::RECHARGE.index() % SIZE >= unused);
    assert!(super::multiturn::LOCKED_MOVE_EFFECT.index() % SIZE >= unused);
};

/// The steps each move has hooks in.
static OWN: [u32; SIZE] = {
    let mut own = [0; SIZE];
    let mut i = 0;
    while i < SIZE {
        own[i] = answered(MoveId(i as u16));
        i += 1;
    }
    let mut i = 0;
    while i < HOOKS.len() {
        let (step, _, moves) = HOOKS[i];
        let mut j = 0;
        while j < moves.len() {
            own[moves[j].index()] |= step;
            j += 1;
        }
        i += 1;
    }
    own
};

/// Whether `move_id` has a hook in one of `steps`.
#[inline(always)]
pub(crate) fn has(move_id: MoveId, steps: u32) -> bool {
    OWN[move_id.index() % SIZE] & steps != 0
}

/// Calls `run`, which asks the hooks of `step`, if `move_id` has one of
/// them. Otherwise returns true ("go on").
#[inline(always)]
#[cfg_attr(debug_assertions, track_caller)]
pub(crate) fn run(battle: &mut Battle, move_id: MoveId, step: u32, run: impl FnOnce(&mut Battle) -> bool) -> bool {
    if has(move_id, step) {
        return run(battle);
    }
    skipped(battle, move_id, run);
    true
}

/// Called where the hooks of a step are skipped. Debug builds run them, as
/// `run`, on a copy of the battle: they must return true (for "go on") and
/// change nothing.
#[inline(always)]
#[cfg_attr(debug_assertions, track_caller)]
pub(crate) fn skipped(battle: &Battle, move_id: MoveId, run: impl FnOnce(&mut Battle) -> bool) {
    #[cfg(debug_assertions)]
    {
        let mut copy = battle.clone();
        let goes_on = run(&mut copy);
        assert!(
            goes_on && copy.state == battle.state && copy.rng == battle.rng,
            "a hook missing from `own::HOOKS` for {move_id:?}"
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = (battle, move_id, run);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source of `function` in `source`, up to the closing brace at its
    /// own indentation.
    fn body<'a>(source: &'a str, function: &str) -> &'a str {
        let start = source.find(&format!("fn {function}(")).unwrap_or_else(|| panic!("no function {function}"));
        let line = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let indent = source[line..].len() - source[line..].trim_start_matches(' ').len();
        let end = source[start..].find(&format!("\n{}}}", " ".repeat(indent))).expect("a function ends");
        &source[start..start + end]
    }

    /// The moves `body` names: every `ids::NAME` (`mv`, `move_ids`,
    /// `moves`).
    fn named(body: &str) -> Vec<MoveId> {
        let dex = &pikapro_data::gen9::DEX;
        let mut found: Vec<MoveId> = ["ids::", "mv::", "moves::"]
            .iter()
            .flat_map(|prefix| body.match_indices(prefix).map(|(i, _)| &body[i + prefix.len()..]))
            .filter_map(|rest| {
                let end = rest.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))?;
                (end > 1).then(|| &rest[..end])
            })
            .map(|name| dex.move_by_name(&name.replace('_', "")).unwrap_or_else(|| panic!("no move {name}")))
            .collect();
        found.sort_by_key(|m| m.raw());
        found.dedup();
        found
    }

    /// [`HOOKS`] lists for each hook exactly the moves its source names, so
    /// a move added to a hook can't be forgotten there.
    #[test]
    fn hooks_list_the_moves_their_source_names() {
        let source = |module: &str| match module {
            "conditions" => include_str!("conditions.rs"),
            "effects" => include_str!("effects.rs"),
            "field" => include_str!("field.rs"),
            "hazards" => include_str!("hazards.rs"),
            "itemmoves" => include_str!("itemmoves.rs"),
            "manipulation" => include_str!("manipulation.rs"),
            "moves" => include_str!("moves.rs"),
            "multiturn" => include_str!("multiturn.rs"),
            "order" => include_str!("order.rs"),
            "power" => include_str!("power.rs"),
            "slots" => include_str!("slots.rs"),
            "switching" => include_str!("switching.rs"),
            "volatiles" => include_str!("volatiles.rs"),
            other => panic!("add {other}.rs here"),
        };
        for &(step, hook, moves) in HOOKS {
            let (module, function) = hook.split_once("::").expect("module::function");
            let mut listed = moves.to_vec();
            listed.sort_by_key(|m| m.raw());
            let body = body(source(module), function);
            assert_eq!(named(body), listed, "{hook}");
            // A hook that leaves the other moves to another function: that
            // one is a hook of the step too.
            for (i, arm) in body.match_indices("_ => ") {
                let rest = &body[i + arm.len()..];
                let end = rest.find(|c: char| !(c.is_ascii_lowercase() || c == '_' || c == ':')).unwrap_or(0);
                if rest[end..].starts_with('(') && rest[..end].contains("::") {
                    let (called, own) = (&rest[..end], HOOKS.iter().filter(|h| h.0 == step));
                    assert!(own.clone().any(|h| h.1 == called), "{hook} leaves moves to {called}");
                }
            }
        }
    }

    /// The table holds every listed move's steps, and nothing for the
    /// stand-ins that are no dex move.
    #[test]
    fn table_has_every_hook() {
        for &(step, hook, moves) in HOOKS {
            assert!(moves.iter().all(|&m| has(m, step)), "{hook}");
        }
        assert!(!has(super::super::volatiles::RECHARGE, u32::MAX));
        assert!(!has(super::super::multiturn::LOCKED_MOVE_EFFECT, u32::MAX));
        assert!(!has(ids::TACKLE, u32::MAX));
    }
}

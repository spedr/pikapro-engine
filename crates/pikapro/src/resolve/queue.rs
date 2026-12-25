//! Showdown's `BattleQueue` (`sim/battle-queue.ts`) and action ordering.
//!
//! Everything a battle does between two requests is an [`Action`] in the
//! queue: team preview picks, sending out leads, switches, switch-in
//! effects (`RunSwitch`), gimmicks, moves and the end of turn. Actions are
//! resolved, sorted and inserted exactly as Showdown does it, because that is
//! where many of its random draws happen: tie shuffles in `speedSort`, tie
//! placement in `insertChoice`, and the `getRandomTarget` calls made while
//! resolving move actions.

use core::cmp::Ordering;

use pikapro_data::{MoveId, MoveTarget};

use super::targeting::{self, Loc};
use super::{mon_action_speed, multiturn, order, position_of_mon, switching, update_speed_of, volatiles};
use crate::battle::Battle;
use crate::format::{Gimmick, Mechanics};
use crate::rng::BattleRng;
use crate::state::{Mon, Position, SideId};
use crate::util::StackVec;

/// A Pokémon by stable identity. Showdown actions hold the Pokémon object,
/// so an action follows its Pokémon even if team positions change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct MonRef {
    pub side: SideId,
    pub id: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum ActionKind {
    /// Team preview pick: `index` is the position in the chosen order.
    Team {
        index: u8,
    },
    /// Send out the leads.
    Start,
    /// A switch answering a forced-switch request. `from` is the move that
    /// flagged the outgoing Pokémon (U-turn), for the `[from]` annotation.
    InstaSwitch {
        target: MonRef,
        from: Option<MoveId>,
    },
    /// Start-of-turn effects.
    BeforeTurn,
    /// Revival Blessing's choice: revive the fainted `target`.
    RevivalBlessing {
        target: MonRef,
    },
    /// Showdown's `beforeTurnMove`, the `beforeTurnCallback`
    /// of a chosen move (Counter, Mirror Coat).
    BeforeTurnMove {
        move_id: MoveId,
        target_loc: Loc,
    },
    /// Showdown's `priorityChargeMove`, the
    /// `priorityChargeCallback` of a chosen move (Focus Punch, Beak Blast,
    /// Chilly Reception).
    PriorityChargeMove {
        move_id: MoveId,
        target_loc: Loc,
    },
    /// Switch-in effects for a Pokémon that just came in.
    RunSwitch,
    Switch {
        target: MonRef,
    },
    Terastallize,
    /// Showdown's `megaEvo` (`runMegaEvo`).
    MegaEvo,
    Move {
        slot: u8,
        move_id: MoveId,
        target_loc: Loc,
        gimmick: Option<Gimmick>,
    },
    /// End-of-turn effects.
    #[default]
    Residual,
}

impl ActionKind {
    /// Showdown's action `order`; lower runs first.
    pub fn order(self) -> u16 {
        match self {
            ActionKind::Team { .. } => 1,
            ActionKind::Start => 2,
            ActionKind::InstaSwitch { .. } => 3,
            ActionKind::BeforeTurn => 4,
            ActionKind::RevivalBlessing { .. } => 6,
            ActionKind::BeforeTurnMove { .. } => 5,
            ActionKind::RunSwitch => 101,
            ActionKind::Switch { .. } => 103,
            ActionKind::MegaEvo => 104,
            ActionKind::Terastallize => 106,
            ActionKind::PriorityChargeMove { .. } => 107,
            ActionKind::Move { .. } => 200,
            ActionKind::Residual => 300,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Action {
    pub kind: ActionKind,
    /// The acting Pokémon, if any.
    pub mon: Option<MonRef>,
    pub order: u16,
    pub priority: i8,
    pub speed: i32,
    /// The Pokémon at the move's target location when the action was
    /// resolved (Showdown's `originalTarget`, which
    /// `tracksTarget` moves follow).
    pub original_target: Option<MonRef>,
    /// The move that moved this action up (Showdown's
    /// `action.sourceEffect` from `prioritizeAction`: Round).
    pub source_effect: Option<MoveId>,
    /// That move's `ignoreAbility` (a Mold Breaker's Round), which this
    /// action's move takes (`move.ignoreAbility = sourceEffect.ignoreAbility`).
    pub source_ignores_ability: bool,
    /// Showdown's `fractionalPriority` in tenths (Quick Claw and
    /// Custap Berry +1, Lagging Tail, Full Incense, Stall and Mycelium
    /// Might -1), added to `priority` when sorting.
    pub fractional_priority: i8,
    /// What a refresh of the queue has to know of it ([`mark`]).
    pub mark: u16,
}

/// The bits of [`Action::mark`]: enough for [`refresh`] to tell that working
/// out the action's priority and speed again would change neither, and what
/// that would draw.
///
/// What the mark was worked out from must not change without the queue
/// knowing. That is the action itself (its move, target location and
/// original target) and its Pokémon's slot:
/// - Only what has just worked out an action's speed sets its mark
///   ([`Action::set_speed`]). An action that other code puts in the queue
///   ([`Queue::push`], [`Queue::insert`]) or changes in it
///   ([`Queue::change`]) has none, and nothing else reaches the actions.
/// - Whatever moves a Pokémon to another slot calls [`Queue::forget`]
///   (`switch_in`, `order::swap_position`). Team preview's picks need not:
///   the queue is refreshed only before a move.
///
/// [`refresh`] looks at all the rest again (the speeds, who stands, the
/// terrain, `ModifyPriority` handlers, a Pokémon revived in its slot).
mod mark {
    /// Bit `n` (0 to 3): working the action out again draws a target while
    /// the foes in `n` stand (what `order::draw_target` returned).
    pub const DRAWS: u16 = 0b1111;
    /// The Pokémon's slot, as `2 * side + slot`, from this bit on.
    pub const SLOT: u32 = 4;
    /// The action has a Pokémon.
    pub const MON: u16 = 1 << 6;
    /// Its move is Grassy Glide, whose priority depends on the terrain.
    pub const GLIDE: u16 = 1 << 7;
    /// The rest holds, and the priority is fixed (but for `GLIDE`) while
    /// nothing in the battle handles `ModifyPriority`.
    pub const KNOWN: u16 = 1 << 8;
}

/// What Showdown's `getActionSpeed` works out: an action's priority and
/// speed.
///
/// On its own until the action is in the queue: an action copied right
/// after two of its fields were written makes the CPU wait (it can't pass
/// small writes on to the copy's large reads before they have reached the
/// cache), at every action and every refresh of the queue.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ActionSpeed {
    priority: i8,
    mark: u16,
    speed: i32,
}

impl Action {
    pub fn new(kind: ActionKind, mon: Option<MonRef>) -> Action {
        Action { kind, mon, ..Action::default() }
    }

    #[inline(always)]
    pub fn set_speed(&mut self, speed: ActionSpeed) {
        self.priority = speed.priority;
        self.speed = speed.speed;
        self.mark = speed.mark;
    }

    /// Something its [`mark`] was worked out from changes, or may have.
    fn forget(&mut self) {
        self.mark = 0;
    }

    /// Showdown's `comparePriority` for actions: order ascending, then
    /// priority and speed descending. `Equal` means tied.
    pub fn compare(&self, other: &Action) -> Ordering {
        let priority = |a: &Action| a.priority as i16 * 10 + a.fractional_priority as i16;
        self.order.cmp(&other.order).then(priority(other).cmp(&priority(self))).then(other.speed.cmp(&self.speed))
    }

    /// A key that orders as [`Action::compare`]: `a.sort_key() <
    /// b.sort_key()` exactly when `a.compare(&b)` is `Less`, equal exactly
    /// when it is `Equal`. The order in the top 16 bits, then the
    /// priority in tenths (`priority * 10 + fractional_priority`, within
    /// ±1,407) descending, then the speed descending.
    #[inline]
    pub fn sort_key(&self) -> u64 {
        self.sort_key_with(ActionSpeed { priority: self.priority, speed: self.speed, mark: 0 })
    }

    /// The [`sort_key`](Action::sort_key) with `speed` set.
    #[inline]
    fn sort_key_with(&self, speed: ActionSpeed) -> u64 {
        let priority = speed.priority as i32 * 10 + self.fractional_priority as i32;
        let priority = (i16::MAX as i32 - priority) as u64 & 0xffff;
        let speed = !((speed.speed as u32) ^ 0x8000_0000) as u64;
        (self.order as u64) << 48 | priority << 32 | speed
    }
}

/// `resolveAction`'s list: an action after its extra ones, each with its
/// speed (not set in the action yet).
pub(crate) type Resolved = StackVec<(Action, ActionSpeed), 4>;

/// Upper bound on queued actions: 12 team picks + start, or a turn's
/// before-turn, 4 x (gimmick + move), residual and 4 switch-ins.
pub(crate) const QUEUE_CAPACITY: usize = 24;

/// The queued actions, front first. Shifting advances a head index instead
/// of moving the rest of the list.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Queue {
    items: StackVec<Action, QUEUE_CAPACITY>,
    head: u8,
    /// Each action is known to come before the next one, with no ties:
    /// sorting leaves the queue as it is.
    strict: bool,
}

/// An empty queue: copied whole, where a default made in place is written
/// field by field, 24 actions long.
static EMPTY: Queue = Queue {
    items: StackVec::empty_of(Action {
        kind: ActionKind::Residual,
        mon: None,
        order: 0,
        priority: 0,
        speed: 0,
        original_target: None,
        source_effect: None,
        source_ignores_ability: false,
        fractional_priority: 0,
        mark: 0,
    }),
    head: 0,
    strict: false,
};

impl Default for Queue {
    #[inline]
    fn default() -> Queue {
        EMPTY
    }
}

/// Compares the queued actions only (not those already shifted), as
/// [`Hash`](core::hash::Hash) hashes them.
impl PartialEq for Queue {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for Queue {}

/// Hashes the queued actions only (not those already shifted).
impl core::hash::Hash for Queue {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

impl Queue {
    /// Reads a field of each cache line a turn's actions come to be in
    /// ([`crate::util::warm`]).
    #[inline(always)]
    pub fn warm(&self) {
        use crate::util::warm;
        for i in [0, 2, 4, 6, 8] {
            warm(&self.items.stored(i).order);
        }
        warm(&self.head);
    }

    /// The queued actions, front first.
    #[inline]
    pub fn as_slice(&self) -> &[Action] {
        self.items.tail(self.head as usize)
    }

    /// The queued actions, to change. (Private: whoever changes what an
    /// action's [`mark`] was worked out from must [`Action::forget`] it.
    /// Other modules have [`Queue::change`], which does.)
    #[inline]
    fn as_mut_slice(&mut self) -> &mut [Action] {
        self.strict = false;
        self.items.tail_mut(self.head as usize)
    }

    /// Changes the first action that `which` is true of, if there is one:
    /// its order, its move or its target. (The next refresh works out its
    /// priority and speed.)
    pub fn change(&mut self, which: impl FnMut(&&mut Action) -> bool, change: impl FnOnce(&mut Action)) {
        if let Some(action) = self.as_mut_slice().iter_mut().find(which) {
            change(action);
            action.forget();
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.head as usize >= self.items.len()
    }

    pub fn shift(&mut self) -> Option<Action> {
        let action = *self.items.get(self.head as usize)?;
        self.head += 1;
        if self.head as usize == self.items.len() {
            self.clear();
        }
        Some(action)
    }

    #[inline]
    pub fn peek(&self) -> Option<&Action> {
        self.items.get(self.head as usize)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.head = 0;
        self.strict = false;
    }

    pub fn push(&mut self, mut action: Action) {
        self.make_room();
        self.strict = false;
        action.forget();
        self.items.push(action);
    }

    /// [`Queue::push`] with the action's speed.
    #[inline]
    fn push_with(&mut self, action: &Action, speed: ActionSpeed) {
        self.make_room();
        self.strict =
            self.strict && self.as_slice().last().is_none_or(|last| last.sort_key() < action.sort_key_with(speed));
        let slot = self.items.push_slot();
        *slot = *action;
        slot.set_speed(speed);
    }

    /// Inserts at `index` counted from the front of the queue.
    pub fn insert(&mut self, index: usize, mut action: Action) {
        self.make_room();
        self.strict = false;
        action.forget();
        self.items.insert(self.head as usize + index, action);
    }

    /// [`Queue::insert`] with the action's speed, where it is sorted.
    /// `tie`: it may tie with the one before or after.
    #[inline]
    fn insert_with(&mut self, index: usize, action: &Action, speed: ActionSpeed, tie: bool) {
        self.make_room();
        self.strict &= !tie;
        let slot = self.items.insert_slot(self.head as usize + index);
        *slot = *action;
        slot.set_speed(speed);
    }

    /// The Pokémon in `moved` change slots, or leave or enter one: what is
    /// queued for them has to be worked out again ([`Action::forget`]).
    pub fn forget(&mut self, moved: [MonRef; 2]) {
        for action in self.items.tail_mut(self.head as usize) {
            if action.mon.is_some_and(|m| m == moved[0] || m == moved[1]) {
                action.forget();
            }
        }
    }

    pub fn retain(&mut self, keep: impl FnMut(&Action) -> bool) {
        self.compact();
        self.items.retain(keep);
    }

    /// Showdown's `willAct`: is a move or switch still to come this turn?
    pub fn will_act(&self) -> bool {
        self.as_slice().iter().any(|a| {
            matches!(a.kind, ActionKind::Move { .. } | ActionKind::Switch { .. } | ActionKind::InstaSwitch { .. })
        })
    }

    fn make_room(&mut self) {
        if self.items.is_full() {
            self.compact();
        }
    }

    /// Drops the already-shifted prefix.
    fn compact(&mut self) {
        let head = self.head as usize;
        if head > 0 {
            let len = self.items.len();
            self.items.copy_within(head..len, 0);
            self.items.truncate(len - head);
            self.head = 0;
        }
    }
}

/// The longest list [`speed_sort`] accepts: the action queue or an event's
/// handlers (residual handlers from every mechanic across four Pokémon).
pub(crate) const SORT_CAPACITY: usize = 64;

/// Showdown's `queue.willMove(pokemon)` (`sim/battle-queue.ts`) for the
/// Pokémon at `pos`: its queued move action and the action's index in the
/// queue. `None` once it has fainted (`pokemon.fainted`, set by
/// `faintMessages`, which also empties its slot).
pub(crate) fn will_move_action(battle: &Battle, pos: Position) -> Option<(usize, Action)> {
    let mon = MonRef { side: pos.side, id: battle.state.at(pos)?.id };
    battle
        .queue
        .as_slice()
        .iter()
        .enumerate()
        .find(|(_, a)| matches!(a.kind, ActionKind::Move { .. }) && a.mon == Some(mon))
        .map(|(i, a)| (i, *a))
}

/// Whether the Pokémon at `pos` has a move action still queued
/// ([`will_move_action`]).
pub(crate) fn will_move(battle: &Battle, pos: Position) -> bool {
    will_move_action(battle, pos).is_some()
}

/// Showdown's `speedSort`: a selection sort that shuffles each group of tied
/// elements with the battle RNG, drawing exactly as Showdown does.
pub(crate) fn speed_sort<T>(list: &mut [T], rng: &mut BattleRng, compare: impl Fn(&T, &T) -> Ordering) {
    let len = list.len();
    assert!(len <= SORT_CAPACITY, "speed_sort: {len} elements exceed {SORT_CAPACITY}");
    // Most lists are a few active Pokémon or handlers: their indices fit
    // in a small array.
    if len <= 8 {
        speed_sort_in::<T, 8>(list, rng, compare);
    } else {
        speed_sort_in::<T, SORT_CAPACITY>(list, rng, compare);
    }
}

/// [`speed_sort`] of at most `N` elements.
#[inline(always)]
fn speed_sort_in<T, const N: usize>(list: &mut [T], rng: &mut BattleRng, compare: impl Fn(&T, &T) -> Ordering) {
    let len = list.len();
    // Indices of the best elements left, in list order: `next[..n]`.
    let mut next = [0u8; N];
    let mut sorted = 0;
    while sorted + 1 < len {
        next[0] = sorted as u8;
        let mut n = 1;
        for i in sorted + 1..len {
            match compare(&list[next[0] as usize], &list[i]) {
                Ordering::Less => {}
                Ordering::Greater => {
                    next[0] = i as u8;
                    n = 1;
                }
                Ordering::Equal => {
                    next[n] = i as u8;
                    n += 1;
                }
            }
        }
        for (k, &index) in next[..n].iter().enumerate() {
            if index as usize != sorted + k {
                list.swap(sorted + k, index as usize);
            }
        }
        if n > 1 {
            rng.shuffle(&mut list[sorted..sorted + n]);
        }
        sorted += n;
    }
}

/// The longest list [`speed_sort_by_key`] sorts.
pub(crate) const KEYED: usize = 16;

/// [`speed_sort`] of at most [`KEYED`] elements by `key`, which orders them
/// as the comparison does (equal keys exactly when `Equal`): the same swaps
/// and draws. Which of two elements comes first is hard to predict, so no
/// comparison is a branch; only how many are tied is.
#[inline(always)]
pub(crate) fn speed_sort_by_key<T, K: Copy + Ord + Default>(
    list: &mut [T],
    rng: &mut BattleRng,
    key: impl Fn(&T) -> K,
) {
    let len = list.len().min(KEYED);
    let mut keys = [K::default(); KEYED];
    for (k, x) in keys.iter_mut().zip(list.iter()) {
        *k = key(x);
    }
    let mut sorted = 0;
    while sorted + 1 < len {
        let mut best = keys[sorted];
        for &k in &keys[sorted + 1..len] {
            best = if k < best { k } else { best };
        }
        // The elements with the best key, in list order.
        let mut ties = 0u32;
        for (i, &k) in keys[sorted..len].iter().enumerate() {
            ties |= u32::from(k == best) << i;
        }
        let start = sorted;
        while ties != 0 {
            let i = start + ties.trailing_zeros() as usize;
            ties &= ties - 1;
            // (Often with itself: cheaper than a branch.)
            list.swap(sorted, i);
            keys.swap(sorted, i);
            sorted += 1;
        }
        if sorted - start > 1 {
            rng.shuffle(&mut list[start..sorted]);
        }
    }
}

/// [`speed_sort`] of Pokémon by stored speed, fastest first
/// (`speedSort(pokemon)`, whose comparison is `b.speed - a.speed`): `list`
/// holds each Pokémon's position and speed, at most four. The same
/// selection sort as [`speed_sort_in`] with `compare(a, b)` being
/// `b.1.cmp(&a.1)`, written out for the speeds: the same comparisons, swaps
/// and draws. Two Pokémon (singles' `eachEvent`) are sorted inline: the
/// slower first is swapped, a tie shuffled.
#[inline(always)]
pub(crate) fn speed_sort_by_speed(list: &mut [(Position, i32)], rng: &mut BattleRng) {
    match list {
        [] | [_] => {}
        [a, b] => {
            if b.1 > a.1 {
                core::mem::swap(a, b);
            } else if b.1 == a.1 {
                rng.shuffle(list);
            }
        }
        _ => speed_sort_by_speed_long(list, rng),
    }
}

/// The draws of [`speed_sort_by_speed`] on `list`, for a caller that
/// never reads the order (an `eachEvent` that runs no handler): the
/// selection sort shuffles each group of equal speeds, fastest group
/// first, and a shuffle's draws (`random(m)`, `random(m - 1)`, ...,
/// `random(2)` for a group of `m`) depend only on the group's size.
/// Distinct speeds draw nothing.
#[inline(always)]
pub(crate) fn speed_sort_by_speed_draws(list: &[(Position, i32)], rng: &mut BattleRng) {
    match list {
        [] | [_] => {}
        [a, b] => {
            if a.1 == b.1 {
                rng.shuffle(&mut [(); 2]);
            }
        }
        // Three or four: distinct speeds (the usual case) draw nothing.
        [a, b, c] => {
            if a.1 == b.1 || a.1 == c.1 || b.1 == c.1 {
                speed_sort_by_speed_draws_long(list, rng)
            }
        }
        [a, b, c, d] => {
            if a.1 == b.1 || a.1 == c.1 || a.1 == d.1 || b.1 == c.1 || b.1 == d.1 || c.1 == d.1 {
                speed_sort_by_speed_draws_long(list, rng)
            }
        }
        _ => speed_sort_by_speed_draws_long(list, rng),
    }
}

/// [`speed_sort_by_speed_draws`] of three or four Pokémon. Their groups
/// of equal speeds follow from the number of equal pairs: none, one pair
/// (one group of two), two pairs (two groups of two: four Pokémon), three
/// (a group of three) or six (all four). With at most one group, or two
/// of the same size, the groups' order doesn't change the draws.
#[inline(never)]
fn speed_sort_by_speed_draws_long(list: &[(Position, i32)], rng: &mut BattleRng) {
    let len = list.len();
    assert!((3..=4).contains(&len), "speed_sort_by_speed_draws: {len} Pokémon");
    #[cfg(debug_assertions)]
    let mut check_rng = rng.clone();
    let eq = |a: &(Position, i32), b: &(Position, i32)| u32::from(a.1 == b.1);
    let pairs = match list {
        [a, b, c] => eq(a, b) + eq(a, c) + eq(b, c),
        [a, b, c, d] => eq(a, b) + eq(a, c) + eq(a, d) + eq(b, c) + eq(b, d) + eq(c, d),
        _ => unreachable!("checked above"),
    };
    draw_ties(pairs, rng);
    #[cfg(debug_assertions)]
    {
        let mut copy = [(Position::default(), 0); 4];
        copy[..len].copy_from_slice(list);
        speed_sort(&mut copy[..len], &mut check_rng, |a, b| b.1.cmp(&a.1));
        debug_assert!(check_rng == *rng, "speed_sort_by_speed_draws draws as speed_sort");
    }
}

/// The draws of a speed sort of up to four Pokémon, `pairs` pairs of which
/// have equal speeds ([`speed_sort_by_speed_draws_long`]).
#[inline]
pub(crate) fn draw_ties(pairs: u32, rng: &mut BattleRng) {
    match pairs {
        0 => {}
        1 => rng.shuffle(&mut [(); 2]),
        2 => {
            rng.shuffle(&mut [(); 2]);
            rng.shuffle(&mut [(); 2]);
        }
        3 => rng.shuffle(&mut [(); 3]),
        _ => rng.shuffle(&mut [(); 4]),
    }
}

/// [`speed_sort_by_speed`] of three or four Pokémon.
#[inline(never)]
fn speed_sort_by_speed_long(list: &mut [(Position, i32)], rng: &mut BattleRng) {
    let len = list.len();
    assert!(len <= 4, "speed_sort_by_speed: {len} Pokémon");
    #[cfg(debug_assertions)]
    let (mut check, mut check_rng) = {
        let mut copy = [(Position::default(), 0); 4];
        copy[..len].copy_from_slice(list);
        (copy, rng.clone())
    };
    // Distinct speeds (the usual case) have one order fastest first, and
    // the selection sort draws nothing for them (every group is one
    // Pokémon): each Pokémon goes to its rank, the number of faster ones.
    // With two equal speeds the list goes to the selection sort untouched.
    let distinct = match list {
        [a, b, c] => sort_distinct_speeds([a, b, c]),
        [a, b, c, d] => sort_distinct_speeds([a, b, c, d]),
        _ => false,
    };
    if !distinct {
        speed_sort_by_speed_ties(list, rng);
    }
    #[cfg(debug_assertions)]
    {
        speed_sort(&mut check[..len], &mut check_rng, |a, b| b.1.cmp(&a.1));
        debug_assert_eq!(&check[..len], &*list, "speed_sort_by_speed sorts as speed_sort");
        debug_assert!(check_rng == *rng, "speed_sort_by_speed draws as speed_sort");
    }
}

/// Puts `N` Pokémon of distinct speeds in order, fastest first: each at its
/// rank (the number of faster ones), without branching on the speeds.
/// Returns `false`, the list untouched, when two speeds are equal.
#[inline(always)]
fn sort_distinct_speeds<const N: usize>(list: [&mut (Position, i32); N]) -> bool {
    let speeds: [i32; N] = core::array::from_fn(|i| list[i].1);
    let mut rank = [0usize; N];
    let mut tie = false;
    for i in 0..N {
        for j in i + 1..N {
            let (a, b) = (speeds[i], speeds[j]);
            tie |= a == b;
            rank[i] += usize::from(b > a);
            rank[j] += usize::from(a > b);
        }
    }
    if tie {
        return false;
    }
    let mut sorted = [(Position::default(), 0); N];
    for (entry, &r) in list.iter().zip(&rank) {
        // A rank is at most `N - 1`.
        sorted[r.min(N - 1)] = **entry;
    }
    for (entry, s) in list.into_iter().zip(sorted) {
        *entry = s;
    }
    true
}

/// [`speed_sort_by_speed_long`] with two equal speeds: the selection sort.
fn speed_sort_by_speed_ties(list: &mut [(Position, i32)], rng: &mut BattleRng) {
    let len = list.len();
    let mut sorted = 0;
    while sorted + 1 < len {
        // The fastest left and those tied with it, in list order.
        let mut next = [0u8; 4];
        next[0] = sorted as u8;
        let mut best = list[sorted].1;
        let mut n = 1;
        for (i, &(_, speed)) in list.iter().enumerate().skip(sorted + 1) {
            if speed > best {
                best = speed;
                next[0] = i as u8;
                n = 1;
            } else if speed == best {
                next[n] = i as u8;
                n += 1;
            }
        }
        for (k, &index) in next[..n].iter().enumerate() {
            if index as usize != sorted + k {
                list.swap(sorted + k, index as usize);
            }
        }
        if n > 1 {
            rng.shuffle(&mut list[sorted..sorted + n]);
        }
        sorted += n;
    }
}

/// Showdown's `resolveAction`: fills in order, expands a gimmick into its
/// own action (unless `mid_turn`), resolves a move's target location
/// (`getRandomTarget` when none was chosen) and computes priority and speed.
/// The actions in queue order: the extra ones, then `action`.
pub(crate) fn resolve_action(battle: &mut Battle, mut action: Action, mid_turn: bool) -> Resolved {
    let mut extra = None;
    let speed = resolve_action_parts(battle, &mut action, mid_turn, &mut extra);
    let mut actions = extra.unwrap_or_default();
    actions.push((action, speed));
    actions
}

/// [`resolve_action`] in parts: resolves `action` in place and returns its
/// priority and speed, which are not set in it yet. The extra actions that
/// go before it (in queue order) are left in `extra`, which is only made
/// when there are some (most actions have none).
fn resolve_action_parts(
    battle: &mut Battle,
    action: &mut Action,
    mid_turn: bool,
    extra: &mut Option<Resolved>,
) -> ActionSpeed {
    // Showdown `unshift`s each extra action (with its own extra ones), so
    // the last one resolved comes first.
    let unshift = |extra: &mut Option<Resolved>, resolved: Resolved| {
        let actions = extra.get_or_insert_default();
        for &a in resolved.iter().rev() {
            actions.insert(0, a);
        }
    };
    // `if (!action.order)`: an action that brings its own order keeps it.
    if action.order == 0 {
        action.order = action.kind.order();
    }
    if !mid_turn {
        // `beforeTurnMove` is resolved first.
        if let Some(before) = multiturn::before_turn_action(action) {
            unshift(extra, resolve_action(battle, before, mid_turn));
        }
        // `megaEvo` (Sky Drop, which would stop it, is not in Gen 9).
        if let ActionKind::Move { gimmick: Some(Gimmick::MegaEvolve), .. } = action.kind {
            let mega = Action::new(ActionKind::MegaEvo, action.mon);
            unshift(extra, resolve_action(battle, mega, mid_turn));
        }
        if let ActionKind::Move { gimmick: Some(Gimmick::Terastallize), .. } = action.kind {
            let mon = action.mon.and_then(|m| mon_state(battle, m));
            if mon.is_some_and(|m| !m.terastallized) {
                let tera = Action::new(ActionKind::Terastallize, action.mon);
                unshift(extra, resolve_action(battle, tera, mid_turn));
            }
        }
        // `priorityChargeMove`, resolved (and unshifted) last.
        if let Some(charge) = multiturn::priority_charge_action(action) {
            unshift(extra, resolve_action(battle, charge, mid_turn));
        }
        // `runEvent('FractionalPriority', pokemon, null, move, 0)` (Quick
        // Claw's roll, Custap Berry, Lagging Tail, ...), in tenths.
        if let (ActionKind::Move { move_id, .. }, Some(mon)) = (action.kind, action.mon) {
            let known = move_id.index() < battle.format.dex.moves.len();
            if let Some(user) = position_of_mon(battle, mon) {
                let event = pikapro_data::Event::FractionalPriority;
                let relay = super::events::Relay::Num(0);
                let result = if known {
                    let data = battle.format.dex.move_(move_id);
                    super::events::move_event(battle, event, user, None, move_id, data, relay)
                } else {
                    // `recharge` is not in the dex: Showdown's move has no
                    // data (no category), but the event still runs (Quick
                    // Claw rolls).
                    let target = super::events::Target::Pokemon(user);
                    let effect = super::events::Effect::None;
                    let mut ev = super::events::EventCtx::new(event, target, None, effect, relay);
                    super::events::run_event(battle, &mut ev, None)
                };
                if let super::events::Relay::Num(n) = result {
                    action.fractional_priority = n.clamp(-10, 10) as i8;
                }
            }
        }
        if let (ActionKind::Switch { .. } | ActionKind::InstaSwitch { .. }, Some(mon)) = (action.kind, action.mon) {
            // The outgoing Pokémon's `switchFlag` is consumed; a move's flag
            // becomes the switch's `sourceEffect`.
            let flag = switching::take_switch_flag(battle, mon);
            if let ActionKind::InstaSwitch { from, .. } = &mut action.kind {
                *from = flag;
            }
        }
    }
    // The extra actions of Counter, Focus Punch, ... carry
    // the move and resolve a target the same way.
    multiturn::resolve_target_loc(battle, action);
    // Champions (`BattleQueue.resolveAction`): a non-Ghost's Curse
    // targets its user (`action.move.target = 'self'`), so the random
    // target it is given is the user (no draw), which becomes its
    // `originalTarget` ([`targets_self`]).
    let mut target_type = None;
    if battle.format.mechanics == Mechanics::Champions
        && let (ActionKind::Move { move_id: pikapro_data::gen9::moves::CURSE, .. }, Some(mon)) =
            (action.kind, action.mon)
        && let Some(user) = position_of_mon(battle, mon)
        && !battle.state.at(user).is_some_and(|m| super::manipulation::has_type(&m, pikapro_data::Type::Ghost))
    {
        target_type = Some(MoveTarget::User);
    }
    if let (ActionKind::Move { slot, move_id, target_loc: 0, gimmick }, Some(mon)) = (action.kind, action.mon)
        && let Some(user) = position_of_mon(battle, mon)
    {
        let target_type = target_type.unwrap_or_else(|| volatiles::queued_move(battle, move_id).1);
        let target = targeting::get_random_target(battle, user, target_type);
        if let Some(t) = target {
            let target_loc = targeting::loc_of(user, t);
            action.kind = ActionKind::Move { slot, move_id, target_loc, gimmick };
        }
    }
    // `action.originalTarget = pokemon.getAtLoc(targetLoc)`.
    order::set_original_target(battle, action);
    get_action_speed(battle, action)
}

/// The priority and target type of the move action's `ActiveMove`
/// ([`volatiles::queued_move`], with Champions' Curse aimed at its user:
/// [`targets_self`]).
pub(crate) fn action_move(battle: &Battle, action: &Action) -> (i8, MoveTarget) {
    let ActionKind::Move { move_id, .. } = action.kind else { return (0, MoveTarget::Normal) };
    let (priority, target) = volatiles::queued_move(battle, move_id);
    (
        priority,
        if targets_self(battle, move_id, action.mon, action.original_target) { MoveTarget::User } else { target },
    )
}

/// Whether a queued move's `ActiveMove` targets its user
/// (`action.move.target = 'self'`): Champions' `resolveAction` does this to
/// a non-Ghost's Curse, and only that Curse has the user as its
/// `originalTarget` (a Ghost's can't aim at itself).
pub(crate) fn targets_self(battle: &Battle, move_id: MoveId, mon: Option<MonRef>, original: Option<MonRef>) -> bool {
    move_id == pikapro_data::gen9::moves::CURSE
        && battle.format.mechanics == Mechanics::Champions
        && mon.is_some()
        && original == mon
}

/// Showdown's `getActionSpeed`: a move's priority (after resolving its
/// target, which can draw) and the acting Pokémon's current action speed.
///
/// A Pokémon whose slot is in `Battle::fresh_speeds` takes the speed it
/// stored: computing it again gives the same speed and draws nothing.
pub(crate) fn get_action_speed(battle: &mut Battle, action: &Action) -> ActionSpeed {
    let quiet = super::events::filtered(battle, pikapro_data::Event::ModifyPriority);
    action_speed(battle, action, quiet, order::standing)
}

/// Gen 8+'s refresh of the queue before a move, `update_speed` having just
/// returned `fresh`: every action gets its priority and speed again, and
/// the queue is sorted.
///
/// Most moves change nothing of that. While every action is marked as known
/// ([`mark`]) and its Pokémon has the speed the action has, all that is left
/// of it is to draw the targets that it would draw, and to sort actions
/// that tie. Debug builds refresh a copy in full and compare.
pub(crate) fn refresh(battle: &mut Battle, fresh: u8) {
    let [a, b] = SideId::BOTH.map(|side| &battle.state.side(side).team);
    let speeds = [a.stored(0).speed, a.stored(1).speed, b.stored(0).speed, b.stored(1).speed];
    let (mut all, mut any, mut same) = (mark::KNOWN, 0, true);
    for action in battle.queue.as_slice() {
        let mark = action.mark;
        let slot = mark >> mark::SLOT & 3;
        let speed = (action.speed == speeds[slot as usize]) & (fresh >> slot & 1 != 0);
        same &= (mark & mark::MON == 0) | speed;
        all &= mark;
        any |= mark;
    }
    // (With a Pokémon revived in its slot or a stale switch, a slot may
    // not hold the Pokémon it should.)
    let known = (all != 0)
        & super::events::filtered(battle, pikapro_data::Event::ModifyPriority)
        & !battle.order.revived_in_slot
        & (battle.order.stale_slots == 0);
    if !(known & same) || any & mark::GLIDE != 0 && !glides_as_before(battle) {
        refresh_all(battle, fresh);
        return;
    }
    #[cfg(debug_assertions)]
    let expected = {
        let mut copy = battle.clone();
        refresh_all(&mut copy, fresh);
        copy
    };
    if any & mark::DRAWS != 0 {
        draw_targets(battle);
    }
    if !battle.queue.strict {
        sort(battle);
    }
    #[cfg(debug_assertions)]
    assert!(
        expected.queue == battle.queue && expected.state == battle.state && expected.rng == battle.rng,
        "a refresh that would change nothing is skipped"
    );
}

/// [`refresh`], in full.
fn refresh_all(battle: &mut Battle, fresh: u8) {
    // Speed and priority handlers only compute: one set of event masks
    // serves them all.
    let any = Position::new(SideId::P1, 0);
    super::events::with_cached_masks(battle, super::events::Target::Pokemon(any), None, |battle| {
        // Nothing changes the state in here: each queued action of a
        // Pokémon whose speed `update_speed` computed without sorting
        // handlers takes the speed it stored.
        super::with_fresh_speeds(battle, fresh, refresh_speeds);
    });
    sort(battle);
}

/// Whether every queued Grassy Glide, all marked as known, still has its
/// priority.
fn glides_as_before(battle: &Battle) -> bool {
    battle.queue.as_slice().iter().filter(|a| a.mark & mark::GLIDE != 0).all(|action| {
        let slot = action.mark >> mark::SLOT & 3;
        let user = Position::new(SideId::BOTH[slot as usize >> 1], slot as u8 & 1);
        let glide = pikapro_data::gen9::moves::GRASSY_GLIDE;
        action.priority == action_move(battle, action).0 + super::power::modify_priority(battle, user, glide)
    })
}

/// The draws of a refresh of the queue, whose actions are all marked as
/// known.
fn draw_targets(battle: &mut Battle) {
    let standing = SideId::BOTH.map(|side| order::standing(battle, side));
    for i in 0..battle.queue.as_slice().len() {
        let mark = battle.queue.as_slice()[i].mark;
        // The foes' side: the side bit of the Pokémon's slot, flipped.
        let foes = standing[(!mark >> (mark::SLOT + 1) & 1) as usize];
        battle.rng.skip_if(mark >> (foes & 3) & 1 != 0, foes.count_ones());
    }
}

/// [`get_action_speed`] of every queued action, stored in each. Nothing in
/// here changes what stands on the field or which events have handlers: both
/// are worked out once.
fn refresh_speeds(battle: &mut Battle) {
    let quiet = super::events::filtered(battle, pikapro_data::Event::ModifyPriority);
    let standing = SideId::BOTH.map(|side| order::standing(battle, side));
    for i in 0..battle.queue.as_slice().len() {
        let queued = battle.queue.as_slice()[i];
        if queued.mon.is_some() {
            let speed = action_speed(battle, &queued, quiet, |_, side| standing[side.index()]);
            battle.queue.as_mut_slice()[i].set_speed(speed);
        }
    }
}

/// [`get_action_speed`]. `quiet`: nothing handles `ModifyPriority`;
/// `standing`: [`order::standing`].
#[inline(always)]
fn action_speed(
    battle: &mut Battle,
    action: &Action,
    quiet: bool,
    standing: impl Fn(&Battle, SideId) -> u32,
) -> ActionSpeed {
    let pos = action.mon.and_then(|m| position_of_mon(battle, m));
    let mut priority = action.priority;
    let mut mark = match (action.mon, pos) {
        (None, _) => mark::KNOWN,
        (Some(_), Some(pos)) => mark::KNOWN | mark::MON | (pos.side.index() as u16 * 2 + pos.slot as u16) << mark::SLOT,
        (Some(_), None) => 0,
    };
    if let (ActionKind::Move { move_id, target_loc, .. }, Some(_)) = (action.kind, action.mon) {
        let target_type;
        (priority, target_type) = action_move(battle, action);
        if let Some(user) = pos {
            // The move's own `onModifyPriority` (Grassy Glide), then
            // `runEvent('ModifyPriority', pokemon, target, move, priority)`
            // (Prankster, Gale Wings, Triage), the target's only reader.
            let event = pikapro_data::Event::ModifyPriority;
            if quiet {
                let foes = standing(battle, user.side.foe());
                mark = match order::draw_target(battle, foes, user, move_id, target_type, target_loc) {
                    Some(draws) => {
                        let glide = move_id == pikapro_data::gen9::moves::GRASSY_GLIDE;
                        mark | draws as u16 | if glide { mark::GLIDE } else { 0 }
                    }
                    None => 0,
                };
                priority += super::power::modify_priority(battle, user, move_id);
            } else {
                mark = 0;
                let target = order::get_target(battle, user, move_id, target_type, target_loc, None);
                priority += super::power::modify_priority(battle, user, move_id);
                if move_id.index() < battle.format.dex.moves.len() {
                    // The dex's data (`&'static`: no copy).
                    let data = battle.format.dex.move_(move_id);
                    let relay = super::events::Relay::Num(priority as i32);
                    if let super::events::Relay::Num(n) =
                        super::events::move_event(battle, event, user, target, move_id, data, relay)
                    {
                        priority = n as i8;
                    }
                }
            }
        }
    }
    let speed = match action.mon {
        Some(m) => match pos {
            Some(pos) if battle.fresh_speeds & (1 << (pos.side.index() * 2 + pos.slot as usize)) != 0 => {
                let stored = battle.state.side(pos.side).team[pos.slot as usize].speed;
                // The speed handlers only compute: computing it again (in
                // tests) must give the same speed, sorting and drawing
                // nothing.
                #[cfg(debug_assertions)]
                {
                    let (rng, sorts) = (battle.rng.clone(), battle.handler_sorts);
                    let again = mon_action_speed(battle, m);
                    assert!(
                        again == stored && battle.handler_sorts == sorts && battle.rng == rng,
                        "a fresh speed differs from its recomputation"
                    );
                }
                stored
            }
            _ => mon_action_speed(battle, m),
        },
        None => 1,
    };
    ActionSpeed { priority, speed, mark }
}

/// Showdown's `addChoice`: resolve and append.
pub(crate) fn add_choice(battle: &mut Battle, mut action: Action) {
    let mut extra = None;
    let speed = resolve_action_parts(battle, &mut action, false, &mut extra);
    for (a, speed) in extra.iter().flat_map(|e| e.iter()) {
        battle.queue.push_with(a, *speed);
    }
    battle.queue.push_with(&action, speed);
}

/// Showdown's `insertChoice`: resolve and insert where the action would
/// have been sorted, without re-sorting the rest. Among tied actions the
/// position is random (a draw).
pub(crate) fn insert_choice(battle: &mut Battle, mut action: Action, mid_turn: bool) {
    let fresh = match action.mon {
        Some(mon) => update_speed_of(battle, mon),
        None => 0,
    };
    let mut extra = None;
    let speed = super::with_fresh_speeds(battle, fresh, |battle| {
        resolve_action_parts(battle, &mut action, mid_turn, &mut extra)
    });
    // The first of the actions in queue order.
    let (head, head_speed) = match extra.as_ref().and_then(|e| e.first()) {
        Some((a, speed)) => (a, *speed),
        None => (&action, speed),
    };
    let head = head.sort_key_with(head_speed);
    let mut first = None;
    let mut last = None;
    for (i, current) in battle.queue.as_slice().iter().enumerate() {
        let compared = head.cmp(&current.sort_key());
        if compared != Ordering::Greater && first.is_none() {
            first = Some(i);
        }
        if compared == Ordering::Less {
            last = Some(i);
            break;
        }
    }
    let index = match first {
        None => battle.queue.as_slice().len(),
        Some(first) => {
            let last = last.unwrap_or(battle.queue.as_slice().len());
            if first == last { first } else { battle.rng.random_range(first as u32, last as u32 + 1) as usize }
        }
    };
    let mut index = index;
    let tie = extra.is_some() || first.is_some_and(|first| last != Some(first));
    for (a, speed) in extra.iter().flat_map(|e| e.iter()) {
        battle.queue.insert_with(index, a, *speed, tie);
        index += 1;
    }
    battle.queue.insert_with(index, &action, speed, tie);
}

/// Showdown's `queue.sort()`: [`speed_sort`] by [`Action::compare`].
///
/// Up to eight actions (a turn's queue) are sorted by [`Action::sort_key`],
/// a number that compares as they do, with the same result and the same
/// draws:
/// - already in order: only tied actions are shuffled, among themselves;
/// - no ties: there is one order and nothing to draw. Each action goes to
///   the place that is the number of those before it (no branch on which
///   comes first, which the CPU guesses badly);
/// - otherwise: [`speed_sort_by_key`].
///
/// Debug builds check the result against [`speed_sort`].
pub(crate) fn sort(battle: &mut Battle) {
    let list = battle.queue.as_mut_slice();
    let len = list.len();
    if !(2..=8).contains(&len) {
        speed_sort(list, &mut battle.rng, Action::compare);
        battle.queue.strict = len < 2;
        return;
    }
    #[cfg(debug_assertions)]
    let (check, check_rng) = {
        let mut copy = [Action::default(); 8];
        copy[..len].copy_from_slice(list);
        let mut rng = battle.rng.clone();
        speed_sort(&mut copy[..len], &mut rng, Action::compare);
        (copy, rng)
    };
    let mut keys = [0u64; 8];
    let mut rank = [0u8; 8];
    // Already in order (as most often when the actions left only had their
    // speeds refreshed): nothing moves, but for the ties, which are
    // shuffled among themselves.
    let (mut ordered, mut strict) = (true, true);
    for i in 0..len {
        keys[i] = list[i].sort_key();
        let last = keys[i.saturating_sub(1)];
        ordered &= last <= keys[i];
        strict &= (i == 0) | (last != keys[i]);
    }
    if ordered {
        let mut start = 0;
        while !strict && start < len {
            let mut end = start + 1;
            while end < len && keys[end] == keys[start] {
                end += 1;
            }
            if end - start > 1 {
                battle.rng.shuffle(&mut list[start..end]);
            }
            start = end;
        }
        #[cfg(debug_assertions)]
        assert!(check[..len] == *list && check_rng == battle.rng, "a queue in order is sorted as speed_sort does");
        battle.queue.strict = strict;
        return;
    }
    let mut tie = false;
    for i in 0..len {
        let key = keys[i];
        for j in 0..i {
            let before = u8::from(key < keys[j]);
            tie |= key == keys[j];
            rank[j] += before;
            rank[i] += 1 - before;
        }
    }
    if tie {
        speed_sort_by_key(list, &mut battle.rng, Action::sort_key);
    } else {
        let mut copy = [Action::default(); 8];
        for (to, &a) in copy.iter_mut().zip(list.iter()) {
            *to = a;
        }
        for (a, &rank) in copy[..len].iter().zip(&rank) {
            list[rank as usize & 7] = *a;
        }
    }
    battle.queue.strict = !tie;
    #[cfg(debug_assertions)]
    {
        assert_eq!(&check[..len], battle.queue.as_slice(), "queue::sort sorts as speed_sort");
        assert!(check_rng == battle.rng, "queue::sort draws as speed_sort");
    }
}

fn mon_state(battle: &Battle, mon: MonRef) -> Option<Mon<'_>> {
    let side = battle.state.side(mon.side);
    side.position_of(mon.id).map(|i| side.mon(i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Seed;

    #[test]
    fn speed_sort_orders_and_only_draws_on_ties() {
        let mut rng = BattleRng::new(Seed::Fast(1));
        let mut untouched = rng.clone();
        let mut v = [3, 1, 2];
        speed_sort(&mut v, &mut rng, |a: &i32, b: &i32| b.cmp(a));
        assert_eq!(v, [3, 2, 1]);
        assert_eq!(rng.random(1000), untouched.random(1000), "no ties, no draws");

        let mut ties = [(5, 'a'), (5, 'b'), (1, 'c')];
        speed_sort(&mut ties, &mut rng, |a, b| b.0.cmp(&a.0));
        assert_eq!(ties[2], (1, 'c'));
    }

    /// [`speed_sort_by_speed`] orders and draws exactly as `speed_sort`
    /// by speed, over every list of up to four of four speeds (all
    /// distinct, or with ties).
    #[test]
    fn speed_sort_by_speed_is_speed_sort() {
        for len in 0..=4u32 {
            for code in 0..4u32.pow(len) {
                let mut list = [(Position::default(), 0); 4];
                for (i, entry) in list.iter_mut().enumerate().take(len as usize) {
                    let speed = [i32::MIN, 80, 81, i32::MAX][(code / 4u32.pow(i as u32) % 4) as usize];
                    *entry = (Position::new(SideId::BOTH[i / 2], (i % 2) as u8), speed);
                }
                for seed in 0..20 {
                    let (mut a, mut b) = (BattleRng::new(Seed::Fast(seed)), BattleRng::new(Seed::Fast(seed)));
                    let (mut x, mut y) = (list, list);
                    speed_sort(&mut x[..len as usize], &mut a, |p, q| q.1.cmp(&p.1));
                    let mut c = BattleRng::new(Seed::Fast(seed));
                    speed_sort_by_speed(&mut y[..len as usize], &mut b);
                    speed_sort_by_speed_draws(&list[..len as usize], &mut c);
                    assert_eq!(x, y);
                    let next = a.random(1 << 16);
                    assert_eq!(next, b.random(1 << 16), "the same draws");
                    assert_eq!(next, c.random(1 << 16), "the same draws without the order");
                }
            }
        }
    }

    /// [`Action::sort_key`] orders every pair of actions as
    /// [`Action::compare`] does, ties included, at the ends of each field.
    #[test]
    fn action_sort_key_orders_as_compare() {
        let orders = [0u16, 1, 103, 200, 300, u16::MAX];
        let priorities = [i8::MIN, -7, -1, 0, 1, 5, i8::MAX];
        let fractions = [i8::MIN, -1, 0, 1, i8::MAX];
        let speeds = [i32::MIN, -1, 0, 1, 80, 81, i32::MAX];
        let mut actions = Vec::new();
        for &order in &orders {
            for &priority in &priorities {
                for &fractional_priority in &fractions {
                    for &speed in &speeds {
                        actions.push(Action { order, priority, fractional_priority, speed, ..Action::default() });
                    }
                }
            }
        }
        for a in &actions {
            for b in &actions {
                assert_eq!(a.sort_key().cmp(&b.sort_key()), a.compare(b), "{a:?} vs {b:?}");
            }
        }
    }

    /// Color Change re-aims its holder's queued Curse at the ally
    /// (`curse.target`), which draws no target: the refreshes after it must
    /// see that. (In debug builds a refresh skipped wrongly panics.)
    #[test]
    fn a_curse_color_change_re_aims_is_refreshed() {
        use pikapro_data::gen9::{abilities as a, moves as m, species as s};

        use crate::{BattleOptions, Choice, Format, PokemonSet, SlotAction, Target, Team};

        let mut re_aimed = 0;
        for seed in 0..20 {
            // The foe's lead hits the holder first (Color Change: Water);
            // the holder's partner knocks that foe out before the Curse.
            let holder = PokemonSet::new(s::SNORLAX).with_ability(a::COLOR_CHANGE).with_moves(&[m::CURSE]);
            let partner = PokemonSet::new(s::GARCHOMP).with_moves(&[m::EARTH_POWER]);
            let lead = PokemonSet::new(s::PIKACHU).with_level(80).with_moves(&[m::AQUA_JET]);
            let other = PokemonSet::new(s::SHUCKLE).with_moves(&[m::SPLASH]);
            let teams = [Team::new(vec![partner, holder]), Team::new(vec![lead, other])];
            let mut format = Format::gen9_doubles();
            format.team_preview = crate::TeamPreview::None;
            let mut b = Battle::new(format, teams, BattleOptions::new(crate::Seed::fast(seed))).unwrap();
            let use_move = |target| SlotAction::Move { index: 0, target, gimmick: None };
            b.submit(SideId::P1, Choice::Actions([use_move(Some(Target::Foe(0))), use_move(None)])).unwrap();
            b.submit(SideId::P2, Choice::Actions([use_move(Some(Target::Foe(1))), use_move(None)])).unwrap();
            let changed =
                b.events().iter().any(|e| matches!(e, crate::BattleEvent::StartFrom { what: "typechange", .. }));
            re_aimed += u32::from(changed && b.state().side(SideId::P2).team[0].is_fainted());
        }
        assert!(re_aimed >= 15, "{re_aimed}");
    }

    #[test]
    fn queue_shift_insert_retain_and_compaction() {
        let action = |speed| Action { speed, ..Action::default() };
        let speeds = |q: &Queue| q.as_slice().iter().map(|a| a.speed).collect::<Vec<_>>();
        let mut q = Queue::default();
        for s in 0..4 {
            q.push(action(s));
        }
        assert_eq!(q.shift().map(|a| a.speed), Some(0));
        assert_eq!(speeds(&q), [1, 2, 3]);
        q.insert(1, action(9));
        assert_eq!(speeds(&q), [1, 9, 2, 3]);
        q.retain(|a| a.speed != 2);
        assert_eq!(speeds(&q), [1, 9, 3]);
        // Filling past capacity reclaims the shifted prefix.
        while q.shift().is_some() {}
        assert!(q.is_empty());
        for round in 0..3 {
            for s in 0..QUEUE_CAPACITY as i32 - 1 {
                q.push(action(s));
            }
            q.shift();
            q.push(action(-1));
            q.push(action(-2));
            assert_eq!(q.as_slice().len(), QUEUE_CAPACITY, "round {round}");
            q.clear();
        }
    }

    #[test]
    fn action_order_follows_showdown() {
        let order = |k: ActionKind| Action { order: k.order(), ..Action::new(k, None) };
        let switch = order(ActionKind::Switch { target: MonRef::default() });
        let tera = order(ActionKind::Terastallize);
        assert_eq!(switch.compare(&tera), Ordering::Less);
        let fast = Action { speed: 200, ..tera };
        assert_eq!(fast.compare(&tera), Ordering::Less);
        let high_priority = Action { priority: 1, order: 200, ..Action::default() };
        let quick = Action { speed: 999, order: 200, ..Action::default() };
        assert_eq!(high_priority.compare(&quick), Ordering::Less);
    }
}

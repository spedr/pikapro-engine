//! Legal action generation and choice validation.
//!
//! [`LegalActions`] lists, per active slot, every [`SlotAction`] that is legal
//! *on its own*. A few rules couple the slots of a side (no two switches to
//! the same Pokémon, each gimmick once per turn, forced switches must be filled);
//! [`LegalActions::is_legal`] checks those, and [`LegalActions::sample`] /
//! [`LegalActions::joint`] only produce jointly legal choices.

use pikapro_data::MoveTarget;

use crate::battle::Battle;
use crate::choice::{Choice, ChoiceError, SlotAction, Target, TeamOrder};
use crate::format::{Gimmick, Gimmicks};
use crate::request::Request;
use crate::resolve;
use crate::rng::BattleRng;
use crate::state::{MAX_ACTIVE, MAX_MOVES, MAX_TEAM, Position, SideId, SideState, SlotCondition, Volatiles};

/// Upper bound on per-slot actions, exact. In doubles a Pokémon that can
/// both Terastallize and Mega Evolve (Power Construct Zygarde holding
/// Zygardite, as Zygarde-Complete) lists 4 moves x 3 targets (two foes and
/// the ally) x 3 (plain, Tera, Mega) + 4 switches = 40; singles needs
/// 4 x 3 + 5. For a caller's own fixed-size buffers.
pub const MAX_SLOT_ACTIONS: usize = 40;

/// The gimmicks a move can be listed with, in the lists' order.
const GIMMICKS: [Option<Gimmick>; 3] = [None, Some(Gimmick::Terastallize), Some(Gimmick::MegaEvolve)];
/// The targets a move can be listed with: none, the two foes, the slot's
/// partner, the user.
const TARGETS: usize = 5;
/// The places of one move slot's actions.
const PER_MOVE: usize = TARGETS * GIMMICKS.len();

/// One slot's legal actions ([`LegalActions::slot`]): a set of
/// [`SlotAction`]s with an order (the one [`LegalActions::sample`] and
/// [`LegalActions::joint`] draw and list them in): the moves by move slot,
/// each at each target (none; the foes, left to right; the partner; the
/// user) plain, then with each gimmick (Terastallization, Mega Evolution);
/// then the switches by team position; then [`SlotAction::Pass`].
///
/// A bit per action, not a list: it is worked out, looked up and copied
/// (with every [`Battle`]) much more often than it is read through.
#[derive(Clone, Copy, Default)]
pub struct SlotActions {
    /// Bit `p` for the move action at place `p` ([`SlotActions::move_at`]).
    moves: u64,
    /// Bit `i` for a switch to team position `i`, bit [`MAX_TEAM`] for the
    /// pass.
    others: u8,
    /// The active slot they are for.
    slot: u8,
}

impl SlotActions {
    /// The places move actions have in the order: `p < MOVE_PLACES`.
    pub const MOVE_PLACES: usize = MAX_MOVES * PER_MOVE;

    /// An empty set for active slot `slot` (0 or 1). The slot says which of
    /// `Target::Ally(0)` and `Target::Ally(1)` is the partner and which the
    /// user, which have different places in the order.
    pub const fn new(slot: usize) -> SlotActions {
        SlotActions { moves: 0, others: 0, slot: (slot != 0) as u8 }
    }

    /// The move action at place `p` of slot `slot`'s order, listed or not
    /// (`None` from [`SlotActions::MOVE_PLACES`] on).
    pub const fn move_at(slot: usize, p: usize) -> Option<SlotAction> {
        if p >= SlotActions::MOVE_PLACES {
            return None;
        }
        let partner = (slot == 0) as u8;
        let target = match p % PER_MOVE / GIMMICKS.len() {
            0 => None,
            1 => Some(Target::Foe(0)),
            2 => Some(Target::Foe(1)),
            3 => Some(Target::Ally(partner)),
            _ => Some(Target::Ally(1 - partner)),
        };
        Some(SlotAction::Move { index: (p / PER_MOVE) as u8, target, gimmick: GIMMICKS[p % GIMMICKS.len()] })
    }

    /// The places of the listed moves, a bit each ([`SlotActions::move_at`]).
    pub const fn move_places(&self) -> u64 {
        self.moves
    }

    /// The team positions of the listed switches, a bit each.
    pub const fn switches(&self) -> u8 {
        self.others & !PASS
    }

    /// Whether [`SlotAction::Pass`] is listed.
    pub const fn passes(&self) -> bool {
        self.others & PASS != 0
    }

    /// `action`'s bits in `moves` and `others`: 0 and 0 for one no list has
    /// (a fifth move, a third slot, a seventh Pokémon).
    #[inline]
    fn bits(&self, action: &SlotAction) -> (u64, u8) {
        match *action {
            SlotAction::Pass => (0, PASS),
            SlotAction::Switch(i) if (i as usize) < MAX_TEAM => (0, 1 << i),
            SlotAction::Move { index, target, gimmick } if (index as usize) < MAX_MOVES => {
                // The target's number in the order: none 0, the foes 1 and
                // 2, the partner 3, the user 4 (`move_at` is the inverse).
                // (No branch per kind: the CPU guesses badly which it is.)
                let foe = usize::from(matches!(target, Some(Target::Foe(_))));
                let ally = usize::from(matches!(target, Some(Target::Ally(_))));
                let n = match target {
                    None => 0,
                    Some(Target::Foe(n) | Target::Ally(n)) => n,
                };
                if n > 1 {
                    return (0, 0);
                }
                // For an ally, `n` is flipped where slot 1 is the partner.
                let target = foe + 3 * ally + (n as usize ^ (ally & usize::from(self.slot ^ 1)));
                let gimmick = match gimmick {
                    None => 0,
                    Some(Gimmick::Terastallize) => 1,
                    Some(Gimmick::MegaEvolve) => 2,
                };
                (1 << (index as usize * PER_MOVE + target * GIMMICKS.len() + gimmick), 0)
            }
            _ => (0, 0),
        }
    }

    /// Lists `action` too. One no engine list has (a fifth move, a third
    /// slot, a seventh Pokémon) is left out.
    pub fn insert(&mut self, action: SlotAction) {
        let (moves, others) = self.bits(&action);
        self.moves |= moves;
        self.others |= others;
    }

    /// Whether `action` is listed.
    #[inline]
    pub fn contains(&self, action: &SlotAction) -> bool {
        let (moves, others) = self.bits(action);
        self.moves & moves != 0 || self.others & others != 0
    }

    /// How many actions are listed.
    #[inline]
    pub fn len(&self) -> usize {
        (self.moves.count_ones() + self.others.count_ones()) as usize
    }

    /// No action is listed.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.moves == 0 && self.others == 0
    }

    /// The `k`-th listed action.
    pub fn get(&self, k: usize) -> Option<SlotAction> {
        self.iter().nth(k)
    }

    /// The listed actions, in order.
    #[inline]
    pub fn iter(&self) -> SlotActionsIter {
        SlotActionsIter(*self)
    }

    /// The listed actions, in order.
    pub fn to_vec(&self) -> Vec<SlotAction> {
        self.iter().collect()
    }
}

/// [`SlotActions::others`]' bit of the pass.
const PASS: u8 = 1 << MAX_TEAM;

/// [`SlotActions::move_at`] of every place, by slot.
static MOVE_ACTIONS: [[SlotAction; SlotActions::MOVE_PLACES]; MAX_ACTIVE] = {
    let mut table = [[SlotAction::Pass; SlotActions::MOVE_PLACES]; MAX_ACTIVE];
    let mut slot = 0;
    while slot < MAX_ACTIVE {
        let mut p = 0;
        while p < SlotActions::MOVE_PLACES {
            if let Some(a) = SlotActions::move_at(slot, p) {
                table[slot][p] = a;
            }
            p += 1;
        }
        slot += 1;
    }
    table
};

impl core::fmt::Debug for SlotActions {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// The same actions (in the same order, whatever slots they are for).
impl PartialEq for SlotActions {
    fn eq(&self, other: &SlotActions) -> bool {
        self.iter().eq(other.iter())
    }
}

impl Eq for SlotActions {}

/// These actions, in this order.
impl PartialEq<[SlotAction]> for SlotActions {
    fn eq(&self, other: &[SlotAction]) -> bool {
        self.iter().eq(other.iter().copied())
    }
}

impl<const N: usize> PartialEq<[SlotAction; N]> for SlotActions {
    fn eq(&self, other: &[SlotAction; N]) -> bool {
        *self == other[..]
    }
}

impl<const N: usize> PartialEq<&[SlotAction; N]> for SlotActions {
    fn eq(&self, other: &&[SlotAction; N]) -> bool {
        *self == other[..]
    }
}

impl IntoIterator for SlotActions {
    type Item = SlotAction;
    type IntoIter = SlotActionsIter;

    fn into_iter(self) -> SlotActionsIter {
        self.iter()
    }
}

/// [`SlotActions::iter`].
#[derive(Clone, Debug)]
pub struct SlotActionsIter(SlotActions);

impl Iterator for SlotActionsIter {
    type Item = SlotAction;

    #[inline]
    fn next(&mut self) -> Option<SlotAction> {
        let left = &mut self.0;
        if left.moves != 0 {
            let p = left.moves.trailing_zeros() as usize;
            left.moves &= left.moves - 1;
            return MOVE_ACTIONS[left.slot as usize].get(p).copied();
        }
        if left.others != 0 {
            let i = left.others.trailing_zeros() as u8;
            left.others &= left.others - 1;
            return Some(if i as usize == MAX_TEAM { SlotAction::Pass } else { SlotAction::Switch(i) });
        }
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.0.len(), Some(self.0.len()))
    }
}

impl ExactSizeIterator for SlotActionsIter {}

/// The legal actions for one side's current request.
#[derive(Clone, Copy, Debug)]
pub struct LegalActions {
    request: Request,
    slots: [SlotActions; MAX_ACTIVE],
    active: u8,
    team_len: u8,
    /// Switch targets available (for forced-switch coverage).
    bench: u8,
    /// Per slot and move slot, the targets Showdown's `chooseMove`
    /// also takes for a move the lists offer with a target (doubles): any
    /// location `validTargetLoc` allows, occupied or not, and none at all
    /// (`autoChoose`'s `targetLoc` 0, a random target). Bit 0: no target;
    /// bits 1 and 2: foe slots; bits 3 and 4: own slots.
    extra_targets: [[u8; MAX_MOVES]; MAX_ACTIVE],
}

impl Default for LegalActions {
    /// A side that waits.
    fn default() -> LegalActions {
        LegalActions {
            request: Request::default(),
            slots: [SlotActions::new(0), SlotActions::new(1)],
            active: 0,
            team_len: 0,
            bench: 0,
            extra_targets: [[0; MAX_MOVES]; MAX_ACTIVE],
        }
    }
}

/// The [`LegalActions::extra_targets`] bit of a target; 0 (never
/// accepted) for a slot beyond the second.
fn target_bit(target: Option<Target>) -> u8 {
    match target {
        None => 1,
        Some(Target::Foe(n)) if n <= 1 => 2 << n,
        Some(Target::Ally(n)) if n <= 1 => 8 << n,
        Some(_) => 0,
    }
}

impl LegalActions {
    /// The actions a player lists from what it knows without the battle
    /// (its request: a client, such as `pikapro-rl`'s channel session): the
    /// request, each active slot's actions, the active slots, the team's
    /// size and the Pokémon that can switch in. [`LegalActions::check`]
    /// then takes the listed actions only (none of the extra targets
    /// Showdown also accepts).
    ///
    /// The inputs may come from an untrusted request, so they are made
    /// consistent rather than trusted:
    ///
    /// * `active` is capped at [`MAX_ACTIVE`] and `team_len` at
    ///   [`MAX_TEAM`];
    /// * a switch to a position outside the team (`Switch(i)` with `i >=
    ///   team_len`) is dropped;
    /// * an active slot of a move or switch request left with no action
    ///   gets [`SlotAction::Pass`] (a request whose every move is disabled
    ///   for a trapped Pokémon; Showdown itself would offer Struggle);
    /// * slots past `active` are emptied, and `bench` is capped at the
    ///   number of Pokémon the lists can switch in.
    pub fn from_slots(
        request: Request,
        mut slots: [SlotActions; MAX_ACTIVE],
        active: u8,
        team_len: u8,
        bench: u8,
    ) -> LegalActions {
        let active = active.min(MAX_ACTIVE as u8);
        let team_len = team_len.min(MAX_TEAM as u8);
        let acting = matches!(request, Request::Move | Request::ForceSwitch { .. });
        let mut targets = 0u8;
        for (i, slot) in slots.iter_mut().enumerate() {
            if i >= active as usize {
                *slot = SlotActions::new(i);
                continue;
            }
            if slot.slot != i as u8 {
                let made_for_another = *slot;
                *slot = SlotActions::new(i);
                made_for_another.iter().for_each(|a| slot.insert(a));
            }
            slot.others &= PASS | ((1 << team_len) - 1);
            targets |= slot.switches();
            if acting && slot.is_empty() {
                slot.insert(SlotAction::Pass);
            }
        }
        let bench = bench.min(targets.count_ones() as u8);
        LegalActions { request, slots, active, team_len, bench, extra_targets: [[0; MAX_MOVES]; MAX_ACTIVE] }
    }

    /// The request these actions answer ([`Request::Wait`] once the side
    /// has submitted).
    pub fn request(&self) -> Request {
        self.request
    }

    /// The side's team size (the Pokémon a team preview order picks from).
    pub fn team_len(&self) -> usize {
        self.team_len as usize
    }

    /// The side's Pokémon that can switch in (benched, not fainted).
    pub fn bench(&self) -> usize {
        self.bench as usize
    }

    /// True when the side has nothing to decide.
    pub fn is_waiting(&self) -> bool {
        self.request == Request::Wait
    }

    /// Individually legal actions for `slot`. Empty for team preview, and
    /// for a slot the format doesn't have (past
    /// [`active_per_side`](crate::Format::active_per_side)).
    #[inline]
    pub fn slot(&self, slot: usize) -> SlotActions {
        self.slots.get(slot).copied().unwrap_or_default()
    }

    /// Whether `choice` answers the request legally, including cross-slot rules.
    pub fn is_legal(&self, choice: &Choice) -> bool {
        self.check(choice).is_ok()
    }

    /// Validates `choice`. Returns the first rule it breaks.
    ///
    /// Besides the listed actions, this accepts what Showdown's
    /// `chooseMove` does for a move the lists offer with targets: another
    /// target location `validTargetLoc` allows (an empty or fainted slot),
    /// or no target (`default`: a random one). The lists keep one action
    /// per target that is there, for sampling and enumeration.
    pub fn check(&self, choice: &Choice) -> Result<(), ChoiceError> {
        match (self.request, choice) {
            (Request::Wait, _) => Err(ChoiceError::NotRequested),
            (Request::TeamPreview { bring }, Choice::Team(order)) => {
                check_team_order(order, bring.min(self.team_len), self.team_len)
            }
            (Request::Move | Request::ForceSwitch { .. }, Choice::Actions(actions)) => {
                for (slot, action) in actions.iter().enumerate() {
                    let ok = if slot < self.active as usize {
                        self.slots[slot].contains(action) || self.extra_target(slot, action)
                    } else {
                        *action == SlotAction::Pass
                    };
                    if !ok {
                        return Err(ChoiceError::IllegalAction { slot: slot as u8 });
                    }
                }
                self.check_joint(actions)
            }
            _ => Err(ChoiceError::WrongKind),
        }
    }

    /// `action` aims a listed move (with the same gimmick) at a
    /// target Showdown also accepts.
    fn extra_target(&self, slot: usize, action: &SlotAction) -> bool {
        let SlotAction::Move { index, target, gimmick } = *action else { return false };
        let accepted = self.extra_targets[slot].get(index as usize).is_some_and(|&bits| bits & target_bit(target) != 0);
        accepted
            && self.slots[slot]
                .iter()
                .any(|a| matches!(a, SlotAction::Move { index: i, gimmick: g, .. } if i == index && g == gimmick))
    }

    fn check_joint(&self, actions: &[SlotAction; MAX_ACTIVE]) -> Result<(), ChoiceError> {
        // Two slots (`MAX_ACTIVE`): the rules compare them directly.
        let [a, b] = *actions;
        // (Compared, not a bit mask: any position is safe.)
        if let (SlotAction::Switch(i), SlotAction::Switch(j)) = (a, b)
            && i == j
        {
            return Err(ChoiceError::DuplicateSwitch);
        }
        // Side.chooseMove keeps separate mega/terastallize flags. A
        // supplied Gen 9 stone permits one of each in the same turn.
        let gimmick = |x: SlotAction| match x {
            SlotAction::Move { gimmick, .. } => gimmick,
            _ => None,
        };
        if let (Some(x), Some(y)) = (gimmick(a), gimmick(b))
            && x == y
        {
            return Err(ChoiceError::MultipleGimmicks);
        }
        if let Request::ForceSwitch { slots } = self.request {
            // Every forced slot must switch while replacements remain.
            let switch = |x: SlotAction| matches!(x, SlotAction::Switch(_)) as u8;
            let switches = switch(a) + switch(b);
            let forced = slots[0] as u8 + slots[1] as u8;
            if switches < forced.min(self.bench) {
                let slot = (0..MAX_ACTIVE).find(|&s| slots[s] && actions[s] == SlotAction::Pass);
                return Err(ChoiceError::MustAct { slot: slot.unwrap_or(0) as u8 });
            }
        }
        Ok(())
    }

    /// A uniformly random jointly legal choice. Uses the caller's RNG, never
    /// the battle's, so sampling does not perturb the simulation.
    ///
    /// # Panics
    /// If the side is waiting, or if no choice is jointly legal. The
    /// engine's lists ([`Battle::legal_actions`]) always have one; lists
    /// given to [`LegalActions::from_slots`] can lack one only if they
    /// contradict each other (both slots of a doubles request listing only
    /// a switch to the same Pokémon). [`LegalActions::joint`] is empty
    /// then.
    pub fn sample(&self, rng: &mut BattleRng) -> Choice {
        match self.request {
            Request::Wait => panic!("sample() called for a side that is waiting"),
            Request::TeamPreview { bring } => {
                let mut order: TeamOrder = (0..self.team_len).collect();
                rng.shuffle(&mut order);
                order.truncate(bring.min(self.team_len) as usize);
                Choice::Team(order)
            }
            Request::Move | Request::ForceSwitch { .. } => {
                // Rejection sampling over the product of per-slot lists is
                // uniform over jointly legal choices and almost always
                // succeeds first try; after 64 misses, enumerate.
                for _ in 0..64 {
                    let mut actions = [SlotAction::Pass; MAX_ACTIVE];
                    for (a, list) in actions.iter_mut().zip(&self.slots).take(self.active as usize) {
                        // `rng.sample` of the list.
                        let k = rng.random(list.len() as u32) as usize;
                        *a = list.get(k).expect("every slot lists an action");
                    }
                    if self.check_joint(&actions).is_ok() {
                        return Choice::Actions(actions);
                    }
                }
                let all = self.joint();
                *rng.sample(&all)
            }
        }
    }

    /// Every jointly legal choice. For team preview this enumerates ordered
    /// selections (360 for bring-4-of-6), so prefer [`sample`](Self::sample)
    /// in hot loops.
    pub fn joint(&self) -> Vec<Choice> {
        let mut out = Vec::new();
        match self.request {
            Request::Wait => {}
            Request::TeamPreview { bring } => {
                let k = bring.min(self.team_len) as usize;
                let mut order = TeamOrder::new();
                permutations(self.team_len, k, &mut order, &mut out);
            }
            Request::Move | Request::ForceSwitch { .. } => {
                let mut s1 = self.slots[1];
                if self.active <= 1 {
                    s1 = SlotActions::new(1);
                    s1.insert(SlotAction::Pass);
                }
                for a in self.slots[0].iter() {
                    for b in s1.iter() {
                        let actions = [a, b];
                        if self.check_joint(&actions).is_ok() {
                            out.push(Choice::Actions(actions));
                        }
                    }
                }
            }
        }
        out
    }
}

impl LegalActions {
    /// The legal actions once the side has answered its request:
    /// [`legal_actions`] for a side that waits, without recomputing them
    /// (nothing it depends on changes before the battle resolves).
    pub(crate) fn set_waiting(&mut self) {
        self.request = Request::Wait;
        self.slots = LegalActions::default().slots;
        self.extra_targets = [[0; MAX_MOVES]; MAX_ACTIVE];
    }
}

fn permutations(n: u8, k: usize, order: &mut TeamOrder, out: &mut Vec<Choice>) {
    if order.len() == k {
        out.push(Choice::Team(*order));
        return;
    }
    for i in 0..n {
        if !order.contains(&i) {
            order.push(i);
            permutations(n, k, order, out);
            order.pop();
        }
    }
}

fn check_team_order(order: &TeamOrder, bring: u8, team_len: u8) -> Result<(), ChoiceError> {
    // Like Showdown, accept anything from exactly `bring` entries up to a
    // full ordering; only the first `bring` are used.
    if order.len() < bring as usize || order.len() > team_len as usize {
        return Err(ChoiceError::InvalidTeamOrder);
    }
    for (k, &i) in order.iter().enumerate() {
        if i >= team_len || order[..k].contains(&i) {
            return Err(ChoiceError::InvalidTeamOrder);
        }
    }
    Ok(())
}

/// What rejected choices have revealed to a side about its current
/// request: Showdown's `[Unavailable choice]` updates (`emitChoiceError`
/// with `updateRequestForPokemon`), by active slot. See [`shown_actions`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Revealed {
    /// The Pokémon in the slot was found trapped (`chooseSwitch`: the
    /// request's `maybeTrapped` becomes `trapped: true`).
    pub trapped: [bool; MAX_ACTIVE],
    /// Move slots found disabled (`chooseMove`: the move gets `disabled:
    /// true`), one bit per move index.
    pub disabled: [u8; MAX_ACTIVE],
}

/// The actions `side`'s request *shows* it may take: [`legal_actions`],
/// except for what the request hides from the last active Pokémon
/// (`getMoveRequestData` with `isLastActive`), unless `revealed` says a
/// rejected choice revealed it:
///
/// * a hidden trap (a foe's Shadow Tag, Arena Trap or Magnet Pull: the
///   request says `maybeTrapped`) doesn't remove its switches;
/// * a move only a foe's Imprison disables (`maybeDisabled`; `getMoves`
///   with `restrictData`) stays listed.
///
/// When every move is disabled but the request shows some as usable (only
/// Imprison disables them), the request isn't locked into Struggle: it
/// offers those moves, with the gimmicks (`canMegaEvo`, `canTerastallize`),
/// and not the moves it shows disabled. `chooseMove` turns any move choice
/// into Struggle then (without the gimmick), so [`legal_actions`] takes the
/// moves the request shows disabled too.
///
/// Apart from those, every choice [`legal_actions`] accepts is in this set. A choice this
/// set has and [`legal_actions`] doesn't is one Showdown rejects as an
/// `[Unavailable choice]`, revealing the trap or the disable
/// ([`LegalActions::check`] fails on that slot with
/// [`ChoiceError::IllegalAction`]). For an environment whose masks must not
/// leak what the player can't see.
pub fn shown_actions(battle: &Battle, side: SideId, revealed: &Revealed) -> LegalActions {
    actions(battle, side, Some(revealed))
}

/// Legal actions restricted to the format's gimmicks. With `revealed`,
/// these are [`shown_actions`]; otherwise they are the engine's legal actions.
/// Fixed action spaces use this to omit simulator-only choices from supplied
/// Past items (such as Mega Stones in Gen 9).
pub fn format_actions(battle: &Battle, side: SideId, revealed: Option<&Revealed>) -> LegalActions {
    let mut legal = LegalActions { request: battle.request(side), ..LegalActions::default() };
    fill_actions::<true>(battle, side, revealed, &mut legal);
    legal
}

/// Generates the legal actions for `side`'s current request.
/// [`Battle::legal_actions`] returns the ones generated when the request
/// was issued; this recomputes them (for the benchmarks: not part of the
/// stable API).
#[doc(hidden)]
pub fn legal_actions(battle: &Battle, side: SideId) -> LegalActions {
    actions(battle, side, None)
}

/// The issued request's actions, including after a submission, for parsing
/// a replacement as Showdown's `side.choose` does.
#[doc(hidden)]
pub fn issued_actions(battle: &Battle, side: SideId) -> LegalActions {
    let mut legal = LegalActions { request: battle.issued_request(side), ..LegalActions::default() };
    fill_actions::<false>(battle, side, None, &mut legal);
    legal
}

/// [`legal_actions`] into `legal`, a default [`LegalActions`]
/// (`Battle::refresh_legal`, which fills both sides in place).
pub(crate) fn fill_legal_actions(battle: &Battle, side: SideId, legal: &mut LegalActions) {
    legal.request = battle.next_request(side);
    fill_actions::<false>(battle, side, None, legal);
}

/// [`legal_actions`], or with `shown` [`shown_actions`]. Always inlined:
/// LLVM doesn't inline it at this size.
#[inline(always)]
fn actions(battle: &Battle, side: SideId, shown: Option<&Revealed>) -> LegalActions {
    let mut legal = LegalActions { request: battle.request(side), ..LegalActions::default() };
    fill_actions::<false>(battle, side, shown, &mut legal);
    legal
}

/// [`actions`] into `legal`, a default [`LegalActions`]. One copy, not
/// inlined into its callers (`move_slot_actions` is inlined here, its one
/// caller).
#[inline(never)]
fn fill_actions<const FORMAT_ONLY: bool>(
    battle: &Battle,
    side: SideId,
    shown: Option<&Revealed>,
    legal: &mut LegalActions,
) {
    let request = legal.request;
    let s = battle.state.side(side);
    let active = battle.format.active_per_side();
    legal.active = active as u8;
    legal.team_len = s.team.len() as u8;
    // The Pokémon that can switch in, found once (each slot lists them).
    // Mid-turn, not one a queued switch of the side brings in (Showdown's
    // `possibleSwitches`, and `switchIns` seeded from the queue).
    let mut bench = bench_bits(s);
    if let Request::ForceSwitch { .. } = request {
        bench &= !resolve::queued_switch_ins(battle, side);
    }
    legal.bench = bench.count_ones() as u8;
    match request {
        Request::Wait | Request::TeamPreview { .. } => {}
        Request::Move => {
            for slot in 0..active {
                let (list, extra) = (&mut legal.slots[slot], &mut legal.extra_targets[slot]);
                move_slot_actions::<FORMAT_ONLY>(battle, side, slot, bench, list, extra, shown);
            }
        }
        Request::ForceSwitch { slots } => {
            let forced = slots.iter().filter(|&&f| f).count() as u8;
            let benched = legal.bench;
            for (slot, (list, &must)) in legal.slots.iter_mut().zip(&slots).take(active).enumerate() {
                // Revival Blessing: pick a fainted Pokémon, wherever it is
                // (`chooseSwitch`), or pass while `forcedPassesLeft` allows
                // (fewer healthy benched Pokémon than flagged slots): the
                // flag stays, and the request comes again after the next
                // action, until the condition ends with the turn.
                if must && s.conditions.slots[slot].has(SlotCondition::RevivalBlessing) {
                    (0..s.team.len() as u8).filter(|&i| s.team[i as usize].is_fainted()).for_each(|i| {
                        list.insert(SlotAction::Switch(i));
                    });
                    if benched < forced {
                        list.insert(SlotAction::Pass);
                    }
                    continue;
                }
                if must {
                    list.others |= bench;
                    // With fewer replacements than holes, some slot passes.
                    if benched < forced || list.is_empty() {
                        list.insert(SlotAction::Pass);
                    }
                } else {
                    list.insert(SlotAction::Pass);
                }
            }
        }
    }
}

/// Fills `out` (empty) with the actions of the Pokémon in `slot`: the legal
/// ones, or with `view` the ones its request shows ([`shown_actions`]).
/// `bench` is the side's [`bench_bits`].
fn move_slot_actions<const FORMAT_ONLY: bool>(
    battle: &Battle,
    side: SideId,
    slot: usize,
    bench: u8,
    out: &mut SlotActions,
    extra: &mut [u8; MAX_MOVES],
    view: Option<&Revealed>,
) {
    let state = &battle.state;
    let s = state.side(side);
    let Some(mon) = s.active(slot) else {
        out.insert(SlotAction::Pass);
        return;
    };
    // A commanding Tatsugiri passes (`getChoiceIndex`).
    if mon.volatiles.has(Volatiles::COMMANDING) {
        out.insert(SlotAction::Pass);
        return;
    }
    // Recharging (Showdown's locked move `recharge`): the only option is
    // "move 1", with no target, no gimmick and no switching (trapped). The
    // same goes for any other locked move (Outrage, a charged Fly, ...).
    if mon.volatiles.has(Volatiles::MUST_RECHARGE | Volatiles::LOCKING) {
        out.insert(SlotAction::Move { index: 0, target: None, gimmick: None });
        return;
    }
    let doubles = battle.format.active_per_side() > 1;
    let usable = mon.has_usable_move();
    // The last active Pokémon's request shows moves only Imprison disables
    // as usable (`getMoves(..., restrictData)`): with no usable move, a
    // choice of any of its moves, aimed as that move, means Struggle.
    let pos = Position::new(side, slot as u8);
    let last_active = (slot + 1..battle.format.active_per_side()).all(|i| s.active(i).is_none());
    let shown = !usable && last_active && (0..mon.moves.len()).any(|i| resolve::request_shows_usable(battle, pos, i));
    // Struggle is a locked move: no gimmick with it (`getMoveRequestData`).
    // But when the request shows moves only Imprison disables, it isn't
    // locked and shows the gimmicks too (`canMegaEvo`, `canTerastallize`),
    // which `chooseMove` accepts and ignores (the choice becomes Struggle,
    // `resolve::add_slot_action`).
    let gimmicks = if usable || shown { available_gimmicks::<FORMAT_ONLY>(battle, s, slot) } else { Gimmicks::NONE };

    // `shown_actions`: the last active Pokémon's request shows a move only
    // Imprison disables as usable, until a rejected choice revealed it.
    let hidden_disable = |index: usize| {
        view.is_some_and(|r| {
            last_active && r.disabled[slot] & (1 << index) == 0 && resolve::request_shows_usable(battle, pos, index)
        })
    };
    // The gimmicks it can use: bit `i` for `GIMMICKS[i]`.
    let gimmicks = GIMMICKS
        .iter()
        .enumerate()
        .fold(0, |bits, (i, g)| bits | u64::from(g.is_none_or(|g| gimmicks.contains(g))) << i);
    // Where a Pokémon stands, in [`TargetRule`]'s bits: the foes (1 and 2)
    // and the partner (3).
    let foes = state.side(side.foe());
    let there = u8::from(foes.active(0).is_some()) << 1
        | u8::from(foes.active(1).is_some()) << 2
        | u8::from(s.active(1 - slot.min(1)).is_some()) << 3;
    for (index, m) in mon.moves.iter().enumerate() {
        // No usable move: move 0 means Struggle (as Showdown's "move 1").
        if usable && (m.pp == 0 || m.disabled) && !hidden_disable(index) || !usable && !shown && index > 0 {
            continue;
        }
        // `shown_actions`: with no usable move, the request still lists the
        // moves only Imprison disables as usable, and the others (no PP, a
        // visible disable) as disabled. `chooseMove` takes any of them
        // (Struggle), but the request offers only the first.
        if view.is_some() && !usable && shown && !resolve::request_shows_usable(battle, pos, index) {
            continue;
        }
        // Without a usable move the choice is Struggle, which takes no
        // target; but a move the request shows (Imprison's hidden disable)
        // is validated as that move (`chooseMove`: a target in doubles),
        // then becomes Struggle.
        let target_kind = if usable || shown {
            // Curse from a non-Ghost type targets the user.
            resolve::request_target(&mon, m.id, m.target.unwrap_or(battle.format.dex.move_(m.id).target))
        } else {
            MoveTarget::RandomNormal
        };
        // Each target, without and with each gimmick.
        let targets = if doubles {
            let rule = &TARGET_RULES[target_kind as usize];
            // What else `chooseMove` takes (`LegalActions::check`).
            extra[index] = rule.extra[slot];
            rule.always | rule.if_there & there
        } else {
            1
        };
        out.moves |= (TARGET_PLACES[targets as usize] * gimmicks) << (index * PER_MOVE);
    }
    // Trapped Pokémon can't switch (`pokemon.trapped` from `TrapPokemon`).
    // The last active Pokémon's request shows only a visible trap
    // (`trapped === true`; a hidden one is `maybeTrapped`), until a
    // rejected switch revealed it.
    let trapped = match view {
        Some(r) if last_active => resolve::is_visibly_trapped(battle, pos) || r.trapped[slot],
        _ => resolve::is_trapped(battle, pos),
    };
    if !trapped {
        out.others |= bench;
    }
}

/// [`SideState::bench`](crate::state::SideState::bench) as bits: bit `i`
/// for team position `i`.
#[inline]
fn bench_bits(s: &SideState) -> u8 {
    // Keep this tiny scan in the generator: `Iterator::fold` is otherwise
    // outlined when shared by the two gimmick specializations.
    let mut bits = 0;
    for (i, m) in s.team.iter().enumerate() {
        bits |= u8::from(!m.is_fainted()) << i;
    }
    for i in s.active.into_iter().flatten() {
        bits &= !(1 << i);
    }
    bits
}

/// The targets a kind of move is listed with in doubles, a bit each in
/// [`SlotActions`]' order: none, the foes, the partner, the user.
#[derive(Clone, Copy)]
struct TargetRule {
    /// Those listed when a Pokémon stands there.
    if_there: u8,
    /// Those always listed.
    always: u8,
    /// [`LegalActions::extra_targets`]' bits, by the user's slot.
    extra: [u8; MAX_ACTIVE],
}

/// The [`TargetRule`] of each [`MoveTarget`], by discriminant.
const TARGET_RULES: [TargetRule; MoveTarget::Scripted as usize + 1] = {
    use MoveTarget as T;
    let mut rules = [TargetRule { if_there: 0, always: 1, extra: [0; MAX_ACTIVE] }; MoveTarget::Scripted as usize + 1];
    // (Every other kind's target isn't the player's: [`MoveTarget::requires_choice`].)
    let kinds = [T::Normal, T::AdjacentFoe, T::AdjacentAlly, T::AdjacentAllyOrSelf, T::Any];
    let mut i = 0;
    while i < kinds.len() {
        assert!(kinds[i].requires_choice());
        let (if_there, always) = match kinds[i] {
            T::Normal | T::Any => (0b01110, 0),
            T::AdjacentFoe => (0b00110, 0),
            // Showdown's `validTargetLoc` only checks the location, so an
            // `adjacentAlly` move (Helping Hand, Dragon Cheer) aims at the
            // ally's slot even without an ally there (and then fails): it
            // must stay selectable, once.
            T::AdjacentAlly => (0, 0b01000),
            _ => (0b01000, 0b10000),
        };
        let extra = [target_bits_of(0, kinds[i]), target_bits_of(1, kinds[i])];
        rules[kinds[i] as usize] = TargetRule { if_there, always, extra };
        i += 1;
    }
    rules
};

/// For each set of targets (bit `t` for target `t`), the places of a move
/// slot's actions at those targets without a gimmick: bit `3 * t` for each.
/// Multiplied by the bits of the gimmicks it can use (0 to 2), it gives the
/// places with each of them.
const TARGET_PLACES: [u64; 1 << TARGETS] = {
    let mut table = [0; 1 << TARGETS];
    let mut set = 0;
    while set < table.len() {
        let mut t = 0;
        while t < TARGETS {
            table[set] |= ((set >> t & 1) as u64) << (t * GIMMICKS.len());
            t += 1;
        }
        set += 1;
    }
    table
};

// The rules are doubles': two slots a side, Showdown's `numSlots` of 2.
const _: () = assert!(MAX_ACTIVE == 2, "TARGET_RULES assumes two active slots a side");

/// [`LegalActions::extra_targets`]' bits of a move of `kind` used from
/// `slot` in doubles: no target (bit 0) and each location Showdown's
/// `validTargetLoc` allows (bits 1 to 4: foe slots 1 and 2, own slots 1
/// and 2).
const fn target_bits_of(slot: u8, kind: MoveTarget) -> u8 {
    let mut bits = 1;
    let locs = [(1, 2), (2, 4), (-1, 8), (-2, 16)];
    let mut i = 0;
    while i < locs.len() {
        if resolve::valid_target_loc_in(MAX_ACTIVE as i8, locs[i].0, slot, kind) {
            bits |= locs[i].1;
        }
        i += 1;
    }
    bits
}

fn available_gimmicks<const FORMAT_ONLY: bool>(battle: &Battle, side: &SideState, slot: usize) -> Gimmicks {
    let mut g = Gimmicks::NONE;
    let allowed = battle.format.gimmicks;
    let Some(mon) = side.active(slot) else { return g };
    // `canTerastallize`.
    if allowed.contains(Gimmick::Terastallize) && resolve::tera::can_terastallize(&battle.format, side, &mon) {
        g.insert(Gimmick::Terastallize);
    }
    // `canMegaEvo`, until one Pokémon of the side has Mega Evolved
    // (Showdown then sets every one's `canMegaEvo` to false).
    // Side.chooseMove checks canMegaEvo without a format gate: supplied
    // Past stones can expose this choice in a Gen 9 simulator battle.
    if (!FORMAT_ONLY || allowed.contains(Gimmick::MegaEvolve))
        && !side.gimmicks_used.contains(Gimmick::MegaEvolve)
        && mon.can_mega_evo.is_some()
    {
        g.insert(Gimmick::MegaEvolve);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BattleOptions, Format, PokemonSet, Seed, Team};
    use pikapro_data::gen9::{moves, species};

    fn move_(index: u8, target: Option<Target>) -> SlotAction {
        SlotAction::Move { index, target, gimmick: None }
    }

    /// A doubles battle where p1 has one Pokémon (no ally) with Helping
    /// Hand and Tackle.
    fn alone() -> Battle {
        let p1 = Team::new(vec![PokemonSet::new(species::PIKACHU).with_moves(&[moves::HELPING_HAND, moves::TACKLE])]);
        let foe = || PokemonSet::new(species::SNORLAX).with_moves(&[moves::TACKLE]);
        let p2 = Team::new(vec![foe(), foe()]);
        Battle::new(Format::gen9_doubles(), [p1, p2], BattleOptions::new(Seed::fast(1))).unwrap()
    }

    /// Each move action has one place, each other action one bit, and the
    /// set lists them in the documented order.
    #[test]
    fn slot_actions_keep_their_order() {
        for slot in 0..MAX_ACTIVE {
            let moves = (0..SlotActions::MOVE_PLACES).map(|p| SlotActions::move_at(slot, p).unwrap());
            let all: Vec<_> =
                moves.chain((0..MAX_TEAM as u8).map(SlotAction::Switch)).chain([SlotAction::Pass]).collect();
            let mut set = SlotActions::new(slot);
            assert!(set.is_empty());
            for (i, a) in all.iter().enumerate().rev() {
                assert!(!set.contains(a), "{a:?} has a place of its own");
                set.insert(*a);
                assert!(set.contains(a));
                assert_eq!(set, all[i..]);
                assert_eq!((set.len(), set.iter().len(), set.get(0)), (all.len() - i, all.len() - i, Some(*a)));
            }
            assert_eq!(set.get(all.len()), None);
            // By move slot, then target (the partner before the user), then
            // gimmick.
            let partner = Some(Target::Ally(1 - slot as u8));
            let user = Some(Target::Ally(slot as u8));
            let targets = [None, Some(Target::Foe(0)), Some(Target::Foe(1)), partner, user];
            let mut listed = set.iter();
            for index in 0..MAX_MOVES as u8 {
                for target in targets {
                    for gimmick in [None, Some(Gimmick::Terastallize), Some(Gimmick::MegaEvolve)] {
                        assert_eq!(listed.next(), Some(SlotAction::Move { index, target, gimmick }));
                    }
                }
            }
            // What no list has isn't taken for something else.
            let mut none = SlotActions::new(slot);
            for a in [
                move_(4, None),
                move_(0, Some(Target::Foe(2))),
                move_(0, Some(Target::Ally(2))),
                SlotAction::Switch(MAX_TEAM as u8),
                SlotAction::Switch(u8::MAX),
            ] {
                assert!(!set.contains(&a), "{a:?}");
                none.insert(a);
            }
            assert!(none.is_empty());
        }
        assert_eq!(SlotActions::move_at(0, SlotActions::MOVE_PLACES), None);
    }

    #[test]
    fn an_ally_move_without_an_ally_is_listed_once() {
        let battle = alone();
        let legal = battle.legal_actions(SideId::P1);
        let helping_hand: Vec<_> =
            legal.slot(0).iter().filter(|a| matches!(a, SlotAction::Move { index: 0, gimmick: None, .. })).collect();
        assert_eq!(helping_hand, [move_(0, Some(Target::Ally(1)))]);
        assert_eq!(legal.slot(1), &[SlotAction::Pass]);
        // A slot the format doesn't have has no actions.
        assert!(legal.slot(2).is_empty());
        assert!(legal.slot(usize::MAX).is_empty());
    }

    #[test]
    fn targets_beyond_the_second_slot_are_rejected() {
        let battle = alone();
        let legal = battle.legal_actions(SideId::P1);
        let choice = |a| Choice::Actions([a, SlotAction::Pass]);
        assert!(legal.is_legal(&choice(move_(1, Some(Target::Foe(1))))));
        assert!(legal.is_legal(&choice(move_(1, None))), "no target: a random one");
        for n in 2..=255 {
            for t in [Target::Foe(n), Target::Ally(n)] {
                assert!(!legal.is_legal(&choice(move_(1, Some(t)))), "{t:?}");
                assert!(!legal.is_legal(&choice(move_(0, Some(t)))), "{t:?}");
            }
        }
    }

    /// Answers team preview with the team's order, if asked.
    fn skip_preview(battle: &mut Battle) {
        for side in SideId::BOTH {
            if let Request::TeamPreview { .. } = battle.request(side) {
                let order: Vec<u8> = (0..battle.state.side(side).team.len() as u8).collect();
                battle.submit(side, Choice::team(&order)).unwrap();
            }
        }
    }

    fn has_switch(list: SlotActions) -> bool {
        list.iter().any(|a| matches!(a, SlotAction::Switch(_)))
    }

    #[test]
    fn shown_actions_keep_switches_under_a_hidden_trap() {
        let p1 = Team::new(vec![
            PokemonSet::new(species::PIKACHU).with_moves(&[moves::TACKLE]),
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::TACKLE]),
        ]);
        let shadow_tag = pikapro_data::gen9::abilities::SHADOW_TAG;
        let p2 =
            Team::new(vec![PokemonSet::new(species::WOBBUFFET).with_ability(shadow_tag).with_moves(&[moves::SPLASH])]);
        let mut battle = Battle::new(Format::gen9_singles(), [p1, p2], BattleOptions::new(Seed::fast(1))).unwrap();
        skip_preview(&mut battle);
        // Shadow Tag traps from the end of the first turn.
        battle.submit(SideId::P1, Choice::single(move_(0, None))).unwrap();
        battle.submit(SideId::P2, Choice::single(move_(0, None))).unwrap();
        let data = battle.request_data(SideId::P1);
        let crate::request::RequestKind::Move { active } = data.kind else { panic!("{data:?}") };
        let a = active[0].unwrap();
        assert!(a.maybe_trapped && !a.trapped, "{a:?}");
        // The abilities a foe's species could have, in a format with
        // Obtainable Abilities (Showdown's `endTurn`): Wobbuffet's Shadow
        // Tag, whatever ability it has, unless the format bans the ability
        // (gen9ou).
        let maybe_trapped_by_telepathy = |format: Format| {
            let telepathy = pikapro_data::gen9::abilities::TELEPATHY;
            let p1 = Team::new(vec![
                PokemonSet::new(species::PIKACHU).with_moves(&[moves::TACKLE]),
                PokemonSet::new(species::SNORLAX).with_moves(&[moves::TACKLE]),
            ]);
            let p2 = Team::new(vec![
                PokemonSet::new(species::WOBBUFFET).with_ability(telepathy).with_moves(&[moves::SPLASH]),
            ]);
            let mut battle = Battle::new(format, [p1, p2], BattleOptions::new(Seed::fast(1))).unwrap();
            skip_preview(&mut battle);
            battle.submit(SideId::P1, Choice::single(move_(0, None))).unwrap();
            battle.submit(SideId::P2, Choice::single(move_(0, None))).unwrap();
            let data = battle.request_data(SideId::P1);
            let crate::request::RequestKind::Move { active } = data.kind else { panic!("{data:?}") };
            active[0].unwrap().maybe_trapped
        };
        assert!(!maybe_trapped_by_telepathy(Format::gen9_singles()));
        assert!(maybe_trapped_by_telepathy(Format { obtainable_abilities: true, ..Format::gen9_singles() }));
        assert!(!maybe_trapped_by_telepathy(Format::gen9_ou()));
        let no_bans = Format { banned_trapping_abilities: &[], ..Format::gen9_ou() };
        assert!(maybe_trapped_by_telepathy(no_bans));
        let legal = battle.legal_actions(SideId::P1);
        let shown = shown_actions(&battle, SideId::P1, &Revealed::default());
        assert!(!has_switch(legal.slot(0)) && has_switch(shown.slot(0)));
        let switch = Choice::single(SlotAction::Switch(1));
        assert!(shown.is_legal(&switch));
        assert_eq!(legal.check(&switch), Err(ChoiceError::IllegalAction { slot: 0 }));
        let revealed = Revealed { trapped: [true, false], ..Revealed::default() };
        assert_eq!(shown_actions(&battle, SideId::P1, &revealed).slot(0), legal.slot(0));
        // Nothing is hidden from the foe: the same actions.
        let foe = shown_actions(&battle, SideId::P2, &Revealed::default());
        assert_eq!(foe.slot(0), battle.legal_actions(SideId::P2).slot(0));
    }

    #[test]
    fn shown_actions_keep_moves_only_imprison_disables() {
        let p1 = Team::new(vec![
            PokemonSet::new(species::PIKACHU).with_moves(&[moves::TACKLE, moves::SPLASH]),
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::TACKLE, moves::SPLASH]),
        ]);
        let p2 = Team::new(vec![
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::IMPRISON, moves::TACKLE]),
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::SPLASH]),
        ]);
        let mut battle = Battle::new(Format::gen9_doubles(), [p1, p2], BattleOptions::new(Seed::fast(1))).unwrap();
        skip_preview(&mut battle);
        let splash = move_(1, None);
        battle.submit(SideId::P1, Choice::doubles(splash, splash)).unwrap();
        battle.submit(SideId::P2, Choice::doubles(move_(0, None), move_(0, None))).unwrap();
        let data = battle.request_data(SideId::P1);
        let crate::request::RequestKind::Move { active } = data.kind else { panic!("{data:?}") };
        assert!(!active[0].unwrap().maybe_disabled && active[1].unwrap().maybe_disabled, "{active:?}");
        let tackle = |slot: usize, l: &LegalActions| l.slot(slot).iter().any(|a| a == move_(0, Some(Target::Foe(0))));
        let legal = *battle.legal_actions(SideId::P1);
        let shown = shown_actions(&battle, SideId::P1, &Revealed::default());
        // The first slot's request shows the disable; the last active
        // Pokémon's doesn't.
        assert!(!tackle(0, &legal) && !tackle(0, &shown));
        assert!(!tackle(1, &legal) && tackle(1, &shown));
        let choice = Choice::doubles(splash, move_(0, Some(Target::Foe(0))));
        assert!(shown.is_legal(&choice));
        assert_eq!(legal.check(&choice), Err(ChoiceError::IllegalAction { slot: 1 }));
        let revealed = Revealed { disabled: [0, 1], ..Revealed::default() };
        assert_eq!(shown_actions(&battle, SideId::P1, &revealed).slot(1), legal.slot(1));
    }

    #[test]
    fn a_request_showing_moves_only_imprison_disables_offers_the_gimmick() {
        // The last active Pokémon's only move is disabled by a foe's
        // Imprison: its request shows the move and `canMegaEvo`, and
        // `chooseMove` takes a Mega Evolution with it as plain Struggle.
        let venusaurite = pikapro_data::gen9::items::VENUSAURITE;
        // Champions VGC: six Pokémon each, the first four brought.
        let filler = |s| PokemonSet::new(s).with_moves(&[moves::SPLASH]);
        let fillers = [species::PIKACHU, species::CHARIZARD, species::BLASTOISE, species::GENGAR];
        let mut p1 = vec![
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::SPLASH]),
            PokemonSet::new(species::VENUSAUR).with_item(venusaurite).with_moves(&[moves::TACKLE]),
        ];
        let mut p2 = vec![
            PokemonSet::new(species::SNORLAX).with_moves(&[moves::IMPRISON, moves::TACKLE]),
            PokemonSet::new(species::GYARADOS).with_moves(&[moves::SPLASH]),
        ];
        p1.extend(fillers.map(filler));
        p2.extend(fillers.map(filler));
        let sp = crate::team::Investment::StatPoints(pikapro_data::Stats::splat(0));
        let teams = [p1, p2].map(|t| Team::new(t.into_iter().map(|s| s.with_investment(sp)).collect()));
        let mut battle = Battle::new(Format::champions_vgc(), teams, BattleOptions::new(Seed::fast(1))).unwrap();
        skip_preview(&mut battle);
        battle.submit(SideId::P1, Choice::doubles(move_(0, None), move_(0, Some(Target::Foe(1))))).unwrap();
        battle.submit(SideId::P2, Choice::doubles(move_(0, None), move_(0, None))).unwrap();
        let data = battle.request_data(SideId::P1);
        let crate::request::RequestKind::Move { active } = data.kind else { panic!("{data:?}") };
        let a = active[1].unwrap();
        assert!(a.maybe_disabled && a.can_mega_evo, "{a:?}");
        let mega = SlotAction::Move { index: 0, target: Some(Target::Foe(0)), gimmick: Some(Gimmick::MegaEvolve) };
        let shown = shown_actions(&battle, SideId::P1, &Revealed::default());
        assert!(shown.slot(1).contains(&mega), "{:?}", shown.slot(1));
        let choice = Choice::doubles(move_(0, None), mega);
        assert!(battle.legal_actions(SideId::P1).is_legal(&choice));
        battle.submit(SideId::P1, choice).unwrap();
        battle.submit(SideId::P2, Choice::doubles(move_(1, Some(Target::Foe(0))), move_(0, None))).unwrap();
        let venusaur = battle.state.side(SideId::P1).active(1).unwrap();
        assert_eq!(venusaur.species, species::VENUSAUR, "no Mega Evolution with Struggle");
        assert_eq!(venusaur.last_move, Some(moves::STRUGGLE));
    }

    #[test]
    fn shown_actions_contain_the_legal_ones() {
        // Random battles in every preset: the shown set holds every legal
        // action, and more only when the request says `maybe*`.
        for format in Format::presets() {
            for seed in 0..8 {
                let teams = [crate::testing::sample_team(format), crate::testing::sample_team(format)];
                let mut battle = Battle::new(format.clone(), teams, BattleOptions::new(Seed::fast(seed))).unwrap();
                let mut rng = BattleRng::new(Seed::fast(!seed));
                while !battle.is_over() {
                    for side in SideId::BOTH {
                        let legal = *battle.legal_actions(side);
                        let shown = shown_actions(&battle, side, &Revealed::default());
                        let maybe = match battle.request_data(side).kind {
                            crate::request::RequestKind::Move { active } => {
                                active.iter().flatten().any(|a| a.maybe_trapped || a.maybe_disabled)
                            }
                            _ => false,
                        };
                        for slot in 0..MAX_ACTIVE {
                            // (With no usable move, the moves the request
                            // shows disabled are legal but not shown.)
                            let struggling = battle.state.side(side).active(slot).is_some_and(|m| !m.has_usable_move());
                            assert!(struggling || legal.slot(slot).iter().all(|a| shown.slot(slot).contains(&a)));
                            assert!(maybe || legal.slot(slot) == shown.slot(slot), "{}", format.id);
                        }
                        if !legal.is_waiting() {
                            battle.submit(side, legal.sample(&mut rng)).unwrap();
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn slot_lists_have_no_duplicates() {
        // Random battles in every preset: each list names an action once,
        // so `sample` is uniform over them.
        for format in Format::presets() {
            for seed in 0..8 {
                let teams = [crate::testing::sample_team(format), crate::testing::sample_team(format)];
                let mut battle = Battle::new(format.clone(), teams, BattleOptions::new(Seed::fast(seed))).unwrap();
                let mut rng = BattleRng::new(Seed::fast(!seed));
                while !battle.is_over() {
                    for side in SideId::BOTH {
                        let legal = battle.legal_actions(side);
                        for slot in 0..MAX_ACTIVE {
                            let list = legal.slot(slot).to_vec();
                            for (i, a) in list.iter().enumerate() {
                                assert!(!list[i + 1..].contains(a), "{} {a:?} twice in {list:?}", format.id);
                            }
                        }
                        if !legal.is_waiting() {
                            let choice = legal.sample(&mut rng);
                            battle.submit(side, choice).unwrap();
                        }
                    }
                }
            }
        }
    }

    /// `from_slots` takes lists from untrusted input: none of these
    /// panics, in debug or release.
    #[test]
    fn from_slots_validates_its_inputs() {
        let mut rng = BattleRng::new(Seed::fast(1));
        // An active slot with no listed action gets a pass.
        let legal = LegalActions::from_slots(Request::Move, [SlotActions::new(0), SlotActions::new(1)], 1, 6, 0);
        assert_eq!(legal.slot(0), &[SlotAction::Pass]);
        assert_eq!(legal.sample(&mut rng), Choice::Actions([SlotAction::Pass; MAX_ACTIVE]));
        // A team preview over 9 Pokémon: the team is capped at 6.
        let legal = LegalActions::from_slots(
            Request::TeamPreview { bring: 4 },
            [SlotActions::new(0), SlotActions::new(1)],
            2,
            9,
            0,
        );
        assert_eq!(legal.team_len(), MAX_TEAM);
        let order = |o: &[u8]| Choice::Team(o.iter().copied().collect());
        assert_eq!(legal.check(&order(&[8, 0, 1, 2])), Err(ChoiceError::InvalidTeamOrder));
        assert_eq!(legal.check(&order(&[5, 0, 1, 2])), Ok(()));
        assert_eq!(legal.check(&order(&[1, 0, 1, 2])), Err(ChoiceError::InvalidTeamOrder));
        // A listed switch to position 8 is dropped, and the bench with it.
        let mut s = SlotActions::new(0);
        s.insert(SlotAction::Switch(8));
        s.insert(SlotAction::Switch(200));
        let legal = LegalActions::from_slots(Request::Move, [s, SlotActions::new(1)], 1, 6, 1);
        assert_eq!(legal.slot(0), &[SlotAction::Pass]);
        assert_eq!(legal.bench(), 0);
        assert_eq!(legal.sample(&mut rng), Choice::Actions([SlotAction::Pass; MAX_ACTIVE]));
        let choice = Choice::Actions([SlotAction::Switch(200), SlotAction::Switch(200)]);
        assert_eq!(legal.check(&choice), Err(ChoiceError::IllegalAction { slot: 0 }));
        // A list made for the other slot keeps its actions.
        let mut s = SlotActions::new(0);
        let aimed = [move_(0, Some(Target::Ally(0))), move_(0, Some(Target::Ally(1)))];
        aimed.into_iter().for_each(|a| s.insert(a));
        let legal = LegalActions::from_slots(Request::Move, [s, s], 2, 6, 0);
        assert_eq!(legal.slot(0), [aimed[1], aimed[0]]);
        assert_eq!(legal.slot(1), aimed);
        // Slots past `active` are emptied; `active` is capped.
        let mut s = SlotActions::new(0);
        s.insert(SlotAction::Switch(2));
        let legal = LegalActions::from_slots(Request::ForceSwitch { slots: [true, false] }, [s, s], 7, 6, 3);
        assert_eq!(legal.slot(1), &[SlotAction::Switch(2)]);
        assert_eq!(legal.bench(), 1);
        let legal = LegalActions::from_slots(Request::ForceSwitch { slots: [true, false] }, [s, s], 1, 6, 3);
        assert!(legal.slot(1).is_empty());
        assert_eq!(legal.sample(&mut rng), Choice::Actions([SlotAction::Switch(2), SlotAction::Pass]));
    }
}

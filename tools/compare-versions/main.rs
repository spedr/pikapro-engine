//! Plays random battles and prints a hash of everything that happened in
//! each one. `compare.py` builds this file against two versions of the
//! engine and compares the lines, so it uses only what both of them have.
//!
//! A line is `KEY HASH`, or `KEY HASH panicked`. The keys:
//!
//! - `battle:FORMAT:KIND:SEED`: a battle on the engine, with teams of `KIND`
//!   (`any` or `legal`): the teams, each request, each list of legal
//!   actions, the events and the result.
//! - `env:FORMAT:ENV:BATTLE`: one battle of a `VecEnv`: all that each step
//!   writes (observations, masks, rewards and the rest).
//!
//! With `--show KEY`, that battle's log instead of the hashes.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pikapro::format::StatSystem;
use pikapro::{Battle, BattleOptions, BattleRng, Format, Investment, PokemonSet, Seed, SideId, Team, TeamPreview};
use pikapro_data::{AbilityId, ItemId, MoveId, Nature, SpeciesId, Stat, Stats, Type};
use pikapro_protocol::TeamSheet;
use pikapro_rl::env::{EnvConfig, VecEnv};
use pikapro_rl::vec::{Autoreset, MaskLayout, Opponent, RANDOM_ACTION, StepBuffers, SwitchBy, Teams};
use pikapro_teams::{Mode, TeamGenerator};
use pikapro_view::HpReport;

/// An engine battle stops at this turn, and an environment's is cut there.
const TURNS: u16 = 150;
/// The battles of an environment, and the steps it plays.
const ENV: (usize, usize) = (32, 200);
/// Those of a large one: enough for `VecEnv` to read each battle ahead of its
/// step, and for its threads to write straight into the caller's buffers.
const LARGE_ENV: (usize, usize) = (1024, 50);

/// What a uniform draw seldom puts together: moves, abilities and items that
/// change the order of the turn, a target, a type or what may be chosen.
/// In half of the `any` teams, each move, ability and item comes from these
/// lists half of the time.
const MOVES: &[&str] = &[
    "After You",
    "Ally Switch",
    "Baton Pass",
    "Curse",
    "Disable",
    "Dragon Darts",
    "Encore",
    "Focus Punch",
    "Follow Me",
    "Grassy Glide",
    "Gravity",
    "Imprison",
    "Instruct",
    "Metal Burst",
    "Order Up",
    "Quash",
    "Quiver Dance",
    "Rage Powder",
    "Revival Blessing",
    "Round",
    "Shed Tail",
    "Skill Swap",
    "Sky Drop",
    "Snipe Shot",
    "Soak",
    "Surf",
    "Tailwind",
    "Taunt",
    "Throat Chop",
    "Transform",
    "Trick Room",
    "Trick-or-Treat",
    "U-turn",
];
const ABILITIES: &[&str] = &[
    "Color Change",
    "Commander",
    "Dancer",
    "Emergency Exit",
    "Illusion",
    "Imposter",
    "Magic Bounce",
    "Mycelium Might",
    "Neutralizing Gas",
    "Prankster",
    "Protean",
    "Quick Draw",
    "Shadow Tag",
    "Stall",
    "Storm Drain",
    "Symbiosis",
    "Trace",
];
const ITEMS: &[&str] = &[
    "Booster Energy",
    "Choice Scarf",
    "Custap Berry",
    "Eject Button",
    "Eject Pack",
    "Lagging Tail",
    "Mirror Herb",
    "Quick Claw",
    "Red Card",
    "Room Service",
    "White Herb",
];

struct Args {
    formats: Vec<Format>,
    battles: u64,
    envs: u64,
    seed: u64,
    threads: usize,
    show: Option<String>,
}

impl Args {
    fn read() -> Args {
        let mut given: BTreeMap<String, String> = BTreeMap::new();
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            let value = args.next().unwrap_or_else(|| panic!("{name} needs a value"));
            given.insert(name, value);
        }
        let mut take = |name: &str| given.remove(name);
        let number = |text: Option<String>, default: u64| text.map_or(default, |t| t.parse().expect("a number"));
        let out = Args {
            formats: match take("--formats") {
                None => Format::presets().to_vec(),
                Some(ids) => {
                    ids.split(',').map(|id| Format::by_id(id).unwrap_or_else(|| panic!("no format {id:?}"))).collect()
                }
            },
            battles: number(take("--battles"), 1500),
            envs: number(take("--envs"), 8),
            seed: number(take("--seed"), 1),
            threads: number(take("--threads"), 1).max(1) as usize,
            show: take("--show"),
        };
        assert!(given.is_empty(), "unknown options: {given:?}");
        out
    }
}

/// FNV-1a, a word at a time.
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf2_9ce4_8422_2325)
    }
    fn add(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn of(words: impl IntoIterator<Item = u64>) -> u64 {
        let mut h = Hash::new();
        words.into_iter().for_each(|w| h.add(w));
        h.0
    }
}

fn pick<T: Copy>(rng: &mut BattleRng, list: &[T]) -> T {
    list[rng.random(list.len() as u32) as usize]
}

/// Up to `max` in each stat and `total` in all, the stats in random order.
fn spread(rng: &mut BattleRng, max: u32, total: u32) -> Stats<u8> {
    let mut stats = Stats::splat(0u8);
    let mut left = total;
    let mut order = Stat::ALL;
    rng.shuffle(&mut order);
    for stat in order {
        let points = rng.random(max.min(left) + 1);
        stats[stat] = points as u8;
        left -= points;
    }
    stats
}

/// Teams for the `any` battles: every species, ability, item and move there
/// is, legal together or not, as long as the engine accepts the team.
struct AnyTeams<'a> {
    format: &'a Format,
    moves: Vec<MoveId>,
    abilities: Vec<AbilityId>,
    items: Vec<ItemId>,
}

impl AnyTeams<'_> {
    fn new(format: &Format) -> AnyTeams<'_> {
        let dex = format.dex;
        AnyTeams {
            format,
            moves: MOVES.iter().filter_map(|n| dex.move_by_name(n)).collect(),
            abilities: ABILITIES.iter().filter_map(|n| dex.ability_by_name(n)).collect(),
            items: ITEMS.iter().filter_map(|n| dex.item_by_name(n)).collect(),
        }
    }

    fn set(&self, rng: &mut BattleRng, level: u8, special: bool) -> PokemonSet {
        let dex = self.format.dex;
        // Whether to draw from the lists above.
        let listed = |rng: &mut BattleRng| special && rng.random(2) == 0;
        let any = |rng: &mut BattleRng, len: usize| rng.random(len as u32) as u16;
        let mut moves: Vec<MoveId> = Vec::new();
        let count = if rng.random(8) == 0 { 1 + rng.random(3) as usize } else { 4 };
        while moves.len() < count {
            let id = if listed(rng) { pick(rng, &self.moves) } else { MoveId(any(rng, dex.moves.len())) };
            if !moves.contains(&id) {
                moves.push(id);
            }
        }
        let ability = if listed(rng) { pick(rng, &self.abilities) } else { AbilityId(any(rng, dex.abilities.len())) };
        let investment = match self.format.stat_system {
            StatSystem::EffortValues => Investment::Evs {
                evs: spread(rng, 252, 510),
                ivs: Stats::splat(if rng.random(4) == 0 { 0 } else { 31 }),
            },
            StatSystem::StatPoints => Investment::StatPoints(spread(rng, 32, 66)),
        };
        let mut set = PokemonSet::new(SpeciesId(any(rng, dex.species.len())))
            .with_level(level)
            .with_ability(ability)
            .with_nature(pick(rng, &Nature::ALL))
            .with_tera_type(pick(rng, &Type::TERA))
            .with_investment(investment)
            .with_moves(&moves);
        if rng.random(4) != 0 {
            let id = if listed(rng) { pick(rng, &self.items) } else { ItemId(any(rng, dex.items.len())) };
            set = set.with_item(id);
        }
        set
    }

    fn team(&self, rng: &mut BattleRng) -> Team {
        let size = self.format.team_size.1.min(6);
        for _ in 0..20_000 {
            let level = if rng.random(2) == 0 { 50 } else { 100 };
            let special = rng.random(2) == 0;
            let team = Team::new((0..size).map(|_| self.set(rng, level, special)).collect());
            if team.validate(self.format).is_ok() {
                return team;
            }
        }
        panic!("no team drawn for {}", self.format.id);
    }
}

/// Where a battle's teams come from.
struct Source<'a> {
    any: AnyTeams<'a>,
    legal: [TeamGenerator; 2],
}

impl Source<'_> {
    fn new(format: &Format) -> Source<'_> {
        let legal = Mode::ALL.map(|mode| TeamGenerator::new(format, mode).expect("a team generator"));
        Source { any: AnyTeams::new(format), legal }
    }

    fn teams(&self, kind: &str, seed: u64, rng: &mut BattleRng) -> [Team; 2] {
        if kind == "any" {
            return [self.any.team(rng), self.any.team(rng)];
        }
        let generator = &self.legal[(seed % 2) as usize];
        [0, 1].map(|side| generator.team(seed * 2 + side).expect("a legal team"))
    }
}

/// The log of an engine battle, which `rng` plays.
fn play(format: &Format, teams: [Team; 2], seed: u64, rng: &mut BattleRng, log: &mut String) {
    for (side, team) in teams.iter().enumerate() {
        for set in &team.sets {
            writeln!(log, "team {side} {set:?}").unwrap();
        }
    }
    let mut battle = match Battle::new(format.clone(), teams, BattleOptions::new(Seed::fast(seed))) {
        Ok(battle) => battle,
        Err(e) => return writeln!(log, "refused: {e}").unwrap(),
    };
    let mut seen = 0;
    while !battle.is_over() && battle.turn() < TURNS {
        for event in &battle.events()[seen..] {
            writeln!(log, "{event:?}").unwrap();
        }
        seen = battle.events().len();
        // (Both sides are asked at every stop, whether they have to answer
        // or not. Field by field: the order in `Debug` isn't the API.)
        for side in SideId::BOTH {
            write!(log, "{side:?} {:?}", battle.request(side)).unwrap();
            for slot in 0..format.active_per_side() {
                if let Some(r) = battle.active_request(side, slot) {
                    let flags = [r.trapped, r.maybe_trapped, r.maybe_disabled, r.maybe_locked, r.can_mega_evo];
                    write!(log, " | {:?} {:?}", flags.map(u8::from), r.can_terastallize).unwrap();
                    write!(log, " {:?}", r.moves).unwrap();
                }
            }
            log.push('\n');
        }
        for side in SideId::BOTH {
            let legal = battle.legal_actions(side);
            if legal.is_waiting() {
                continue;
            }
            writeln!(log, "{side:?} may {:?}", legal.joint()).unwrap();
            let choice = legal.sample(rng);
            writeln!(log, "{side:?} chooses {choice:?}").unwrap();
            if let Err(e) = battle.submit(side, choice) {
                return writeln!(log, "refused: {e}").unwrap();
            }
        }
    }
    for event in &battle.events()[seen..] {
        writeln!(log, "{event:?}").unwrap();
    }
    writeln!(log, "turn {} result {:?}", battle.turn(), battle.result()).unwrap();
}

/// A battle's log, and whether it panicked.
type Log = (String, bool);

/// What a panic said.
fn panic_text(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("a panic without a message")
}

fn engine_battle(source: &Source<'_>, kind: &str, seed: u64) -> Log {
    let mut log = String::new();
    let played = catch_unwind(AssertUnwindSafe(|| {
        let mut rng = BattleRng::new(Seed::fast(seed ^ 0x5eed_0000_0000));
        let teams = source.teams(kind, seed, &mut rng);
        play(source.any.format, teams, seed, &mut rng, &mut log);
    }));
    let panicked = played.is_err();
    if let Err(e) = played {
        writeln!(log, "panicked: {}", panic_text(&*e)).unwrap();
    }
    (log, panicked)
}

/// Environment `k`, whose number picks its settings: the logs of its battles.
fn env_battles(source: &Source<'_>, k: u64, seed: u64) -> Vec<Log> {
    let format = source.any.format;
    // Two in eight are large, with a thread each for half of the battles.
    let (battles, steps) = if k % 4 == 1 { LARGE_ENV } else { ENV };
    let preview = format.team_preview != TeamPreview::None;
    let mut rng = BattleRng::new(Seed::fast(seed ^ 0xe4_0000_0000));
    let pairs = (0..battles as u64).map(|i| {
        let kind = if (i / 2) % 2 == 0 { "legal" } else { "any" };
        Arc::new(source.teams(kind, (seed << 10) + i, &mut rng).map(TeamSheet::new))
    });
    let mut config = EnvConfig::new(format.clone(), battles, Teams::Pairs(pairs.collect()));
    config.seed = seed;
    config.opponent = Opponent::External.into();
    config.max_turns = Some(TURNS);
    config.hp = if k % 2 == 0 { HpReport::Percent } else { HpReport::Exact };
    config.masks = if k / 2 % 2 == 0 { MaskLayout::Factored } else { MaskLayout::Joint };
    config.autoreset = if k / 4 % 2 == 0 { Autoreset::NextStep } else { Autoreset::SameStep };
    config.switch_by = if k % 5 == 4 { SwitchBy::Position } else { SwitchBy::Row };
    config.randomize_sides = k % 3 == 1;
    config.series = (preview && k % 7 == 6).then_some(3);
    config.ots = if preview && config.series.is_none() && k % 3 != 0 { 0.5 } else { 0.0 };
    let (last, series) = (config.autoreset == Autoreset::SameStep, config.series.is_some());
    let env = VecEnv::new(config, 1 + (k % 2) as usize).expect("an environment");
    let mut out = StepBuffers::with(env.shape(), last, series);
    let actions = vec![RANDOM_ACTION; battles * 2 * env.actions_per_player()];
    let mut logs = vec![(String::new(), false); battles];
    env.reset(Some(seed), &mut out.as_out()).expect("a reset");
    for step in 0..steps {
        for (i, (log, _)) in logs.iter_mut().enumerate() {
            env_row(log, step, (i, battles), &out);
        }
        env.step(&actions, &mut out.as_out()).expect("a step");
        for error in env.take_errors() {
            logs[error.battle].1 = true;
            writeln!(logs[error.battle].0, "step {step} failed: {}", error.message).unwrap();
        }
    }
    logs
}

/// What a step wrote for battle `i.0` of `i.1`, a few fields to a line. The
/// observations and the masks are hashed.
fn env_row(log: &mut String, step: usize, i: (usize, usize), out: &StepBuffers) {
    /// The battle's part of a buffer.
    fn part<T>(buffer: &[T], (i, battles): (usize, usize)) -> &[T] {
        let width = buffer.len() / battles;
        &buffer[i * width..][..width]
    }
    let floats = |b: &[f32]| Hash::of(part(b, i).iter().map(|x| u64::from(x.to_bits())));
    let bits = |b: &[bool]| Hash::of(part(b, i).iter().map(|&x| u64::from(x)));
    writeln!(log, "step {step} episode {:?} side {:?}", part(&out.episode, i), part(&out.agent_side, i)).unwrap();
    writeln!(log, "step {step} observation {:016x}", floats(&out.obs)).unwrap();
    writeln!(log, "step {step} masks {:016x} {:?}", bits(&out.masks), part(&out.min_switches, i)).unwrap();
    writeln!(log, "step {step} asks {:?} {:?}", part(&out.needs_action, i), part(&out.status, i)).unwrap();
    writeln!(
        log,
        "step {step} reward {:?} ended {:?} {:?} reason {:?} winner {:?} series {:?}",
        part(&out.reward, i),
        part(&out.terminated, i),
        part(&out.truncated, i),
        part(&out.end_reason, i),
        part(&out.winner, i),
        part(&out.series, i),
    )
    .unwrap();
    if !out.final_obs.is_empty() {
        writeln!(
            log,
            "step {step} last observation {:016x} {:?} {:?} {:?}",
            floats(&out.final_obs),
            part(&out.final_episode, i),
            part(&out.final_turns, i),
            part(&out.final_series, i),
        )
        .unwrap();
    }
}

fn main() {
    let args = Args::read();
    let sources: Vec<Source<'_>> = args.formats.iter().map(Source::new).collect();
    let id = |s: usize| args.formats[s].id;

    if let Some(key) = &args.show {
        let parts: Vec<&str> = key.split(':').collect();
        let s = args.formats.iter().position(|f| f.id == parts[1]).expect("the key's format");
        let number = |k: usize| parts[k].parse::<u64>().expect("a number in the key");
        let (log, _) = if parts[0] == "battle" {
            engine_battle(&sources[s], parts[2], number(3))
        } else {
            env_battles(&sources[s], number(2), args.seed + number(2)).swap_remove(number(3) as usize)
        };
        print!("{log}");
        return;
    }

    // A battle that panics is counted, and `--show` prints what it said.
    std::panic::set_hook(Box::new(|_| {}));
    // The work, in pieces: 50 battles, or an environment.
    const PIECE: u64 = 50;
    let mut work: Vec<(usize, &str, u64)> = Vec::new();
    for s in 0..sources.len() {
        work.extend((0..args.envs).map(|k| (s, "env", k)));
        for kind in ["any", "legal"] {
            work.extend((0..args.battles).step_by(PIECE as usize).map(|first| (s, kind, first)));
        }
    }
    let (next, lines) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|scope| {
        for _ in 0..args.threads {
            scope.spawn(|| {
                while let Some(&(s, kind, first)) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut text = String::new();
                    let mut line = |key: String, (log, panicked): Log| {
                        let hash = Hash::of(log.bytes().map(u64::from));
                        writeln!(text, "{key} {hash:016x}{}", if panicked { " panicked" } else { "" }).unwrap();
                    };
                    if kind == "env" {
                        // (`VecEnv` catches its battles' panics: this is
                        // one outside of them, which ends the comparison.)
                        let play = AssertUnwindSafe(|| env_battles(&sources[s], first, args.seed + first));
                        let logs = catch_unwind(play).unwrap_or_else(|e| {
                            eprintln!("env:{}:{first} panicked: {}", id(s), panic_text(&*e));
                            std::process::exit(101)
                        });
                        logs.into_iter().enumerate().for_each(|(i, l)| line(format!("env:{}:{first}:{i}", id(s)), l));
                    } else {
                        for k in first..(first + PIECE).min(args.battles) {
                            let seed = args.seed + k;
                            line(format!("battle:{}:{kind}:{seed}", id(s)), engine_battle(&sources[s], kind, seed));
                        }
                    }
                    lines.lock().unwrap().insert((s, kind, first), text);
                }
            });
        }
    });
    for text in lines.into_inner().unwrap().values() {
        print!("{text}");
    }
}

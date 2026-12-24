//! Same inputs, same battle: the core reproducibility guarantee.

mod common;

use common::{new_battle, play_random};
use pikapro::testing::sample_team;
use pikapro::{Battle, BattleOptions, BattleRng, Format, Seed, SideId, Team};

fn run(format: Format, seed: u64, policy: u64) -> Battle {
    let mut battle = new_battle(format, seed);
    play_random(&mut battle, policy);
    battle
}

#[test]
fn identical_inputs_give_identical_battles() {
    for format in Format::presets() {
        for seed in 0..20 {
            let a = run(format.clone(), seed, seed + 1000);
            let b = run(format.clone(), seed, seed + 1000);
            assert_eq!(a.events(), b.events(), "{} seed {seed}: event logs differ", format.id);
            assert_eq!(a.state(), b.state(), "{} seed {seed}: states differ", format.id);
            assert_eq!(a.result(), b.result());
        }
    }
}

/// `Battle::restart` over any battle leaves what `Battle::new` makes: every
/// field (compared by its `Debug` output), then the same battle.
#[test]
fn a_restarted_battle_is_a_new_one() {
    for format in Format::presets() {
        let mut old = new_battle(format.clone(), 0);
        for seed in 1..12u64 {
            // Another team than the last battle's, some without events.
            let mut team = sample_team(format);
            team.sets.rotate_left(seed as usize % 5);
            let teams = [sample_team(format), team];
            let options = BattleOptions { log_events: seed % 4 != 0, ..BattleOptions::new(Seed::fast(seed)) };
            let mut new = Battle::new(format.clone(), teams.clone(), options).unwrap();
            old.restart([&teams[0], &teams[1]], options).unwrap();
            assert_eq!(format!("{old:?}"), format!("{new:?}"), "{} seed {seed}", format.id);
            // Over a battle just begun, one under way and one that ended.
            for _ in 0..seed % 3 * 40 {
                let Some(side) = SideId::BOTH.into_iter().find(|&s| !new.legal_actions(s).is_waiting()) else { break };
                let choice = new.legal_actions(side).sample(&mut BattleRng::new(Seed::fast(seed)));
                assert_eq!(old.submit(side, choice), new.submit(side, choice));
            }
            assert_eq!(format!("{old:?}"), format!("{new:?}"), "{} seed {seed}", format.id);
        }
    }
}

/// A team the format refuses leaves the battle as it was.
#[test]
fn a_refused_restart_changes_nothing() {
    let mut battle = run(Format::gen9_doubles(), 3, 4);
    let before = format!("{battle:?}");
    let (good, empty) = (sample_team(battle.format()), Team::new(Vec::new()));
    assert!(battle.restart([&good, &empty], BattleOptions::new(Seed::fast(5))).is_err());
    assert_eq!(format!("{battle:?}"), before);
}

#[test]
fn different_seeds_diverge() {
    let format = Format::gen9_doubles();
    let a = run(format.clone(), 1, 7);
    let b = run(format, 2, 7);
    assert_ne!(a.events(), b.events());
}

#[test]
fn clone_is_an_independent_snapshot() {
    let original = new_battle(Format::gen9_vgc(), 5);
    let mut copy = original.clone();
    play_random(&mut copy, 1);
    assert!(copy.is_over());
    assert_eq!(original.state(), new_battle(Format::gen9_vgc(), 5).state());

    // Two clones fed the same choices stay identical.
    let (mut a, mut b) = (original.clone(), original);
    play_random(&mut a, 3);
    play_random(&mut b, 3);
    assert_eq!(a.events(), b.events());
}

#[test]
fn fork_changes_future_randomness_only() {
    let base = new_battle(Format::gen9_doubles(), 11);
    let forked = base.fork(Seed::fast(12345));
    assert_eq!(base.state(), forked.state());
    let (mut a, mut b) = (base, forked);
    play_random(&mut a, 9);
    play_random(&mut b, 9);
    assert_ne!(a.events(), b.events());
}

#[test]
fn event_logging_does_not_change_the_simulation() {
    use pikapro::BattleOptions;
    use pikapro::testing::sample_team;
    let format = Format::gen9_vgc();
    let teams = || [sample_team(&format), sample_team(&format)];
    let mut logged = Battle::new(format.clone(), teams(), BattleOptions::new(Seed::fast(3))).unwrap();
    let mut silent = Battle::new(format.clone(), teams(), BattleOptions::new(Seed::fast(3)).without_events()).unwrap();
    play_random(&mut logged, 4);
    play_random(&mut silent, 4);
    assert_eq!(logged.state(), silent.state());
    assert!(silent.events().is_empty());
}

#[test]
fn showdown_rng_backend_is_deterministic() {
    use pikapro::BattleOptions;
    use pikapro::testing::sample_team;
    let format = Format::gen9_singles();
    let make = || {
        let teams = [sample_team(&format), sample_team(&format)];
        let opts = BattleOptions::new(Seed::ShowdownGen5([1, 2, 3, 4]));
        let mut b = Battle::new(format.clone(), teams, opts).unwrap();
        play_random(&mut b, 1);
        b
    };
    assert_eq!(make().events(), make().events());
}

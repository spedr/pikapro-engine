"""Random legal teams (pikapro-teams) from Python and in pools."""

import numpy as np
import pytest

import pikapro
import pikapro.rl as rl
from conftest import FORMATS, play_random

MODES = ["uniform", "sets"]


@pytest.mark.parametrize("mode", MODES)
def test_random_teams_are_legal_and_deterministic(format_id, mode):
    teams = [pikapro.random_team(format_id, mode, seed) for seed in range(2_500_000, 2_500_006)]
    for t in teams:
        # A random battle's sets are Showdown's generator's: not validated.
        if format_id.startswith("gen9random") and mode == "sets":
            break
        assert pikapro.validate(t, format_id) == [], t
        assert pikapro.validate(pikapro.pack(t, format_id), format_id) == []
    assert teams[0] == pikapro.random_team(format_id, mode, 2_500_000)
    assert len(set(teams)) == len(teams)
    packed = pikapro.random_team(format_id, mode, 2_500_000, packed=True)
    assert "\n" not in packed and pikapro.export(packed, format_id) == pikapro.export(teams[0], format_id)


@pytest.mark.parametrize("mode", MODES)
def test_battles_on_random_teams_complete(format_id, mode):
    rt = pikapro.RandomTeams(format_id, mode)
    for seed in range(2_500_100, 2_500_104):
        b = pikapro.Battle(format_id, rt.pair(seed), seed=seed)
        play_random(b, pikapro.RandomPolicy(seed))
        assert b.over and b.result is not None


def test_options():
    rt = pikapro.RandomTeams("gen9singles", "uniform", level=80, team_size=3, spreads="showdown")
    t = rt.team(2_500_200)
    assert t.count("Level: 80") == 3 and pikapro.validate(t, "gen9singles") == []
    only = ["Garchomp", "Pikachu", "Snorlax", "Gengar", "Dragonite", "Tyranitar"]
    t = pikapro.random_team("gen9singles", "uniform", 2_500_201, species=only)
    b = pikapro.Battle("gen9singles", [t, t])
    assert {mon.species for mon in b.state().sides[0].team} <= set(only)
    with pytest.raises(ValueError, match="mode"):
        pikapro.RandomTeams("gen9vgc", "random")
    with pytest.raises(ValueError, match="unknown species"):
        pikapro.RandomTeams("gen9vgc", species=["Missingno"])
    with pytest.raises(ValueError):
        pikapro.RandomTeams("gen9vgc", team_size=9)
    # A random battle's sets are Showdown's generator's, which takes none.
    with pytest.raises(ValueError, match="no options"):
        pikapro.RandomTeams("gen9randombattle", "sets", level=50)


def test_validate_reports_problems():
    t = pikapro.random_team("championsvgc", "sets", 2_500_300)
    # Six copies of one set break Species Clause and Item Clause.
    first = t.strip().split("\n\n")[0]
    problems = pikapro.validate("\n\n".join([first] * 6), "championsvgc")
    assert problems and any("Species Clause" in p for p in problems)


def test_pool_draws_fresh_teams_per_episode():
    fmt = "gen9vgc"
    rt = pikapro.RandomTeams(fmt, "sets")
    pool = pikapro.BattlePool(fmt, rt, n=4, seed=2_500_400, threads=2, log=True, autoreset=None)
    seeds = pool.seeds()
    teams = [pool.battle(i).teams() for i in range(4)]
    for i in range(4):
        assert teams[i] == rt.pair(int(seeds[i]))
    assert len({t[0] for t in teams}) == 4
    while not all(pool.battle(i).over for i in range(4)):
        pool.step(pool.sample_random())
    # A pool battle is Battle(format, teams, seed) with its episode's teams.
    b = pikapro.Battle(fmt, pool.battle(2).teams(), seed=int(seeds[2]))
    assert b.teams() == teams[2]
    with pytest.raises(ValueError, match="RandomTeams for gen9vgc"):
        pikapro.BattlePool("championsvgc", rt, n=1)


@pytest.mark.parametrize("mode", MODES)
def test_pool_battles_on_random_teams_complete(mode):
    for fmt in FORMATS:
        pool = pikapro.BattlePool(fmt, pikapro.RandomTeams(fmt, mode), n=8, seed=2_500_500, threads=3)
        r = pool.play_random(24)
        assert r["battles"] == 24 and r["p1_wins"] + r["p2_wins"] + r["ties"] == 24
        # Stepping from Python too, with the numpy policy.
        rng = np.random.default_rng(0)
        before = pool.finished()["battles"]
        while pool.finished()["battles"] < before + 8:
            status, _, _, _ = pool.step(pikapro.sample_slots(pool, rng))
            assert not (status == -1).any()


def test_pool_on_random_teams_is_independent_of_threads():
    fmt = "championsvgc"
    rt = pikapro.RandomTeams(fmt, "uniform")
    results = []
    for threads in (1, 4):
        pool = pikapro.BattlePool(fmt, rt, n=6, seed=2_500_600, threads=threads)
        for _ in range(40):
            pool.step(pool.sample_random())
        results.append((pool.state(), pool.finished()))
    for x, y in zip(results[0][0], results[1][0]):
        np.testing.assert_array_equal(x, y)
    assert results[0][1] == results[1][1]


def test_impossible_options_are_errors():
    for mode in MODES:
        for level in (0, 101, 200):
            with pytest.raises(ValueError, match=f"level {level} is outside 1 to 100"):
                pikapro.RandomTeams("gen9vgc", mode, level=level)
        legends = ["Kyogre", "Groudon", "Dialga", "Palkia", "Lugia", "Ho-Oh", "Mewtwo"]
        with pytest.raises(ValueError, match="restricted limit allow only 2"):
            pikapro.RandomTeams("gen9vgc", mode, species=legends)
    with pytest.raises(ValueError, match="Item Clause"):
        pikapro.RandomTeams("gen9vgc", "sets", items=["Leftovers"])
    # Every draw fails (no species learns the move): an error, not a panic.
    rt = pikapro.RandomTeams(
        "gen9singles", "uniform", team_size=4, species=["Kyogre", "Groudon", "Lugia", "Ho-Oh"], moves=["Spacial Rend"]
    )
    with pytest.raises(ValueError, match="no legal team"):
        rt.team(1)


def test_uniform_sets_go_without_items_when_none_is_free():
    rt = pikapro.RandomTeams("gen9vgc", "uniform", items=["Leftovers"])
    for seed in range(3):
        t = rt.team(seed)
        assert pikapro.validate(t, "gen9vgc") == [] and t.count("@ Leftovers") == 1
    t = pikapro.random_team("gen9vgc", "uniform", 1, items=[])
    assert pikapro.validate(t, "gen9vgc") == [] and "@" not in t


def test_regulations_validate_as_themselves():
    regs = {r["name"]: r for r in pikapro.regulations()}
    assert list(regs) == ["M-C", "M-D"]
    assert [r["name"] for r in regs.values() if r["current"]] == ["M-D"]
    assert regs["M-D"]["vgc"] == "gen9championsvgc2026regmd" and regs["M-D"]["banned"] == []
    assert len(regs["M-C"]["banned"]) == 36
    assert {"Cryogonal", "Tatsugiri", "Choice Band"} <= set(regs["M-C"]["banned"])
    # A regulation's Showdown ids are format ids everywhere; a best-of-3 id
    # validates as its VGC format.
    team = _mc_banned_team()
    for kind in ("vgc", "vgc_bo3", "bss"):
        assert any("Choice Band is banned" in p for p in pikapro.validate(team, regs["M-C"][kind]))
        assert pikapro.validate(team, regs["M-D"][kind]) == []
    assert pikapro.validate(team, "championsvgc") == []
    battle = pikapro.Battle(regs["M-C"]["vgc"], [pikapro.sample_team("championsvgc")] * 2, seed=1)
    assert battle.space.size == pikapro.ActionSpace("championsvgc").size


def _mc_banned_team():
    """The sample team with a Choice Band: legal in Reg M-D, banned in Reg M-C."""
    team = pikapro.sample_team("championsvgc").strip().split("\n\n")
    head = team[0].split("\n")
    head[0] = head[0].split(" @ ")[0] + " @ Choice Band"
    return "\n\n".join(["\n".join(head)] + [s for s in team[1:] if "Choice Band" not in s])


def test_objects_carry_their_regulation():
    """`format` is an id that reads back as the same regulation, and
    `regulation` names it, on a battle, a pool and a team generator."""
    mc = "gen9championsvgc2026regmc"
    team = pikapro.sample_team("championsvgc")
    for fmt, expected, reg in (
        ("championsvgc", "championsvgc", "M-D"),
        ("gen9championsvgc2026regmd", "championsvgc", "M-D"),
        (mc, mc, "M-C"),
        ("gen9championsbssregmc", "gen9championsbssregmc", "M-C"),
        ("gen9vgc", "gen9vgc", None),
    ):
        same = team if reg else pikapro.sample_team(fmt)
        b = pikapro.Battle(fmt, [same, same], seed=1)
        assert (b.format, b.regulation) == (expected, reg), fmt
        assert pikapro.Battle(b.format, [same, same], seed=1).regulation == reg
        assert repr(b).startswith(f'Battle("{expected}"')
        pool = rl.TeamPool([same], fmt)
        assert (pool.format, pool.regulation, len(pool)) == (expected, reg, 1), fmt
        rt = pikapro.RandomTeams(fmt, "sets")
        assert (rt.format, rt.regulation) == (expected, reg), fmt
        assert pikapro.RandomTeams(rt.format, "sets").regulation == reg
    # A pool validates as its regulation.
    assert len(rl.TeamPool([_mc_banned_team()], mc)) == 0
    assert len(rl.TeamPool([_mc_banned_team()], "championsvgc")) == 1


def test_a_regulations_teams_are_refused_in_another_regulation():
    """A pool or generator of one regulation isn't played in another's
    environment (a pool of Reg M-D may hold what Reg M-C bans), and the
    message names both regulations."""
    mc = "gen9championsvgc2026regmc"
    md_pool = rl.TeamPool([_mc_banned_team()], "championsvgc")
    assert len(md_pool) == 1
    with pytest.raises(ValueError, match=r"championsvgc \(Reg M-D\) team pool in a championsvgc \(Reg M-C\)"):
        rl.VecEnv(mc, n=1, threads=1, teams=md_pool)
    with pytest.raises(ValueError, match=r"Reg M-D"):
        rl.VecEnv(mc, n=1, threads=1, teams=[md_pool, md_pool])
    with pytest.raises(ValueError, match=r"Reg M-C\) team pool in a championsvgc \(Reg M-D\)"):
        rl.VecEnv("championsvgc", n=1, threads=1, teams=rl.TeamPool([pikapro.sample_team("championsvgc")], mc))
    with pytest.raises(ValueError, match=r"RandomTeams for championsvgc \(Reg M-D\) in a championsvgc \(Reg M-C\)"):
        rl.VecEnv(mc, n=1, threads=1, teams=pikapro.RandomTeams("championsvgc", "sets"))
    with pytest.raises(ValueError, match=r"RandomTeams for championsvgc \(Reg M-C\) in a championsvgc \(Reg M-D\) pool"):
        pikapro.BattlePool("championsvgc", pikapro.RandomTeams(mc, "sets"), 1)
    # The same regulation, by either of its ids, is accepted.
    rl.VecEnv("gen9championsvgc2026regmd", n=1, threads=1, teams=md_pool)
    rl.VecEnv(mc, n=1, threads=1, teams=pikapro.RandomTeams(mc, "sets"))


def test_reg_mb_is_refused_with_the_reason_everywhere():
    team = pikapro.sample_team("championsvgc")
    for make in (
        lambda f: pikapro.Battle(f, [team, team], seed=1),
        lambda f: pikapro.validate(team, f),
        lambda f: rl.TeamPool([team], f),
        lambda f: pikapro.RandomTeams(f, "sets"),
        lambda f: rl.VecEnv(f, n=1, threads=1),
    ):
        for fmt in ("gen9championsvgc2026regmb", "gen9championsvgc2026regmbbo3"):
            why = "Reg M-B runs on Showdown's frozen `championsregmb` mod"
            with pytest.raises(ValueError, match=f'unsupported format "{fmt}": {why}'):
                make(fmt)


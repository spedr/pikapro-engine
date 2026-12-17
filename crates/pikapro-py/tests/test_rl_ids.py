"""The ``basic_ids`` observation: ``basic`` followed by identity tokens.

Checked here from Python: its layout and metadata, that its first values
are ``basic``'s bit for bit, and that every token names what the player's
:class:`pikapro.rl.BattleView` shows (species, ability, item, moves, active
slots), through ``pikapro.names``. The Rust tests
(``crates/pikapro-rl/src/encode/tests.rs``) check the tokens against the
teams themselves.
"""

from __future__ import annotations

import numpy as np
import pytest

import pikapro
import pikapro.rl as rl

SEED = 4_610_000
FORMATS = ["championsvgc", "gen9vgc", "gen9singles"]


def play(env, steps, seed=SEED):
    """Steps ``env`` with random actions for both players, yielding after
    each step."""
    rng = np.random.default_rng(seed)
    out = env.reset(seed=seed)
    yield out
    for _ in range(steps):
        out = env.step(env.sample_actions(rng, (0, 1)))
        yield out


def test_layout_and_metadata():
    basic = rl.VecEnv("championsvgc", n=2, seed=SEED, observation="basic")
    ids = rl.VecEnv("championsvgc", n=2, seed=SEED, observation="basic_ids", opponent="external")
    info, b = ids.observation, basic.observation
    assert info["kind"] == "basic_ids" and info["id_start"] == b["size"] == 1688
    assert info["size"] == 1688 + 12 * 7 + 2 * 2
    assert info["columns"][: b["size"]] == b["columns"]
    assert info["columns"][info["id_start"]] == "own0.species_id"
    assert info["columns"][-1] == "foe_side.slot1_row"
    assert len(set(info["columns"])) == info["size"]
    assert info["id_tokens"] == {"pad": 0, "unknown": 1, "none": 2, "offset": 3}
    assert ids.reset(seed=SEED).obs.shape == (2, 2, info["size"])


@pytest.mark.parametrize("fmt", FORMATS)
def test_prefix_is_basic(fmt):
    kw = dict(n=6, seed=SEED, opponent="external")
    basic = rl.VecEnv(fmt, observation="basic", **kw)
    ids = rl.VecEnv(fmt, observation="basic_ids", **kw)
    start = ids.observation["id_start"]
    for a, b in zip(play(basic, 30), play(ids, 30)):
        np.testing.assert_array_equal(b.obs[..., :start], a.obs)
        tokens = b.obs[..., start:]
        assert (tokens >= 0).all() and (tokens == np.round(tokens)).all()


def _token(name, table, fmt, tokens):
    """The token of ``name`` (an id string) in ``table``."""
    names = [pikapro.to_id(n) for n in pikapro.names(table, fmt)]
    return names.index(name) + tokens["offset"]


@pytest.mark.parametrize("fmt", FORMATS)
def test_tokens_name_what_the_view_shows(fmt):
    env = rl.VecEnv(fmt, n=4, seed=SEED, observation="basic_ids", opponent="external")
    info = env.observation
    start, tok = info["id_start"], info["id_tokens"]
    names = {t: [pikapro.to_id(n) for n in pikapro.names(t, fmt)] for t in ("species", "abilities", "items", "moves")}

    def name(table, t):
        return names[table][int(t) - tok["offset"]]

    checked = 0
    for out in play(env, 40):
        for i in range(env.n):
            for p in range(2):
                v = env.view(i, p)
                ids = out.obs[i, p, start : start + 12 * 7].reshape(2, 6, 7)
                for side, mons in enumerate((v._team, v._foes)):
                    for r, m in enumerate(mons):
                        row = ids[side, r]
                        if m._m is None:
                            assert (row == tok["pad"]).all()
                            continue
                        checked += 1
                        assert name("species", row[0]) == m.species
                        if m.ability is None:
                            assert row[1] == tok["unknown"]
                        else:
                            assert name("abilities", row[1]) == m.ability
                        if m.item == "unknown_item":
                            assert row[2] == tok["unknown"]
                        elif m.item == "":
                            assert row[2] == tok["none"]
                        else:
                            assert name("items", row[2]) == m.item
                        known = [name("moves", t) for t in row[3:] if t >= tok["offset"]]
                        assert known == list(m.moves), (side, r, known, list(m.moves))
                slots = out.obs[i, p, start + 12 * 7 :].reshape(2, 2)
                for side, mons in enumerate((v._team, v._foes)):
                    for s in range(2):
                        want = next((m.row + 1 for m in mons if m._m is not None and m.active and m.slot == s), 0)
                        assert slots[side, s] == want, (side, s)
    assert checked > 100


def test_channel_session_takes_it():
    s = rl.ChannelSession("gen9championsvgc2026regmc", username="a", observation="basic_ids")
    assert s.observation["kind"] == "basic_ids" and s.observation["id_start"] == 1688
    assert s.observation["size"] == 1776 and s.observation["id_tokens"]["offset"] == 3

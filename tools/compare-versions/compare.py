#!/usr/bin/env python3
"""Compares this checkout's battles with another commit's.

    python3 tools/compare-versions/compare.py [BASE]    # BASE: main by default

Builds main.rs against both, plays the same random battles on each and
compares them. Exits with 0 if every battle is the same, with 1 and the first
line that differs if not, and with 2 if a build or a run fails. README.md has
the details.
"""

from __future__ import annotations

import argparse
import io
import os
import subprocess
import sys
import tarfile
from collections import Counter
from itertools import zip_longest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "compare-versions"
CRATES = ("pikapro", "pikapro-data", "pikapro-protocol", "pikapro-rl", "pikapro-teams", "pikapro-view")

MANIFEST = """\
[package]
name = "compare-versions"
version = "0.0.0"
edition = "2024"

[[bin]]
name = "compare-versions"
path = "{main}"

[dependencies]
{dependencies}

[workspace]

# A panic ends its battle, not the run.
[profile.release]
panic = "unwind"

# The debug assertions too: they run the long way next to each shortcut.
[profile.checks]
inherits = "release"
debug-assertions = true
overflow-checks = true
"""


def git(*args: str) -> bytes:
    return subprocess.run(["git", "-C", str(ROOT), *args], check=True, stdout=subprocess.PIPE).stdout


def base_tree(commit: str) -> Path:
    """The files of `commit`, unpacked once."""
    tree = WORK / commit
    if not (tree / "unpacked").exists():
        tree.mkdir(parents=True, exist_ok=True)
        with tarfile.open(fileobj=io.BytesIO(git("archive", commit))) as files:
            files.extractall(tree, filter="data")
        (tree / "unpacked").touch()
    return tree


def build(name: str, tree: Path, profile: str) -> Path:
    """The program built against the engine in `tree`."""
    crate = WORK / f"build-{name}"
    crate.mkdir(parents=True, exist_ok=True)
    dependencies = "\n".join(f'{c} = {{ path = "{(tree / "crates" / c).as_posix()}" }}' for c in CRATES)
    manifest = MANIFEST.format(main=(HERE / "main.rs").as_posix(), dependencies=dependencies)
    path = crate / "Cargo.toml"
    if not path.exists() or path.read_text(encoding="utf-8") != manifest:
        path.write_text(manifest, encoding="utf-8")
    print(f"building {name} ({tree})", file=sys.stderr)
    # In ROOT, so that both are built by the toolchain of this checkout.
    command = ["cargo", "build", "--quiet", "--profile", profile, "--manifest-path", str(path)]
    subprocess.run([*command, "--target-dir", str(crate / "target")], check=True, cwd=ROOT)
    suffix = ".exe" if os.name == "nt" else ""
    return crate / "target" / profile / f"compare-versions{suffix}"


def run(program: Path, args: list) -> list:
    out = subprocess.run([str(program), *map(str, args)], check=True, stdout=subprocess.PIPE).stdout
    return out.decode("utf-8").splitlines()


def around(line: str, start: int) -> str:
    """A long line from a little before `start`."""
    first = max(0, start - 80)
    return ("... " if first else "") + line[first : first + 240] + (" ..." if len(line) > first + 240 else "")


def show_difference(key: str, programs: dict, args: list) -> None:
    """The first line of battle `key`'s log that differs."""
    logs = [run(p, [*args, "--show", key]) for p in programs.values()]
    for number, pair in enumerate(zip_longest(*logs, fillvalue="(the log ends)"), 1):
        if pair[0] != pair[1]:
            print(f"\n{key}, line {number} of its log:")
            start = len(os.path.commonprefix(pair))
            for name, line in zip(programs, pair):
                print(f"  {name}: {around(line, start)}")
            return
    print(f"\n{key}: the same when played again (a result that isn't deterministic)")


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("base", nargs="?", default="main", help="the commit to compare with (default: main)")
    p.add_argument("--formats", help="format ids, separated by commas (default: every preset)")
    p.add_argument("--battles", type=int, default=1500, help="engine battles per format and kind of team (default: 1500)")
    p.add_argument("--envs", type=int, default=8, help="environments per format (default: 8)")
    p.add_argument("--seed", type=int, default=1, help="the first seed (default: 1); another one plays other battles")
    p.add_argument("--threads", type=int, default=os.cpu_count() or 1)
    p.add_argument("--checks", action="store_true", help="build with the debug assertions (several times slower)")
    p.add_argument("--show", type=int, default=3, metavar="N", help="how many of the differences to show (default: 3)")
    a = p.parse_args()

    if a.battles + a.envs <= 0:
        p.error("nothing to play")

    commit = git("rev-parse", "--verify", f"{a.base}^{{commit}}").decode().strip()
    profile = "checks" if a.checks else "release"
    programs = {
        "base": build("base", base_tree(commit), profile),
        "this": build("this", ROOT, profile),
    }
    args = ["--seed", a.seed] + (["--formats", a.formats] if a.formats else [])
    amount = ["--battles", a.battles, "--envs", a.envs, "--threads", a.threads]
    lines = {name: run(program, args + amount) for name, program in programs.items()}

    played, different, panicked = Counter(), Counter(), Counter()
    keys = []
    for base, this in zip_longest(lines["base"], lines["this"], fillvalue=""):
        key = (this or base).split()[0]
        what, format_id = key.split(":")[:2]
        group = (format_id, what)
        played[group] += 1
        panicked[group] += this.endswith("panicked")
        if base != this:
            different[group] += 1
            keys.append(key)
    print(f"{a.base} ({commit[:7]}) and this checkout, seeds from {a.seed}:")
    for group, count in played.items():
        result = f"{different[group]} DIFFERENT" if different[group] else "the same"
        note = f", {panicked[group]} panicked here" if panicked[group] else ""
        print(f"  {group[0]:<24} {count:>6} {'env ' if group[1] == 'env' else ''}battles: {result}{note}")
    # One of each group first: they may differ for different reasons.
    first = {tuple(k.split(":")[:2]): k for k in reversed(keys)}
    for key in list(dict.fromkeys([*first.values(), *keys]))[: a.show]:
        show_difference(key, programs, args)
    return 1 if keys else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as e:
        print(f"stopped: {' '.join(map(str, e.cmd))} exited with {e.returncode}", file=sys.stderr)
        sys.exit(2)

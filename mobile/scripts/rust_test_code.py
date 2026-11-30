#!/usr/bin/env python3
"""Take test-only Rust code out of the recorded-pass input tree (#2485).

`verify.attestation_removals()` removes whole paths, so it cannot see that a file
under a crate's `src/` is compiled only under `#[cfg(test)]`, or that a runtime
file's change sits inside its `#[cfg(test)] mod` block. `normalize` does both on
the temporary index that `verify_record.input_tree` and
`VerificationRun._attestation_tree` build, after the path removals:

- a file that is wholly test-gated is dropped from the index. "Wholly
  test-gated" is `limerick/scripts/rust-test-only.py`'s `whole_file_gated`: the
  file starts with `#![cfg(test)]`, or every declaration of it in its parent
  modules carries `#[cfg(test)]`, searched transitively upward. A `#[path]`
  attribute or an `include!` of a Rust file anywhere in the crate switches this
  off for the whole crate, because either can compile a file under a name the
  parent search does not see;
- in every other file, each outermost `#[cfg(test)] mod name { ... }` block (or
  `#[cfg(test)] mod name;` declaration) that sits on its own lines is cut out,
  with the blank lines just above it, and the file's blob is replaced by the
  result. What remains is the code a non-test build compiles, so an edit
  confined to a test module leaves the file's blob, and the tree, as it was.
  Adding or removing the gate itself changes what remains, so it counts. Line
  numbers of code after a cut block shift, which only moves `line!()`-style
  output.

Crates in `verify.GATE_TESTED_CRATES` are left alone: the Mac gate runs their
`cargo test`, so their test code is an input. Anything unsure (an unparseable
file, a test module that shares a line with other code, a gate that is not
exactly `#[cfg(test)]`) stays as it is, an app input. The result is a pure
function of the index's contents, so both sides of the TestFlight comparison,
which recomputes the last delivered tag's tree from its commit, agree.

The index's blobs are rewritten, so the resulting tree is a fingerprint, not a
checkout of anything.
"""

from __future__ import annotations

import functools
import importlib.util
import posixpath
import re
import subprocess
import tempfile
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

CLASSIFIER = Path(__file__).resolve().parents[2] / "limerick" / "scripts" / "rust-test-only.py"
CRATES_DIR = "limerick/crates"
CRATE_FILE = re.compile(r"limerick/crates/([^/]+)/(src/.+\.rs|build\.rs)")
ROOT_FILES = {"lib.rs", "main.rs", "build.rs"}
# Text that can compile a Rust file under a name the parent-module search does
# not see: a `#[path = ".."]` (or `cfg_attr(.., path = "..")`) attribute or an
# `include!`. Matched on the raw text (comments and strings included), so it
# only ever errs toward keeping a file as an input.
PATH_REDIRECT = re.compile(r"#\s*!?\s*\[[^\]]*\bpath\s*=|\binclude\s*!")
# `include_str!("x.rs")` embeds a file's text in the build, so that file is an input.
EMBEDDED_RUST = re.compile(r"\binclude_(?:str|bytes)\s*!\s*\(\s*\"([^\"]*\.rs)\"")
MENTIONS_TEST_CFG = re.compile(r"cfg\s*\(\s*test\s*\)")
REGULAR_MODES = {"100644", "100755"}


def load_classifier() -> Any:
    spec = importlib.util.spec_from_file_location("rust_test_only", CLASSIFIER)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {CLASSIFIER}")
    module: Any = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    # The classifier masks a file once per child that names it as a parent.
    module.mask = functools.cache(module.mask)
    return module


def cut_test_modules(src: str, classifier: Any) -> str:
    """`src` without its own-line `#[cfg(test)] mod` blocks, or `src` if unsure."""

    if not MENTIONS_TEST_CFG.search(src):
        return src
    try:
        masked = classifier.mask(src)
    except classifier.Unparseable:
        return src
    lines = src.split("\n")
    line_starts = [0]
    for line in lines[:-1]:
        line_starts.append(line_starts[-1] + len(line) + 1)

    def line_of(offset: int) -> int:
        return masked.count("\n", 0, offset)

    cut: list[tuple[int, int]] = []  # inclusive 0-based line ranges
    resume = 0  # offset past the last cut span: later matches inside it are nested
    for match in classifier.TEST_MOD.finditer(masked):
        if match.start() < resume:
            continue
        if match.group(2) == ";":
            end = match.end()
        else:
            depth, j = 1, match.end()
            while j < len(masked) and depth:
                depth += (masked[j] == "{") - (masked[j] == "}")
                j += 1
            if depth:
                return src  # unbalanced braces: leave the file alone
            end = j
        first, last = line_of(match.start()), line_of(end - 1)
        if masked[line_starts[first] : match.start()].strip():
            return src  # code shares the attribute's line
        line_end = line_starts[last] + len(lines[last])
        if masked[end:line_end].strip():
            return src  # code follows the closing brace
        cut.append((first, last))
        resume = end
    if not cut:
        return src
    drop: set[int] = set()
    for first, last in cut:
        drop.update(range(first, last + 1))
        above = first - 1
        while above >= 0 and not lines[above].strip() and above not in drop:
            drop.add(above)
            above -= 1
    return "\n".join(line for number, line in enumerate(lines) if number not in drop)


def _git(root: Path, env: Mapping[str, str], *args: str, data: bytes | None = None) -> bytes:
    return subprocess.run(
        ["git", *args], cwd=root, env=dict(env), input=data, check=True, capture_output=True
    ).stdout


def _index_blobs(root: Path, env: Mapping[str, str]) -> dict[str, tuple[str, str]]:
    listing = _git(root, env, "ls-files", "-s", "-z", "--", CRATES_DIR).decode("utf-8", "replace")
    blobs: dict[str, tuple[str, str]] = {}
    for entry in listing.split("\0"):
        if not entry:
            continue
        meta, _, path = entry.partition("\t")
        mode, oid, _stage = meta.split(" ")
        if mode in REGULAR_MODES:
            blobs[path] = (mode, oid)
    return blobs


def _read_blobs(root: Path, env: Mapping[str, str], oids: Sequence[str]) -> dict[str, str]:
    """Blob text by object id, through one `git cat-file --batch`."""

    unique = sorted(set(oids))
    raw = _git(root, env, "cat-file", "--batch", data="".join(f"{o}\n" for o in unique).encode())
    texts: dict[str, str] = {}
    position = 0
    for oid in unique:
        newline = raw.index(b"\n", position)
        _name, kind, size = raw[position:newline].decode().split(" ")
        if kind != "blob":
            raise RuntimeError(f"{oid} is a {kind}, not a blob")
        start = newline + 1
        texts[oid] = raw[start : start + int(size)].decode("utf-8", "replace")
        position = start + int(size) + 1
    return texts


def normalize(
    root: Path,
    env: Mapping[str, str],
    gate_tested_crates: Sequence[str],
) -> None:
    """Drop test-gated files and cut test modules in the index `env` names."""

    classifier = load_classifier()
    blobs = _index_blobs(root, env)
    by_crate: dict[str, dict[str, tuple[str, str]]] = {}
    for path, blob in blobs.items():
        match = CRATE_FILE.fullmatch(path)
        if match and match.group(1) not in gate_tested_crates:
            by_crate.setdefault(match.group(1), {})[path] = blob
    texts = _read_blobs(
        root, env, [blob[1] for files in by_crate.values() for blob in files.values()]
    )

    drops: list[str] = []
    rewrites: dict[str, str] = {}
    for files in by_crate.values():
        source = {path: texts[oid] for path, (_mode, oid) in files.items()}
        redirected = any(PATH_REDIRECT.search(text) for text in source.values())
        embedded = {
            posixpath.normpath(posixpath.join(posixpath.dirname(path), target))
            for path, text in source.items()
            for target in EMBEDDED_RUST.findall(text)
        }
        for path, text in source.items():
            name = path.rsplit("/", 1)[-1]
            if path in embedded:
                continue
            if (
                not redirected
                and name not in ROOT_FILES
                and classifier.whole_file_gated(path, source.get)
            ):
                drops.append(path)
            elif (cut := cut_test_modules(text, classifier)) != text:
                rewrites[path] = cut

    lines: list[str] = []
    for path in drops:
        mode, oid = blobs[path]
        lines.append(f"0 {'0' * len(oid)}\t{path}")
    if rewrites:
        with tempfile.TemporaryDirectory(prefix="rundale-cut-") as scratch:
            ordered = sorted(rewrites)
            names = []
            for number, path in enumerate(ordered):
                target = Path(scratch) / str(number)
                target.write_text(rewrites[path], encoding="utf-8")
                names.append(str(target))
            written = (
                _git(
                    root, env, "hash-object", "-w", "--stdin-paths", data="\n".join(names).encode()
                )
                .decode()
                .split()
            )
        for path, oid in zip(ordered, written, strict=True):
            lines.append(f"{blobs[path][0]} {oid}\t{path}")
    if lines:
        _git(root, env, "update-index", "--index-info", data=("\n".join(lines) + "\n").encode())

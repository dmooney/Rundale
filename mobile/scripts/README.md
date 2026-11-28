# Mobile verification runner

## Build and TestFlight commands

`just mobile-build` and `just testflight-update` invoke `release.py` to build the
Release iPhone app or verify, sign, and upload an internal beta. See the
[TestFlight runbook](../testflight.md) for prerequisites, dry-run usage, and
the remaining Apple processing/compliance step. Exercise the orchestration
without uploading using `python3 -m unittest discover -s mobile/scripts -p test_release.py`.

## Verification

The entry point is `just mobile-verify`, which runs `verify.py` from the
repository root. It runs the native mobile checks sequentially and writes
evidence under `mobile/.verification/`. It needs macOS with Xcode, XcodeGen,
and the pinned Rust toolchain with the iOS targets (see the
[mobile README](../README.md#build-and-run)). It is separate from `just verify`,
which runs the engine's checks and harness walkthrough.

## Swift style, warnings, and coverage

`--fast` starts with `install-swift-tools.sh`, which installs the pinned
SwiftLint and SwiftFormat release binaries (macOS or x86_64 Linux) after
checking their SHA-256, then runs `swiftlint lint --strict` and
`swiftformat --lint` over `mobile/`. The
Swift package suites build with `-warnings-as-errors` and
`--enable-code-coverage`. Each package's line coverage over its own `Sources/`
becomes a `<suite>-coverage` gate checked against
`mobile/coverage-baseline.json`. The policy and the lint exclusions are in
[Swift quality gates](../../docs/agent/swift-quality-gates.md).

`--fast` runs only those checks and the `RundaleKit`, `RundaleBridge`,
`LimerickEndpointKit`, and `RundaleSession` suites, with no Rust build, Xcode
project, or simulator, and runs on Linux as on macOS. It is CI's `Swift quality` job, on Linux, and a
quick local check. The phase gates run the package suites against Apple's
Foundation but not the style checks, which read only source text; `--smoke`
leaves out both, since CI's Linux job runs them on every pull request. Run
`--fast` with a phase gate to cover everything locally:

```sh
just mobile-verify --fast
```

## Phases

"Phase N" is product spec Milestone N. The spec's §17 table maps Milestones 4–7 to the
named GitHub milestones (Stability, Existing features usable, Full village, Release).

- `just mobile-verify --phase 1`, `--phase 2`, `--phase 3`, `--phase 4`, or
  `--phase 6` runs that implemented gate. Phases 4 and 6 run the earlier
  regression suites too; Phase 6 runs the living-world proofs after them and
  lists Phase 5 as non-blocking future work.
- `just mobile-verify` and `just mobile-verify --phase all` run Phases 1–4 and 6
  and report Phases 5 and 7 as non-blocking future work.
- `just mobile-verify --phase 5` and `--phase 7` report the selected phase as
  unavailable and exit nonzero until it is implemented.
- `--journeys auto|on|off|only` chooses whether the XCUITest journeys (the
  `RundaleUITests` bundle) run. `off` keeps every other suite (packages, the
  presenter and engine-scenario tests, Rust, packaging, the device build) and
  leaves the journeys out. `only` runs just the journeys, report-only: it exits 0
  and the result is in `verify.json` (the nightly `journeys` job). `auto`, the
  default, is `off` on a hosted runner, and on a Mac is `on` when the change
  against `origin/main` (committed, uncommitted and untracked) touches
  `mobile/Rundale/`, `mobile/RundaleUITests/` or `mobile/project.yml`, else `off`.
  RundaleSession and RundaleKit changes do not count: their rules have unit
  tests, and the nightly journeys catch any drift the next day (pass
  `--journeys on` for a presenter change that moves a view). The run prints
  `journeys <on|off>: <reason>` first, and the report and the stored pass record
  it with the suites that ran. A pass recorded with journeys off is a valid PR
  pass.
- `just mobile-verify --smoke` runs every gate of `--phase all` except the
  journeys: the unit test classes still run, and the one `SMOKE_UI_TESTS` journey
  (the app launches and shows its regions) stands in for them. It is CI's hosted
  pull-request gate. A smoke pass is never saved as a full pass.
- `--skip-time-sensitive` (with `--smoke`, `--phase 4`, or `--phase all`) adds
  `-skip-testing` for `TIME_SENSITIVE_TESTS` to the combined simulator run and
  reports them as one non-blocking skipped suite. Those tests depend on machine
  speed (real fixture timers, a slow mock racing Stop or a background, a
  wall-clock budget, layout settling within a polling window) and failed on the
  hosted runner (#2292), so every hosted run passes it and they run only in
  local runs. A full pass with it is still saved and recorded like any other
  (only its `verify.json` lists the skipped suite), so a recorded pass does not
  show whether these ran: never pass the flag locally, and run
  `just mobile-verify --phase all` on a Mac after changing what they test.

Phase 4 includes the earlier regression suites and native lifecycle/connectivity
recovery tests. Its physical sessions, accessibility judgment, and performance
budgets remain separate recorded gates. Simulator suites share compiled products
within each run while retaining separate result bundles.

Phase 1 includes the original interaction suite, the focused accessibility and
keyboard audit, automatic fixture streaming, and fixture history volume tests.
Pin the small iPhone simulator for the accessibility regression; a large-screen
pass alone does not cover the SE3 layout defect (carried to #2047).

Phase 2 adds the shared engine: the
`limerick-persistence` save-format and kernel save-lock tests (their save paths
and lock have Darwin-only code), a check that the FFI's dependency graph has no
desktop crates or desktop features (`limerick-core`/`limerick-inference`
`desktop`, `limerick-diagnostics` `github`), the device and simulator `LimerickMobileFFI.xcframework`, the
`RundaleBridge` and `LimerickEndpointKit` packages, and the Phase 2 and scene UI
suites with the engine lifecycle tests. Phase 3 adds the Phase 3 UI suite.

Phase 6 (Living world) adds one gate per living-world proof, from the
[Phase 6 test plan](../../docs/test-plans/phase-6-test-cases.md): memory, the
gossip fact's start and its spread, the task, weather behaviour and scheduled
movement. Each is a `cargo test -p limerick-mobile-ffi --features
living-world-pending` run of the cases in
`limerick/crates/limerick-mobile-ffi/src/tests/living_world.rs`, which drive the
shipped world through the C boundary with inference scripted at the Endpoint
(`LIVING_WORLD_PROOFS` in `verify.py` lists them). A proof whose issue is open
(#2197 gossip spread, #2308 task) fails until it lands. An
explicit `--phase 6` blocks on it; `--phase all` and `--smoke` report it as a
failed, non-blocking suite (details name the proof issue), so the recorded pass
and the nightly gate stay usable. A proof's PR makes its cases pass and sets its
`issue` to `None`, which makes the gate block everywhere. A pending proof whose
cases pass is itself a blocking failure (`landed_but_marked_pending`) until its
`issue` is set to `None`, so a landed proof cannot stay quietly non-blocking.

The other Rust crates' tests are not part of this gate: they build for the host,
not iOS, so CI runs them on Linux (`full-ci.yml`). There, `rust-mobile-build`
tests `limerick-core` in the portable `mobile` configuration the phone links and
`limerick-mobile-ffi` built on its own, and fails when either ignores a test it
does not name; the workspace nextest run covers the canonical tiny-world sheet
test (`limerick-engine --test world_sheet`).

## Options

The runner accepts these options:

```text
--phase 1-7|all
--fast
--project-spec PATH
--project PATH
--scheme NAME
--package-path PATH
--ui-tests-path PATH
--simulator UDID_OR_NAME
--device UDID
--live-endpoint
--soak
--performance
--development-team TEAM_ID
--configuration NAME
--report-dir PATH
--no-cache
--parallel-workers N
--command-timeout MINUTES
```

Simulator suites run with Xcode parallel testing on a developer Mac:
`xcodebuild` clones the selected simulator into `N` workers (default 6,
`RUNDALE_PARALLEL_WORKERS` or `--parallel-workers N`). `--parallel-workers 1`
runs serially (`-parallel-testing-enabled NO`). On a GitHub-hosted runner
(`GITHUB_ACTIONS=true`) the default is one worker and asking for more is an
error: parallel clones on that small shared VM raced the suites' fixed waits and
flaked a different test every night (#2301). The UI
tests share no state: each launches the app with its own launch arguments and a
fresh app container. Xcode distributes whole test classes across workers, so one
slow class sets a floor; split it to speed the run up. Physical-device runs are
never parallel.

Each build or test command stops after 30 minutes (`--command-timeout MINUTES`
or `RUNDALE_COMMAND_TIMEOUT_MINUTES`), and its failure starts with "timed out
after". GitHub's hosted macOS runner has far fewer cores than the Macs the
defaults were measured on, so CI's hosted gate and TestFlight's nightly gate use one worker
and a 100-minute limit.

A full or Phase 4 run (`--phase all` or `--phase 4`) does not run each phase's
simulator suite separately. It queues every suite without a cached pass and runs
them in one `xcodebuild` (`ios-simulator-combined-run`), so their classes share
one set of simulator clones and keep every worker busy. Each suite and its
`*-results` gate still pass or fail on their own test cases, read from the
combined result bundle, and each suite caches its own pass. A combined run that
exits nonzero fails every suite whose cases passed. Measured cold on an M5 Pro:
the five suites took 13.8 minutes run separately with 4 workers and 8 minutes
combined with 6, and the full gate 15.7 and 10.1 minutes.

### Recorded passes

The run takes that input tree before any suite starts and again at the end. If
the checkout differs at the end of the run from its start (a pull, branch switch
or edit mid-run) or either tree cannot be computed, the run fails with a
`checkout-stable` record and stores no pass, so a pass is never attested for a
tree the suites did not test; rerun on a stable checkout. Any non-fast run also
recomputes the suite-cache content key at the end and, if it moved, writes no
cache entries; a full pass whose attested tree is stable is still recorded then,
since it is keyed on the attested paths alone. A change reverted before the run
ends is not detected.

A full run (`--phase all`) that passes saves
`mobile/.verification/passes/<input tree>.json`, keyed by the git tree of the
tested inputs, limited to what a full run builds or reads
(`ATTESTATION_PATHSPECS`: `mobile/`, `mods/`, `limerick/crates`,
`limerick/testing`, the Cargo files, `limerick/config`, `rust-toolchain.toml`,
`.cargo/` and `bug-report/test/fixtures`), with
`ATTESTATION_IGNORED_PATHSPECS` removed: the cache's exclusions except the
coverage baseline, which a recorded pass is never re-checked against, plus the
verification tools (`verify.py`, `verify_record.py`, `record-ui-test.py`, `testflight_delivery.py`), which
their unit tests cover, and Cargo `tests/`, `benches/` and `examples/` directories of crates whose tests
the Mac gate does not run (`ATTESTATION_TEST_TARGET_PATHSPECS`; `limerick-persistence` and
`limerick-mobile-ffi` stay in). Test-only Rust code inside those crates' `src/` is
also left out (`rust_test_code.py`, run on the temporary index after the path removals by
both `verify_record.input_tree` and `VerificationRun._attestation_tree`): a file compiled only
under `#[cfg(test)]` is dropped, and each own-line `#[cfg(test)] mod` block is cut from its
file; code after a cut block shifts line numbers, which only moves panic locations. A `#[path]` attribute or `include!` anywhere in a crate, and a file named by `include_str!("x.rs")`, keep their files in; an
unparseable file, a gate other than exactly `#[cfg(test)]`, and a test module sharing a line
with code all stay as inputs. A `#[cfg(test)]` item that is not a `mod` (a `fn`, `use` or
`impl`) also stays in, as an edit to it counts as runtime. `release.py` stays in, since it writes Info.plist
settings into the app. The recorded-pass input tree excludes `AGENTS.md` files
at any depth. A merge
elsewhere in the repository therefore keeps a pass valid, and a squash merge
onto a `main` that moved still matches the PR's recorded pass. After pushing,
`just mobile-verify-record` (`verify_record.py record`) posts that tree as a
`mobile-verify` commit status on HEAD, and refuses if no pass matches HEAD's
tree, for example when the run included uncommitted or untracked inputs. CI's
"Recorded mobile-verify pass" job (`verify_record.py check --pr N`) looks for a
matching status on any commit of the PR, waiting up to two minutes, so the
suites run once per change instead of again in CI. When none turns up, for
example for a change made in a Linux cloud session, that job runs
`verify.py --smoke` on a hosted macOS runner and records nothing. Label the PR
`mobile-verify-full` before a push to have that job run the full gate with the
journeys (`--journeys on`, about 40 minutes there) and record its pass instead,
for example to prove a fix to the journeys before merge. The merge still uploads to
TestFlight; the TestFlight workflow's nightly run then runs the gate (`--journeys off`) on
`main` and records the pass, and its separate `journeys` job runs the XCUITest
journeys report-only (`verify_record.py check --latest` finds whether
`main`'s input tree already has one). When the PR's input tree
equals its base's, so the PR changes no app input (verification tools, CI, docs),
`check` exits 3 and the job passes with no pass recorded; on a push to `main`
the TestFlight workflow skips the upload the same way. A status the author
posts is their attestation that the full gate passed on that tree, not an
independent run; one CI posts follows its own run.

Set `RUNDALE_IOS_SIMULATOR` to pin the simulator used by release verification;
an explicit `--simulator` takes precedence. `--live-endpoint`, `--soak`, and
`--performance` are opt-in physical-iPhone suites and need `--device` (or
`RUNDALE_IOS_DEVICE`) with `--phase 4` or `all`. This avoids altering unrelated booted
simulators.

The path overrides are useful for fixtures and isolated test projects. The
simulator override accepts an available simulator UDID or name; otherwise the
runner chooses a booted, newest available iPhone simulator. The default report
directory is `mobile/.verification/`. Each run starts by deleting the Xcode
DerivedData, result bundles, Swift scratch directories and device inventories
earlier runs left there (each run writes its own under a timestamp, and nothing
reads an earlier run's); the reuse cache, recorded passes and logs stay. An
earlier run whose timestamp appears in a running process's command line is
kept: a run killed outright (SIGKILL) can leave its `xcodebuild` or `swift`
build running, and those commands name their run's output paths. A run holds
`.run.lock` in the report directory until its report is written, so a second
run sharing that directory exits with status 2 instead of deleting the first
run's build; use `--report-dir` to run two at once. Ctrl+C, SIGTERM and command
timeouts stop the command's whole process group, including descendants whose
parent already exited, with SIGKILL for any member that ignores SIGTERM, before
the lock is released.

## Reusing passes

A suite is not rerun when an earlier run passed it with identical inputs. The
cargo, Swift package, unsigned device build, and simulator xcodebuild suites
each have a key built from:

- the working tree, hashed as a git tree in a temporary index (tracked edits
  and untracked, non-ignored files count; committing identical content keeps
  the key; the real index is untouched);
- the ignored private Firebase configuration's digest;
- `xcodebuild -version`, `swift --version`, and the pinned Rust toolchain;
- the suite's own selection: command, test targets, configuration, and the
  simulator's runtime and device type.

Documentation that no gate reads is left out of the tree hash: `docs/`,
Markdown under `mobile/` and `endpoints/`, and the root `README.md`,
`LEARNINGS.md`, and agent guides. Rust crate Markdown stays in because some of
it is compiled with `include_str!`. So are this directory's own tests
(`test_*.py`, `fixtures/`), which CI's pytest runs and no gate reads.
`mobile/coverage-baseline.json` is left out
too: the coverage gate rechecks a reused package pass against the current
baseline.

Only passes are stored, under `mobile/.verification/cache/`. Failures, skips,
physical-device, soak, and performance suites always run. A reused suite is
reported as passed with `details.cache` naming the run, report, and log that
produced it, and the summary line counts reused suites. Because Phase 4 (and
`--phase all`) includes the earlier phases, it reruns only the suites whose
inputs changed. `--no-cache` reruns everything; if git or a toolchain probe is
unavailable, reuse is disabled for that run and the JSON report says why.

## Record one UI test

`record-ui-test.py` records one named XCUITest method and keeps the video,
Xcode result bundle, and combined log together:

```sh
python3 mobile/scripts/record-ui-test.py \
  --target RundaleUITests --class RundaleUITests \
  --method testReadingHistoryExposesNewTextAndReturnsToNewest \
  --simulator "Rundale Phase 1 Small iPhone" \
  --output mobile/.build/recordings/history-newest.mov
```

The simulator must match exactly one available iPhone UDID or name. The default
run uses `build-for-testing` once and then `test-without-building`; pass
`--reuse-build` to reuse derived data. The command returns the Xcode test status
and writes `history-newest.log` and `history-newest.xcresult` beside the video.
Use the same `--derived-data` directory for the first build and each reuse.
Test identifiers must resolve to one method in the target’s local Swift source.
Recording failures return nonzero; a failing test retains its own exit status.
Videos, logs, and xcresults are retained on failure and never overwritten.

## Inspect a streamed reply frame by frame

`stream-frames.swift` reads a recording from `record-ui-test.py` and checks
that streamed text rendered before the final frame. simctl writes a frame only
when the screen changes, so frame timestamps give the rendering cadence. Vision
text recognition reads each changed frame. A frame is provisional while the
speaker's row and the busy indicator are both on screen, and final once the
indicator is gone:

```sh
swift mobile/scripts/stream-frames.swift \
  mobile/.build/recordings/live-stream.mov mobile/.build/recordings/live-stream-frames \
  --speaker "Peig Hannigan" --busy "Having a think"
```

It writes `stream-frames.json` with the provisional text states (time and
character count), how long provisional text was visible, frames per second
while waiting and while streaming, and PNGs of each provisional state and the
first final frame. It exits nonzero unless provisional text preceded the final
frame. Reply text is not stored in the JSON. Simulator cadence reflects the
simulator's compositor and recorder, not a physical display.

UI tests can also read `uitest.transcriptTrace`, a UI-test-only element whose
value is a JSON array of every transcript-row state the presentation model
published (`row`, `kind`, `state`, `text`, `milliseconds`); the helpers are in
`mobile/RundaleUITests/TranscriptTrace.swift`. Use it for rows that change faster
than an XCUITest poll (a live reply provisional for a few hundred milliseconds, a
fixture chunk shown for 500 ms) and for rows a small screen scrolls out of the
virtualized transcript. It is stricter than on-screen counting, which misses
rows that have scrolled away, and it works on a physical device, where simctl
recording is not available. Keep on-screen queries for the newest row, the
header, and controls.

## Evidence and exit status

Each run emits:

- `verify.json`, the complete machine-readable report;
- `verify.junit.xml`, JUnit-compatible suite and case results;
- `summary.txt`, a concise human-readable summary that lists each failed simulator
  test's assertion message (file, line, and text) under its suite, so the CI log
  shows why a test failed without the result bundle;
- `failures/<run>/`, written when a simulator test fails: per failed test a
  `failure.md` digest, the failure screenshot, UI hierarchy and screen recording,
  plus the test runner's logs and crash reports; `summary.txt` names the paths; and
- `logs/<gate-id>.log`, preserving command output and gate reasons.

The JSON report separates `passed`, `failed`, `skipped`, `unavailable`, and
`not_automatable` counts. A required automated failure, required unavailable
dependency or device, or required blocked skip sets `blocking` and returns exit
status 1. Physical iPhone checks are recorded as required
`not_automatable` gates, so they remain visible without being claimed as
automated passes or causing a simulator-only run to fail.

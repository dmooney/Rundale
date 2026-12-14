# limerick-mobile-ffi — agent scope

The callback-free C boundary between the iPhone app and the shared engine: a
static library hosting `limerick_core::turn::TurnEngine` with host-supplied
inference. [README.md](README.md) documents the ABI, operations, and inference
protocol; keep it current with any boundary change. Mobile rules:
[mobile-architecture.md](../../../docs/agent/mobile-architecture.md).

## Commands

```sh
cargo test -p limerick-mobile-ffi                                  # C entry points vs the canonical world
cargo check -p limerick-core --no-default-features --features mobile  # portable surface (CI: rust-mobile-build)
bash mobile/scripts/build-rust-mobile.sh                           # device + simulator xcframework
just ios-sim-save-lock                                             # save-lock tests on the iOS Simulator (macOS)
```

## Traps

- **Thin boundary only.** No mobile-only turn loop, parser, prompt builder, or
  save store here; change the shared engine instead
  ([ADR-025](../../../docs/adr/025-mobile-runtime-on-shared-engine.md)).
- **Two copies of the header.** `include/limerick_mobile_ffi.h` is vendored
  into `mobile/RundaleBridge` beside its module map; change both together. A
  unit test fails if they drift.
- **Wire shapes are a contract with Swift.** Responses project onto the
  `RundaleKit` `SemanticEvent` contract, and numeric identities serialize as
  `{"rawValue": n}`. A field rename breaks the app silently at decode time;
  change the Swift side in the same PR.
- **Portable features only.** This crate links `limerick-core` with
  `default-features = false, features = ["mobile"]`, which compiles out setup,
  the Ollama/vLLM client, the editor, chronicle, and diagnostics. Do not add a
  dependency that pulls desktop features back in.
- **Endpoint definitions are mod files.** `pending_endpoint` reports the slug,
  version, and `stream` flag from `mods/rundale/endpoints/`; see
  [mods/rundale/AGENTS.md](../../../mods/rundale/AGENTS.md) before changing one.
- **An ignored step leaves the awaited call pending.** `settle` keeps
  `Session::pending` when the engine answers `TurnStatus::Ignored` (a stale
  call, attempt, or revision): the engine still waits on the same call.
  Clearing it made `pending_endpoint` answer `null` while the engine waited,
  and dropped the real answer from the bug report's exchange log (#2022).
- **A living-world proof that has not landed would fail on purpose.** All five
  have landed, so none does. A new proof starts in a `pending` module that fails
  until its issue lands, with its `LIVING_WORLD_PROOFS` entry
  (`mobile/scripts/verify.py`); add a Cargo feature for it then, as
  `living-world-pending` once did, and remove both when it lands.
- **The task cases script the intent's `task` answer, never the player's words.**
  `say_task` answers the intent call with a `task` choice at a confidence; the
  engine acts on it only when the ledger allows it (`game_loop/task_turn.rs`).
  A task needs the intent decision, so an `@tag` or chip line (which skips the
  intent call) cannot move it. The outcome is the world pump's (08:00 the day
  after it is taken on); `/debug tasks` pumps first, so the case waits with
  `/wait` and then reads it.
- **Gossip runs in the per-turn pump, but only while the player is away.** It
  spreads between co-located Tier-2 NPCs (the player is not in their place),
  once per pump, and the pump's rolls are seeded from the game hour
  (`GossipMode::AllSeeded`). A test that waits in the same place sees the same
  spread every run, but any change to when the pump runs or how many rolls it
  draws can move it; the P6-02 case relies on the first roll not spreading.
- **A new `#[ignore]` test fails CI.** Full CI's `rust-mobile-build` job
  (`.github/workflows/full-ci.yml`) fails when this crate or `limerick-core`'s
  mobile configuration ignores a test its "only the expected mobile tests are
  ignored" step does not name. Name an opt-in harness there, as
  `tests::addressee_baseline` is.
- **Keep replacement cursors durable.** Swift persists transcript cursors for
  history restoration. Seed a fresh save's journal sequence before its opening
  event through the persistence API; an in-memory cursor offset disappears on
  relaunch and points the saved viewport at the wrong history page.

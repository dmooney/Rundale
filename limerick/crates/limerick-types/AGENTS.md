# limerick-types — agent scope

Backend-agnostic leaf crate with **zero internal dependencies** — the dependency root that every other Limerick crate depends on. Defines core types: IDs, in-game clock, game events, dialogue state, gossip, dice/random, and error types. See root [`AGENTS.md`](../../../AGENTS.md).

## Scoped commands

```sh
cargo test -p limerick-types                        # unit tests
cargo doc  -p limerick-types --no-deps --open       # type docs
```

## Local gotchas

- **Zero internal deps — workspace-wide impact.** Never add a dependency on another Limerick crate. Adding types here affects every crate — consider whether a type belongs in a higher leaf crate first.
- **Serialized field changes break save compatibility.** Check `limerick-persistence` schema before renaming, retyping, or reordering serialized fields.
- **`#[serde(default)]` for schema evolution.** Use on optional fields for forward-compatible deserialization of old save data.
- **`GameTime` is the canonical in-game clock.** Used across game loop, NPC schedules, events, and persistence. Do not introduce alternative in-game time types.
- **No runtime-specific code (enforced).** Must never depend on `tauri`, `axum`, `tower*`, `wry`, or `tao`.
- **`DayType` has three variants** (`Weekday`, `Sunday`, `MarketDay`). No `Holiday`. See `limerick-types/src/time.rs`.

## Module map

`ids.rs` entity/location/NPC identifier types, `time.rs` in-game clock (`GameTime`, `GameClock`, `GameSpeed`, `Season`, `TimeOfDay`), `events.rs` game event types + `EventBus`, `conversation.rs` dialogue/conversation state (`ConversationExchange`, `ConversationLog`), `gossip.rs` gossip/rumor types (`GossipItem` with a per-NPC `Knowledge` record of who told them and their own copy of the wording, `GossipNetwork`; saves before format 7 stored one shared wording and a `known_by` set, which `GossipItem` still reads), `player_progress.rs` the durable task ledger (`PlayerProgress`, `PlayerTask`, `TaskStatus`), `task_lifecycle.rs` the authored task's lifecycle on that ledger (`TaskScript`, `TaskLifecycle`, per-NPC `TaskKnowledge` of who learned what and from whom, the transitions and `knowledge_lines`; saves before format 8 have no script and load with none), `dice.rs` dice utilities (`DiceRoll`, seeded rolls via `seed`/`DiceRoll::seeded`/`seeded_n`, `fixed_n` for tests), `error.rs` thiserror-based error types (`LimerickError`).

# mods/rundale — agent scope

Game content for Rundale: the canonical tiny world of Kilteevan, 1820 (product spec §14), three locations and three NPCs. The earlier large world is test data at `limerick/testing/fixtures/mods/rundale-legacy/`. Loaded by `limerick-core::loading`. See root [`AGENTS.md`](../../AGENTS.md) and use the `/rundale-geo-tool` skill for any coord work.

## Scoped commands

```sh
just game-test          # tiny-world walkthrough (testing/fixtures/rundale/tiny_world.txt)
cargo test -p limerick-engine --test world_sheet   # world sheet oracle
just screenshots        # regenerate visual baselines
cargo test -p limerick-editor   # byte-identical round-trip of this mod
```

## Local gotchas

- **`mod.toml` schema is fragile** — additive changes only without a migration. Existing saves load against the schema in their save header.
- **`world.json` coords must follow geo-tool rules.** Use the `/rundale-geo-tool` skill — never hand-edit lat/lon. Real-world locations pin to historical OS maps, not modern Nominatim. Subordinate village clusters via `relative_to`.
- **`world-sheet.txt` is a test oracle.** `limerick-engine/tests/world_sheet.rs` plays a new game and fails on any contradiction with it; update the sheet with every intentional world change.
- **Keep JSON in the editor's on-disk format** (4-space indent). Editor round-trip tests re-save this mod and require identical bytes.
- **`prompts/` templates** are loaded by `limerick-core::prompts`. Variable names are case-sensitive — `{player_name}` not `{playerName}`.
- **`endpoints/` holds Limerick Endpoint definitions**, named `<slug>.v<version>.json` and declared in `mod.toml` `[endpoints]` once the engine calls them. Until release, each Endpoint has only a `.v1.json` file: change it in place and republish with `endpoints/deploy/limerick-prod.sh definitions replace`, then `definitions verify` must exit 0; after release, published versions are immutable and a change ships as a new version file. A published file must keep the content hash Limerick Endpoints recorded, so a rename or wording sweep that touches it breaks `definitions verify` (one schema description edit broke `rundale-dialogue` v1 until #2041). `rundale-intent` is a Jev decision Endpoint on TypeSafe; the engine reads its answers in `limerick_core::intent_decision`. See `mobile/endpoint/README.md`.
- **`dialogue.json` is the dialogue prompt's authored content** (issue 2299): the common knowledge, each village's name, how its places look and its people's work is spoken of, and each character's village, backstory and words for each relationship. Everything else the frozen prompt says comes from `npcs.json`, `world.json` and `festivals.json`, so change a fact there, not here. It was copied unchanged from `promptfoo/prompt-lab/content/`; `limerick-core/tests/endpoint_calls.rs` fails if the request the engine builds stops matching the lab's content, so change both together. A new NPC needs an entry (with words for every relationship) or the `world_sheet` test fails.
- **`living-world.json` holds the facts behind the living-world proofs** (issue 2195): the one initial gossip fact (content, source NPC, the one intended path, when the source heard it) and the one task (id, giver, recipient, site, description, what the recipient is told, and the outcome: when it falls and the four sentences each NPC learns). `[files] living_world` declares it; `world_state_from_mod` seeds the gossip into a new game's `gossip_network`, known to its source alone, and a resumed save restores its own network. The sheet's `GOSSIP`, `TASK`, `WEATHER` and `MOVEMENT` blocks state the same facts and `world_sheet` fails when they disagree. The weather behaviour and the scheduled movement are not repeated in the file: they are Peig's schedule in `npcs.json` and the engine's rain rule (`limerick-npc/src/schedule.rs`: a non-farm NPC bound for an outdoor place in light rain, heavy rain or a storm goes home instead). Gossip moves only among co-located Tier-2 NPCs, so the player must not be at the cottage while the source and receiver are together; Peig shares a place with no one who knows the fact, which is why she is never told.
- **The task's recipient is an authored id and the text must name them.** `world_state_from_mod` fails the load when the task's giver or recipient id is not in `npcs.json`, the recipient is the giver, or the task text mentions neither the recipient's full nor first name, or the outcome time is not `HH:MM`. A new game is seeded with the task (`PlayerProgress::seed_script`); a save keeps its own copy, and a save from before format 8 takes the mod's. The outcome is `after_days` days after the task is taken on, at `at`; changing it changes when a letter arrives, so change the world sheet's `TASK` block with it.
- **`festivals.json` + `encounters.json`** trigger by date/location — coordinate names must exist in `world.json`.
- **`mods/rundale/npcs.json` field order must match `NpcFileEntry` struct declaration order.** The editor's `save_mod_byte_identical_to_source` test serialises via serde (struct order) and asserts byte-identity with the source file. When adding a field, place it in the JSON at the same position as in the struct (e.g. `pronouns` goes right after `personality`), or the round-trip test fails (#1026).
- **An unscoped `seasonal_schedule` variant is a true all-context fallback, not a summer default.** Its activity prose must stay season/day-neutral; `rundale_data_consistency` enforces the shipped content contract (#1831).

## Files

`mod.toml` manifest, `world-sheet.txt` canonical world sheet, `endpoints/` Endpoint definitions, `world.json` geography, `npcs.json` NPC catalog, `dialogue.json` the dialogue prompt's authored content, `living-world.json` the living-world proof facts, `prompts/` templates, `loading.toml` boot config, `festivals.json`+`encounters.json`+`pronunciations.json`+`transport.toml`+`ui.toml` content.

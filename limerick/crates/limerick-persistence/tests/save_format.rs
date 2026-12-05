//! Save format versioning over checked-in saves of every format.
//!
//! Fixtures (`tests/fixtures/`):
//!
//! - `pre_turn_journal_save.db`: format 1, a real `limerick-server` save from
//!   `main` f3e629304 (see `pre_turn_journal_save.rs`).
//! - `turn_journal_v2_save.db`: format 2, a real `limerick-server` save
//!   written by #2037 (2cb2682d9) after the `talk-and-task` proof scenario:
//!   six snapshots, five committed requests and their 24 transcript events.
//! - `format_3_save.db`: format 3, a real `limerick-mobile-ffi` save written
//!   by `main` 5c14ea236 after a walk to Connolly Cottage and one talk turn
//!   with Róisín: three snapshots, two committed requests and eight
//!   transcript events.
//! - `format_4_save.db`: format 4, a real `limerick-mobile-ffi` save written
//!   by the build before format 5 after the player told Peig "I'm Sean" and
//!   Mícheál "I'm Tomas" and spoke to each again: five snapshots, four
//!   committed requests and 13 transcript events. Its snapshots hold one
//!   global `player_name` ("Sean", the first given) and the set of NPCs
//!   that knew it (Peig and Mícheál).
//! - `format_5_save.db`: format 5, a real `limerick-mobile-ffi` save written
//!   by the build before format 6 after the player told Mícheál "My name is
//!   Seán and I am looking for work droving yearlings." and greeted Róisín:
//!   five snapshots, four committed requests and 14 transcript events. Its
//!   snapshots hold the name each NPC was told and no facts.
//! - `format_6_save.db`: format 6, a real `limerick-mobile-ffi` save written
//!   by the build before format 7: a new game on the canonical world, then
//!   hours waited in the village until the authored gossip fact (the cattle
//!   buyer) had spread from Mícheál to Róisín. Its gossip item is the old
//!   shape: one shared `content` and `distortion_level`, and a `known_by`
//!   set of Mícheál (NPC 2) and Róisín (NPC 3).
//! - `format_7_save.db`: format 7, a real `limerick-mobile-ffi` save written
//!   by the build before format 8: a new game on the canonical world, a
//!   greeting to Róisín and an hour and a half waited at the cottage. Its
//!   task ledger is the format 7 shape: no tasks and no authored task.
//! - `future_format_unknown_event_save.db`: the format 2 save as a newer
//!   build would leave it: stamped format 9 (8 before format 8 shipped, 7 before
//!   format 7, 6 before format 6, 5 before format 5, 4 before format 4), an extra `harvest_festivals` table, a latest
//!   snapshot with a field this build does not know (`harvest_moon`) and a
//!   content identity (`rundale` 1.1.0), and a transcript event of a kind
//!   this build does not know (`harvest_festival`).
//! - `unreadable_state_save.db`: the format 2 save with its latest snapshot's
//!   `player_location` rewritten to a string, as a newer build that changed
//!   the field's type would write it. Its authoritative state cannot be
//!   read.

use std::path::{Path, PathBuf};

use limerick_persistence::{Database, SAVE_FORMAT_VERSION, inspect_save};
use limerick_types::LimerickError;
use rusqlite::Connection;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A copy of fixture `name` in a temporary directory.
fn copy_of(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("limerick_001.db");
    std::fs::copy(fixture(name), &path).unwrap();
    (dir, path)
}

fn user_version(path: &Path) -> u32 {
    Connection::open(path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn every_prior_format_opens_and_migrates_to_the_current_one() {
    for (name, format) in [
        ("pre_turn_journal_save.db", 1),
        ("turn_journal_v2_save.db", 2),
    ] {
        let (_dir, path) = copy_of(name);
        let inspection = inspect_save(&path).unwrap();
        assert_eq!(inspection.format_version, format, "{name}");
        assert_eq!(inspection.stamped_version, 0, "{name}: unmarked");
        assert!(inspection.needs_migration(), "{name}");

        let db = Database::open(&path).unwrap();
        let main = db.find_branch("main").unwrap().expect("main branch");
        let recovery = db.load_recovery_data(main.id).unwrap().expect("a snapshot");
        assert_eq!(recovery.snapshot.content, None, "{name}: no identity yet");
        drop(db);
        assert_eq!(user_version(&path), SAVE_FORMAT_VERSION, "{name}: stamped");
        assert_eq!(
            inspect_save(&path).unwrap().format_version,
            SAVE_FORMAT_VERSION
        );
    }
}

/// A format 3 save opens, keeps its journal, restores with no conversation
/// partner (format 4 added it), and is stamped with the current format.
#[test]
fn the_format_3_save_opens_without_a_partner_and_is_restamped() {
    let (_dir, path) = copy_of("format_3_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 3);
    assert_eq!(inspection.stamped_version, 3);
    assert!(inspection.needs_migration());

    let db = Database::open(&path).unwrap();
    let branch = db.list_branches().unwrap().remove(0);
    let recovery = db
        .load_recovery_data(branch.id)
        .unwrap()
        .expect("a snapshot");
    assert_eq!(recovery.snapshot.conversation_partner, None);
    assert!(
        recovery.snapshot.content.is_some(),
        "format 3 records content"
    );
    assert_eq!(db.turn_requests(branch.id).unwrap().len(), 2);
    drop(db);
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);
}

/// A format 4 save opens and is restamped, and its NPCs keep knowing the
/// player's name: format 4 recorded one global name and who knew it, so
/// each NPC that knew it restores knowing that name (format 5 records the
/// name each NPC was told).
#[test]
fn the_format_4_save_restores_who_knew_the_players_name() {
    let (_dir, path) = copy_of("format_4_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 4);
    assert!(inspection.needs_migration());

    let db = Database::open(&path).unwrap();
    let branch = db.list_branches().unwrap().remove(0);
    let recovery = db
        .load_recovery_data(branch.id)
        .unwrap()
        .expect("a snapshot");
    assert_eq!(db.turn_requests(branch.id).unwrap().len(), 4);
    drop(db);
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);

    let snapshot = recovery.snapshot;
    assert!(snapshot.player_names_by_npc.is_empty(), "format 4 has none");
    let names: Vec<(u32, String)> = snapshot
        .npcs
        .iter()
        .map(|npc| (npc.id.0, npc.name.clone()))
        .collect();
    let mut world = limerick_world::WorldState::new();
    let mut npcs = limerick_npc::manager::NpcManager::new();
    snapshot.restore(&mut world, &mut npcs);
    assert_eq!(world.player_name.as_deref(), Some("Sean"));
    let known: Vec<(String, Option<&str>)> = names
        .iter()
        .map(|(id, name)| {
            (
                name.clone(),
                npcs.player_name_known_by(limerick_types::NpcId(*id)),
            )
        })
        .collect();
    assert_eq!(
        known,
        [
            ("Peig Hannigan".to_string(), Some("Sean")),
            ("Mícheál Connolly".to_string(), Some("Sean")),
            ("Róisín Connolly".to_string(), None),
        ]
    );
}

/// A format 5 save opens and is restamped, and its NPCs keep the name the
/// player gave them; format 6 added what the player told each NPC, which a
/// format 5 save never recorded.
#[test]
fn the_format_5_save_keeps_names_and_has_no_player_facts() {
    let (_dir, path) = copy_of("format_5_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 5);
    assert!(inspection.needs_migration());

    let db = Database::open(&path).unwrap();
    let branch = db.list_branches().unwrap().remove(0);
    let recovery = db
        .load_recovery_data(branch.id)
        .unwrap()
        .expect("a snapshot");
    assert_eq!(db.turn_requests(branch.id).unwrap().len(), 4);
    drop(db);
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);

    let snapshot = recovery.snapshot;
    assert!(snapshot.player_facts_by_npc.is_empty(), "format 5 has none");
    let mut world = limerick_world::WorldState::new();
    let mut npcs = limerick_npc::manager::NpcManager::new();
    snapshot.restore(&mut world, &mut npcs);
    let told: Vec<_> = npcs
        .all_npcs()
        .filter_map(|npc| {
            npcs.player_name_known_by(npc.id)
                .map(|name| (npc.name.clone(), name.to_string()))
        })
        .collect();
    assert_eq!(told, [("Mícheál Connolly".to_string(), "Seán".to_string())]);
    assert!(
        npcs.all_npcs()
            .all(|npc| npcs.player_facts_known_by(npc.id).is_empty())
    );
}

/// A format 6 save opens and is restamped, and its gossip, stored as one
/// shared wording and a `known_by` set, comes back as a record per knower:
/// Mícheál (the source) with no teller, Róisín told by Mícheál, both with the
/// shared wording. Format 7 added who told whom, which format 6 never
/// recorded, so the teller is reconstructed as the source.
#[test]
fn the_format_6_save_migrates_its_gossip_to_per_knower_records() {
    let (_dir, path) = copy_of("format_6_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 6);
    assert!(inspection.needs_migration());

    let db = Database::open(&path).unwrap();
    let branch = db.list_branches().unwrap().remove(0);
    let recovery = db
        .load_recovery_data(branch.id)
        .unwrap()
        .expect("a snapshot");
    drop(db);
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);

    let mut world = limerick_world::WorldState::new();
    let mut npcs = limerick_npc::manager::NpcManager::new();
    recovery.snapshot.restore(&mut world, &mut npcs);
    let items = world.gossip_network.all_items();
    assert_eq!(items.len(), 1);
    let item = items[0];
    assert!(item.original_content().contains("cattle buyer"));
    let source = item.knowledge_of(limerick_types::NpcId(2)).unwrap();
    let roisin = item.knowledge_of(limerick_types::NpcId(3)).unwrap();
    assert_eq!(source.heard_from, None);
    assert_eq!(roisin.heard_from, Some(limerick_types::NpcId(2)));
    assert_eq!(roisin.content, source.content);
    assert_eq!(roisin.distortion_level, source.distortion_level);
    assert!(item.knowledge_of(limerick_types::NpcId(1)).is_none());

    // Saved again, the snapshot is in the format 7 shape.
    let json = serde_json::to_string(&world.gossip_network).unwrap();
    assert!(
        json.contains("knowers") && !json.contains("known_by"),
        "{json}"
    );
}

/// A format 7 save opens, is restamped, and its task ledger (no tasks, no
/// authored task) loads empty. Restored into a world loaded from the mod, it
/// takes the mod's authored task, so a save made before the task existed can
/// still be offered it; a save that carries its own copy keeps that copy.
#[test]
fn the_format_7_save_has_an_empty_ledger_and_takes_the_mods_task() {
    let (_dir, path) = copy_of("format_7_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 7);
    assert!(inspection.needs_migration());

    let db = Database::open(&path).unwrap();
    let branch = db.list_branches().unwrap().remove(0);
    let recovery = db
        .load_recovery_data(branch.id)
        .unwrap()
        .expect("a snapshot");
    drop(db);
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);
    assert!(recovery.snapshot.player_progress.is_empty());
    assert!(recovery.snapshot.player_progress.script().is_none());
    // The format 7 gossip, with who told whom, is unchanged.
    let mut world = limerick_world::WorldState::new();
    world.player_progress.seed_script(authored_script());
    let mut npcs = limerick_npc::manager::NpcManager::new();
    recovery.snapshot.restore(&mut world, &mut npcs);
    assert_eq!(
        world
            .player_progress
            .script()
            .map(|script| script.id.as_str()),
        Some("test-task"),
        "a save with no authored task takes the mod's"
    );
    assert!(world.player_progress.script_task().is_none());
    assert!(
        world
            .gossip_network
            .all_items()
            .iter()
            .any(|item| item.original_content().contains("cattle buyer")),
        "the format 7 gossip is unchanged"
    );
}

fn authored_script() -> limerick_types::TaskScript {
    limerick_types::TaskScript {
        id: "test-task".into(),
        giver: limerick_types::NpcId(3),
        giver_name: "Róisín Connolly".into(),
        recipient: limerick_types::NpcId(1),
        recipient_name: "Peig Hannigan".into(),
        site: limerick_types::LocationId(2),
        description: "Tell Peig Hannigan to hold the letters.".into(),
        recipient_message: "asks you to hold the letters.".into(),
        outcome_after_days: 1,
        outcome_minute_of_day: 480,
        giver_kept: "kept".into(),
        giver_false_claim: "false".into(),
        giver_never_brought: "never".into(),
        recipient_holding: "holding".into(),
        giver_errand: String::new(),
    }
}

/// A save made at each stage of the task restores to that stage, with its
/// own authored task and each NPC's knowledge, and a restore never replaces
/// the save's copy with the mod's.
#[test]
fn a_save_at_each_task_stage_restores_that_stage_and_its_knowledge() {
    use chrono::TimeZone;
    use limerick_types::{NpcId, TaskStatus};
    let at = |day, hour| {
        chrono::Utc
            .with_ymd_and_hms(1820, 3, day, hour, 0, 0)
            .unwrap()
    };
    let giver = NpcId(3);
    let recipient = NpcId(1);
    let dir = tempfile::tempdir().unwrap();
    let mut world = limerick_world::WorldState::new();
    world.player_progress.seed_script(authored_script());
    let npcs = limerick_npc::manager::NpcManager::new();
    let db = Database::open(&dir.path().join("task.db")).unwrap();
    let branch = db.list_branches().unwrap().remove(0).id;

    type Step = Box<dyn Fn(&mut limerick_types::PlayerProgress)>;
    let stages: Vec<(TaskStatus, Step)> = vec![
        (
            TaskStatus::Offered,
            Box::new(move |p| {
                p.offer_task(giver, at(20, 9)).unwrap();
            }),
        ),
        (
            TaskStatus::Assigned,
            Box::new(move |p| {
                p.accept_offer(giver, at(20, 9)).unwrap();
            }),
        ),
        (
            TaskStatus::Delivered,
            Box::new(move |p| {
                p.deliver(recipient, at(20, 10)).unwrap();
            }),
        ),
        (
            TaskStatus::Completed,
            Box::new(move |p| {
                p.resolve_due(at(21, 9));
            }),
        ),
    ];
    for (expected, step) in stages {
        step(&mut world.player_progress);
        db.save_snapshot(
            branch,
            &limerick_persistence::GameSnapshot::capture(&world, &npcs),
        )
        .unwrap();
        let recovery = db.load_recovery_data(branch).unwrap().unwrap();
        let mut restored = limerick_world::WorldState::new();
        let mut restored_npcs = limerick_npc::manager::NpcManager::new();
        let mut other = authored_script();
        other.id = "the-mods-other-copy".into();
        restored.player_progress.seed_script(other);
        recovery.snapshot.restore(&mut restored, &mut restored_npcs);
        assert_eq!(
            restored.player_progress, world.player_progress,
            "{expected:?}"
        );
        assert_eq!(
            restored.player_progress.script().unwrap().id,
            "test-task",
            "the save's own copy of the task wins"
        );
        assert_eq!(
            restored.player_progress.script_task().unwrap().status,
            expected
        );
        assert_eq!(
            restored.player_progress.knowledge_lines(giver),
            world.player_progress.knowledge_lines(giver),
            "{expected:?}"
        );
    }
}

#[test]
fn the_format_2_save_keeps_its_turn_journal() {
    let (_dir, path) = copy_of("turn_journal_v2_save.db");
    let db = Database::open(&path).unwrap();
    let main = db.find_branch("main").unwrap().unwrap();
    assert_eq!(db.turn_requests(main.id).unwrap().len(), 5);
    assert!(db.open_turn_requests(main.id).unwrap().is_empty());
    let events = db.transcript_events(main.id, 0).unwrap();
    assert_eq!(events.len(), 24);
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0].sequence < pair[1].sequence)
    );
    assert_eq!(db.branch_log(main.id).unwrap().len(), 6);
}

#[test]
fn a_newer_format_opens_unchanged_when_its_state_reads() {
    let (_dir, path) = copy_of("future_format_unknown_event_save.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 9);
    assert!(!inspection.needs_migration());
    assert_eq!(
        inspection.branches[0]
            .content
            .as_ref()
            .map(|c| c.id.as_str()),
        Some("rundale")
    );

    let db = Database::open(&path).unwrap();
    let main = db.find_branch("main").unwrap().unwrap();
    assert!(db.load_recovery_data(main.id).unwrap().is_some());
    let unknown: Vec<_> = db
        .transcript_events(main.id, 0)
        .unwrap()
        .into_iter()
        .filter(|row| row.kind == "harvest_festival")
        .collect();
    assert_eq!(unknown.len(), 1, "the unknown event is kept");
    drop(db);
    assert_eq!(user_version(&path), 9, "a newer stamp is never lowered");
    let conn = Connection::open(&path).unwrap();
    let festivals: i64 = conn
        .query_row("SELECT COUNT(*) FROM harvest_festivals", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(festivals, 1, "tables this build does not know are kept");
}

fn assert_refused_and_untouched(path: &Path) -> String {
    let before = std::fs::read(path).unwrap();
    let inspected = inspect_save(path);
    let opened = Database::open(path);
    let reason = match (inspected, opened) {
        (Err(LimerickError::SaveIncompatible(a)), Err(LimerickError::SaveIncompatible(b))) => {
            assert_eq!(a, b);
            a
        }
        (inspected, opened) => panic!(
            "expected a refusal, got {:?} / {:?}",
            inspected.map(|_| ()),
            opened.map(|_| ())
        ),
    };
    assert_eq!(
        std::fs::read(path).unwrap(),
        before,
        "a refused save is byte-identical"
    );
    reason
}

#[test]
fn a_save_whose_state_cannot_be_read_is_refused_and_left_untouched() {
    let (_dir, path) = copy_of("unreadable_state_save.db");
    let reason = assert_refused_and_untouched(&path);
    assert!(
        reason.contains("saved state of branch 'main' cannot be read"),
        "{reason}"
    );
    // Also when a stale WAL sidecar is left beside it.
    let reason_again = assert_refused_and_untouched(&path);
    assert_eq!(reason, reason_again);
}

#[test]
fn a_file_that_is_not_a_save_is_refused_and_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = dir.path().join("limerick_001.db");
    std::fs::write(
        &garbage,
        b"this is not a sqlite database, just some bytes .....",
    )
    .unwrap();
    assert!(assert_refused_and_untouched(&garbage).contains("not a readable save database"));

    let other = dir.path().join("limerick_002.db");
    Connection::open(&other)
        .unwrap()
        .execute_batch("CREATE TABLE recipes (id INTEGER PRIMARY KEY, name TEXT);")
        .unwrap();
    assert!(assert_refused_and_untouched(&other).contains("not a save database"));

    let stamped = dir.path().join("limerick_003.db");
    let conn = Connection::open(&stamped).unwrap();
    conn.execute_batch(
        "CREATE TABLE branches (id INTEGER PRIMARY KEY, name TEXT, created_at TEXT, parent_branch_id INTEGER);\n         PRAGMA user_version = 3;",
    )
    .unwrap();
    drop(conn);
    assert!(assert_refused_and_untouched(&stamped).contains("has no `snapshots` table"));
}

#[test]
fn a_table_missing_a_column_this_build_reads_is_refused() {
    let (_dir, path) = copy_of("turn_journal_v2_save.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch("ALTER TABLE requests DROP COLUMN phase;")
        .unwrap();
    let reason = assert_refused_and_untouched(&path);
    assert!(reason.contains("`requests` has no `phase`"), "{reason}");
}

#[test]
fn a_request_that_is_not_json_is_refused() {
    let (_dir, path) = copy_of("turn_journal_v2_save.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch("UPDATE requests SET record = 'not json' WHERE rowid = 1;")
        .unwrap();
    let reason = assert_refused_and_untouched(&path);
    assert!(reason.contains("turn request"), "{reason}");
}

#[test]
fn new_saves_are_stamped_and_a_current_save_reopens_without_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("limerick_001.db");
    let inspection = inspect_save(&path).unwrap();
    assert_eq!(inspection.format_version, 0, "a missing file is a new save");
    drop(Database::open(&path).unwrap());
    assert_eq!(user_version(&path), SAVE_FORMAT_VERSION);

    // Checkpoint so the main file holds everything, then reopen: a save
    // that is already current is not migrated again.
    Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    let db = Database::open(&path).unwrap();
    assert!(db.find_branch("main").unwrap().is_some());
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let memory = Database::open_memory().unwrap();
    drop(memory);
}

#[test]
fn inspecting_a_closed_save_leaves_no_sidecars() {
    let (dir, path) = copy_of("turn_journal_v2_save.db");
    inspect_save(&path).unwrap();
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec!["limerick_001.db".to_string()]);
}

#[test]
fn a_crashed_writers_wal_is_read_but_never_copied_into_the_save() {
    // A writer that stopped without checkpointing leaves its last commit in
    // the WAL. Here that commit makes the latest snapshot unreadable.
    let (_dir, source) = copy_of("turn_journal_v2_save.db");
    let writer = Connection::open(&source).unwrap();
    writer
        .execute_batch(
            "PRAGMA wal_autocheckpoint = 0;
             UPDATE snapshots SET world_state = json_set(world_state, '$.player_location', 'nowhere')
             WHERE id = (SELECT MAX(id) FROM snapshots);",
        )
        .unwrap();
    let crashed = tempfile::tempdir().unwrap();
    let path = crashed.path().join("limerick_001.db");
    std::fs::copy(&source, &path).unwrap();
    let mut wal = source.as_os_str().to_owned();
    wal.push("-wal");
    let mut copied_wal = path.as_os_str().to_owned();
    copied_wal.push("-wal");
    std::fs::copy(&wal, &copied_wal).unwrap();
    drop(writer);
    assert!(std::fs::metadata(&copied_wal).unwrap().len() > 0);

    let reason = assert_refused_and_untouched(&path);
    assert!(reason.contains("cannot be read"), "{reason}");
    assert!(
        std::fs::metadata(&copied_wal).unwrap().len() > 0,
        "the WAL frames stay in the WAL"
    );
}

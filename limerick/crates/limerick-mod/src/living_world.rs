//! The facts behind the living-world proofs (issue 2195, product spec §17
//! Milestone 6).
//!
//! The tiny world proves five behaviours: memory, gossip, a task, a
//! weather-dependent behaviour and a scheduled movement. Two of them need
//! authored facts the other mod files cannot hold: the one gossip fact with
//! its starting source and intended path, and the one task with the states it
//! passes through. A mod declares them as `[files] living_world`. The
//! scheduled movement and the weather behaviour are not repeated here: they
//! come from an NPC's schedule in `npcs.json` and the engine's weather rules,
//! and the canonical world sheet names them for testers.
//!
//! The mod's `world-sheet.txt` states the same facts, and
//! `limerick-engine/tests/world_sheet.rs` fails when the two disagree.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use limerick_types::{
    GossipNetwork, LocationId, MAX_TASK_DESCRIPTION_CHARS, NpcId, PlayerProgress, TaskScript,
};
use serde::{Deserialize, Serialize};

/// The one gossip fact the tiny world starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GossipFact {
    /// The fact, as the source would tell it.
    pub content: String,
    /// The NPC who knows it at the start, and nobody else.
    pub source: u32,
    /// The one intended NPC-to-NPC path, beginning with the source. An NPC
    /// who is not on the path should never come to know the fact.
    pub path: Vec<u32>,
    /// When the source learned it, before the game starts.
    pub heard_at: DateTime<Utc>,
}

/// The one task an NPC can assign the player.
///
/// The engine runs it as a lifecycle (offered, assigned, delivered, and then
/// verified, failed or expired at the authored outcome); the mod authors who,
/// where and what is said, and never the states. See
/// `docs/design/task-engine-requirements.md` section 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskFact {
    /// Stable id; saves and events refer to the task by it.
    pub id: String,
    /// The NPC who assigns it.
    pub assigned_by: u32,
    /// The NPC the message goes to. The task text names them.
    pub recipient: u32,
    /// The location where the recipient is found and the outcome happens.
    pub location: u32,
    /// The work, as it is recorded in the player's task ledger.
    pub description: String,
    /// The errand in the giver's own voice, as it follows "to " in what the
    /// giver knows ("tell Peig Hannigan at the Letter Office to hold any
    /// letter that comes for the Connollys until you call for it."). It names
    /// the recipient too.
    pub giver_errand: String,
    /// What the recipient is told, as it follows the giver's name ("asks you to
    /// hold any letter for the Connollys until she calls for it.").
    pub recipient_message: String,
    /// What happens at the deadline, and what each NPC then learns.
    pub outcome: TaskOutcomeFact,
}

/// The authored outcome event of the task: its deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskOutcomeFact {
    /// Whole days after the task is taken on that the outcome falls.
    pub after_days: u32,
    /// The time of that day, `HH:MM` game time.
    pub at: String,
    /// What the giver learns when the player delivered and the outcome held.
    pub giver_kept: String,
    /// What the giver learns when the player claimed it done and it was not.
    pub giver_false_claim: String,
    /// What the giver learns when the player never delivered.
    pub giver_never_brought: String,
    /// What the recipient knows once the outcome happened, if they were told.
    pub recipient_holding: String,
}

impl TaskOutcomeFact {
    /// The outcome time as a minute of the day, if `at` is a valid `HH:MM`.
    pub fn minute_of_day(&self) -> Option<u32> {
        let (hour, minute) = self.at.split_once(':')?;
        let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
        (hour < 24 && minute < 60 && self.at.len() == 5).then_some(hour * 60 + minute)
    }
}

/// The authored living-world facts of a mod (`[files] living_world`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivingWorld {
    /// The one initial gossip fact, if the mod has one.
    #[serde(default)]
    pub gossip: Option<GossipFact>,
    /// The one assignable task, if the mod has one.
    #[serde(default)]
    pub task: Option<TaskFact>,
}

impl LivingWorld {
    /// Parses a `[files] living_world` body.
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// Puts the initial gossip fact into `network`, known to its source alone.
    ///
    /// Does nothing when the mod has no gossip fact.
    pub fn seed_gossip(&self, network: &mut GossipNetwork) {
        if let Some(gossip) = &self.gossip {
            network.create(
                gossip.content.clone(),
                NpcId(gossip.source),
                gossip.heard_at,
            );
        }
    }

    /// The engine's authored task, with the giver's and recipient's names
    /// from `names`. `None` when the mod has no task or a name is unknown.
    pub fn task_script(&self, names: &BTreeMap<u32, String>) -> Option<TaskScript> {
        let task = self.task.as_ref()?;
        Some(TaskScript {
            id: task.id.clone(),
            giver: NpcId(task.assigned_by),
            giver_name: names.get(&task.assigned_by)?.clone(),
            recipient: NpcId(task.recipient),
            recipient_name: names.get(&task.recipient)?.clone(),
            site: LocationId(task.location),
            description: task.description.trim().to_string(),
            giver_errand: task.giver_errand.trim().to_string(),
            recipient_message: task.recipient_message.trim().to_string(),
            outcome_after_days: task.outcome.after_days,
            outcome_minute_of_day: task.outcome.minute_of_day()?,
            giver_kept: task.outcome.giver_kept.clone(),
            giver_false_claim: task.outcome.giver_false_claim.clone(),
            giver_never_brought: task.outcome.giver_never_brought.clone(),
            recipient_holding: task.outcome.recipient_holding.clone(),
        })
    }

    /// Gives a new game the mod's one task, to be offered by its giver.
    ///
    /// Does nothing when the mod has no task. A save keeps the copy it
    /// carries ([`PlayerProgress::seed_script`]).
    pub fn seed_task(&self, progress: &mut PlayerProgress, names: &BTreeMap<u32, String>) {
        if let Some(script) = self.task_script(names) {
            progress.seed_script(script);
        }
    }

    /// Checks the facts against the mod's NPC (id to full name) and location
    /// ids.
    ///
    /// Run by `world_state_from_mod` on the production load path, where the
    /// catalogues are available (`GameMod::load` cannot, because it loads
    /// neither NPCs nor the world graph), and by the world-sheet test.
    pub fn validate(
        &self,
        npcs: &BTreeMap<u32, String>,
        locations: &BTreeSet<u32>,
    ) -> Result<(), String> {
        if let Some(gossip) = &self.gossip {
            if gossip.content.trim().is_empty() {
                return Err("gossip content is blank".into());
            }
            if gossip.path.first() != Some(&gossip.source) {
                return Err("gossip path must begin with its source".into());
            }
            if gossip.path.len() < 2 {
                return Err("gossip path must reach at least one other NPC".into());
            }
            let distinct: BTreeSet<_> = gossip.path.iter().collect();
            if distinct.len() != gossip.path.len() {
                return Err("gossip path visits an NPC twice".into());
            }
            if let Some(unknown) = gossip.path.iter().find(|id| !npcs.contains_key(id)) {
                return Err(format!("gossip path names unknown NPC {unknown}"));
            }
        }
        if let Some(task) = &self.task {
            if task.id.trim().is_empty() {
                return Err("task id is blank".into());
            }
            let giver = npcs
                .get(&task.assigned_by)
                .ok_or_else(|| format!("task is assigned by unknown NPC {}", task.assigned_by))?;
            let recipient = npcs
                .get(&task.recipient)
                .ok_or_else(|| format!("task names unknown recipient NPC {}", task.recipient))?;
            if task.recipient == task.assigned_by {
                return Err(format!("task recipient {giver} is its own giver"));
            }
            if !locations.contains(&task.location) {
                return Err(format!("task names unknown location {}", task.location));
            }
            let description = task.description.trim();
            if description.is_empty() {
                return Err("task description is blank".into());
            }
            if description.chars().count() > MAX_TASK_DESCRIPTION_CHARS {
                return Err(format!(
                    "task description exceeds {MAX_TASK_DESCRIPTION_CHARS} characters"
                ));
            }
            // The text still names the recipient, so a reader of the task and
            // the engine's recipient cannot disagree.
            let lowered = description.to_lowercase();
            let first = recipient.split_whitespace().next().unwrap_or(recipient);
            if !lowered.contains(&recipient.to_lowercase())
                && !lowered.contains(&first.to_lowercase())
            {
                return Err(format!(
                    "task text does not mention its recipient {recipient}"
                ));
            }
            if task.outcome.minute_of_day().is_none() {
                return Err(format!(
                    "task outcome time {:?} is not HH:MM",
                    task.outcome.at
                ));
            }
            if task.outcome.after_days > 7 {
                return Err("task outcome is more than 7 days away".into());
            }
            let errand = task.giver_errand.to_lowercase();
            if !errand.contains(&recipient.to_lowercase())
                && !errand.contains(&first.to_lowercase())
            {
                return Err(format!(
                    "task giver_errand does not mention its recipient {recipient}"
                ));
            }
            for (name, text) in [
                ("giver_errand", &task.giver_errand),
                ("recipient_message", &task.recipient_message),
                ("outcome giver_kept", &task.outcome.giver_kept),
                ("outcome giver_false_claim", &task.outcome.giver_false_claim),
                (
                    "outcome giver_never_brought",
                    &task.outcome.giver_never_brought,
                ),
                ("outcome recipient_holding", &task.outcome.recipient_holding),
            ] {
                if text.trim().is_empty() {
                    return Err(format!("task {name} is blank"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{
        "gossip": {"content": "A buyer paid well.", "source": 2, "path": [2, 3],
                   "heard_at": "1820-03-19T15:00:00Z"},
        "task": {"id": "carry-word", "assigned_by": 3, "recipient": 1, "location": 2,
                 "description": "Carry word to Peig Hannigan.",
                 "giver_errand": "carry word to Peig Hannigan.",
                 "recipient_message": "asks you to hold her post.",
                 "outcome": {"after_days": 1, "at": "08:00",
                             "giver_kept": "k", "giver_false_claim": "f",
                             "giver_never_brought": "n", "recipient_holding": "h"}}
    }"#;

    fn ids(values: &[u32]) -> BTreeSet<u32> {
        values.iter().copied().collect()
    }

    fn names(values: &[u32]) -> BTreeMap<u32, String> {
        values
            .iter()
            .map(|id| {
                let name = match id {
                    1 => "Peig Hannigan".to_string(),
                    other => format!("Person {other}"),
                };
                (*id, name)
            })
            .collect()
    }

    #[test]
    fn parses_validates_and_seeds_the_gossip_to_its_source_alone() {
        let facts = LivingWorld::parse(BODY).expect("parses");
        facts
            .validate(&names(&[1, 2, 3]), &ids(&[1, 2, 3]))
            .expect("valid");
        let mut network = GossipNetwork::new();
        facts.seed_gossip(&mut network);
        assert_eq!(network.len(), 1);
        assert_eq!(network.known_by(NpcId(2)).len(), 1);
        assert!(network.known_by(NpcId(3)).is_empty());
    }

    #[test]
    fn seeds_the_task_with_the_names_of_its_giver_and_recipient() {
        let facts = LivingWorld::parse(BODY).expect("parses");
        let mut progress = PlayerProgress::default();
        facts.seed_task(&mut progress, &names(&[1, 2, 3]));
        let script = progress.script().expect("seeded");
        assert_eq!(script.id, "carry-word");
        assert_eq!(script.recipient, NpcId(1));
        assert_eq!(script.recipient_name, "Peig Hannigan");
        assert_eq!(script.outcome_minute_of_day, 8 * 60);
        assert!(progress.script_task().is_none(), "nothing is offered yet");
        // A save's own copy is kept.
        let mut other = facts.clone();
        other.task.as_mut().unwrap().id = "changed".into();
        other.seed_task(&mut progress, &names(&[1, 2, 3]));
        assert_eq!(progress.script().unwrap().id, "carry-word");
    }

    #[test]
    fn an_empty_body_is_a_world_without_proof_facts() {
        let facts = LivingWorld::parse("{}").expect("parses");
        let mut network = GossipNetwork::new();
        facts.seed_gossip(&mut network);
        let mut progress = PlayerProgress::default();
        facts.seed_task(&mut progress, &names(&[]));
        assert!(network.is_empty());
        assert!(progress.script().is_none());
        assert_eq!(facts, LivingWorld::default());
        facts.validate(&names(&[]), &ids(&[])).expect("valid");
    }

    #[test]
    fn rejects_unknown_fields_and_bad_references() {
        assert!(LivingWorld::parse(r#"{"memory": {}}"#).is_err());
        let facts = LivingWorld::parse(BODY).expect("parses");
        assert!(facts.validate(&names(&[2, 3]), &ids(&[1, 2, 3])).is_err());
        assert!(facts.validate(&names(&[1, 2]), &ids(&[1, 2, 3])).is_err());
        assert!(facts.validate(&names(&[1, 2, 3]), &ids(&[1, 3])).is_err());

        let mut gossip = facts.clone();
        let (n, l) = (names(&[1, 2, 3]), ids(&[1, 2, 3]));
        gossip.gossip.as_mut().unwrap().path = vec![3, 2];
        assert!(gossip.validate(&n, &l).is_err());
        gossip.gossip.as_mut().unwrap().path = vec![2];
        assert!(gossip.validate(&n, &l).is_err());
        gossip.gossip.as_mut().unwrap().path = vec![2, 3, 2];
        assert!(gossip.validate(&n, &l).is_err());

        let mut task = facts;
        task.task.as_mut().unwrap().description = "   ".into();
        assert!(task.validate(&n, &l).is_err());
    }

    #[test]
    fn the_task_must_name_a_real_recipient_its_text_mentions() {
        let facts = LivingWorld::parse(BODY).expect("parses");
        let (n, l) = (names(&[1, 2, 3]), ids(&[1, 2, 3]));
        let mut task = facts.clone();
        task.task.as_mut().unwrap().recipient = 77;
        let error = task.validate(&n, &l).unwrap_err();
        assert!(error.contains("77"), "{error}");

        let mut task = facts.clone();
        task.task.as_mut().unwrap().description = "Carry word to Mícheál.".into();
        let error = task.validate(&n, &l).unwrap_err();
        assert!(error.contains("does not mention its recipient"), "{error}");

        // The first name alone names her, as the text of the shipped task may.
        let mut task = facts.clone();
        task.task.as_mut().unwrap().description = "Carry word to peig at the office.".into();
        task.validate(&n, &l).expect("the first name is enough");

        let mut task = facts.clone();
        task.task.as_mut().unwrap().assigned_by = 66;
        assert!(task.validate(&n, &l).unwrap_err().contains("66"));

        let mut task = facts.clone();
        task.task.as_mut().unwrap().recipient = 3;
        assert!(task.validate(&n, &l).unwrap_err().contains("own giver"));

        for bad in ["8:00", "25:00", "08:60", "noon", ""] {
            let mut task = facts.clone();
            task.task.as_mut().unwrap().outcome.at = bad.into();
            assert!(task.validate(&n, &l).is_err(), "{bad:?}");
        }
        let mut task = facts;
        task.task.as_mut().unwrap().outcome.giver_kept = " ".into();
        assert!(task.validate(&n, &l).is_err());
    }
}

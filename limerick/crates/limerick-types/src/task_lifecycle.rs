//! The authored task's lifecycle and who knows what of it (issue 2308,
//! `docs/design/task-engine-requirements.md`).
//!
//! The mod authors one task ([`TaskScript`]). The engine alone moves it
//! through its states, each change validated against the ledger and the
//! world; a model only ever proposes a classification of the player's own
//! line, which the engine acts on when it is valid in the current state.
//!
//! ```text
//! Offered -> Assigned -> Delivered -> Completed          (verified at the outcome)
//!                |           |
//!                |           +-------> (claimed done, never delivered) Failed
//!                +-> Abandoned { Quit | Expired }
//! ```
//!
//! Declining leaves the offer standing but refused ([`TaskLifecycle::declined`]):
//! the giver may offer again later, and the task is not abandoned.
//!
//! The ledger keeps the true state. Each NPC's dialogue input carries only
//! what that NPC could know ([`PlayerProgress::knowledge_lines`]), recorded as
//! [`TaskKnowledge`] the way gossip records who told whom: the giver knows
//! they asked and what the player answered, the recipient knows only once the
//! message reached them, and nobody learns whether a claim was true until the
//! authored outcome happens.

use chrono::{DateTime, Days, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::player_progress::{
    MAX_PLAYER_TASKS, PlayerProgress, PlayerProgressError, PlayerTask, PlayerTaskId, TaskStatus,
};
use crate::{LocationId, NpcId};

/// The mod's one authored task: who asks, who must be told, and what happens
/// at the deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskScript {
    /// Stable id; saves and events refer to the task by it, never by wording.
    pub id: String,
    /// The NPC who asks for the task.
    pub giver: NpcId,
    /// The giver's full name, for the sentences the engine writes.
    pub giver_name: String,
    /// The NPC the message goes to.
    pub recipient: NpcId,
    /// The recipient's full name.
    pub recipient_name: String,
    /// Where the recipient is found and the outcome happens.
    pub site: LocationId,
    /// The work, as the ledger records it and the giver says it.
    pub description: String,
    /// The errand in the giver's own voice, as it follows "to " in the
    /// giver's knowledge ("tell Peig Hannigan ... until you call for it").
    /// Empty falls back to the description, which names the giver in the third
    /// person.
    #[serde(default)]
    pub giver_errand: String,
    /// What the recipient is told, as it follows "{giver} " ("asks you to hold
    /// any letter for the Connollys until she calls for it.").
    pub recipient_message: String,
    /// Whole days after the task is taken on that the outcome falls.
    pub outcome_after_days: u32,
    /// Minute of that day the outcome happens.
    pub outcome_minute_of_day: u32,
    /// What the giver learns when the player delivered and the outcome held.
    pub giver_kept: String,
    /// What the giver learns when the player claimed it done and it was not.
    pub giver_false_claim: String,
    /// What the giver learns when the player never delivered.
    pub giver_never_brought: String,
    /// What the recipient knows once the outcome has happened, if they were
    /// told.
    pub recipient_holding: String,
}

impl TaskScript {
    /// When the outcome falls for a task taken on at `taken_at`: the authored
    /// time of day, `outcome_after_days` days later (never at or before
    /// `taken_at`).
    pub fn deadline(&self, taken_at: DateTime<Utc>) -> DateTime<Utc> {
        let time = NaiveTime::from_hms_opt(
            (self.outcome_minute_of_day / 60).min(23),
            self.outcome_minute_of_day % 60,
            0,
        )
        .unwrap_or_default();
        let mut date = taken_at.date_naive() + Days::new(u64::from(self.outcome_after_days));
        loop {
            let at = Utc.from_utc_datetime(&date.and_time(time));
            if at > taken_at {
                return at;
            }
            date = date + Days::new(1);
        }
    }
}

/// How an ended task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskEnd {
    /// Delivered, and the outcome held.
    Verified,
    /// The outcome came and the player had not delivered.
    Expired,
    /// The player told the giver they would not do it.
    Quit,
    /// The player claimed it done; the outcome showed it was not.
    FalseClaim,
}

/// How an NPC came to know something about the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSource {
    /// The player (the stranger) told them, in the line that moved the task.
    Player,
    /// They saw it for themselves when the authored outcome happened.
    Witnessed,
}

/// A thing an NPC knows about the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskFact {
    /// The giver is asking the player for the task.
    Offer,
    /// The player agreed.
    Accepted,
    /// The player turned the offer down.
    Declined,
    /// The player says it is done (the giver cannot tell if that is so).
    ClaimedDone,
    /// The player said they will not do it.
    Quit,
    /// The recipient was told the message.
    Message,
    /// The outcome held: the player kept their word.
    Kept,
    /// The outcome showed a claim of done was false.
    FalseClaim,
    /// The outcome showed the player never brought the message.
    NeverBrought,
    /// The recipient knows the outcome happened and is holding to the message.
    LetterHeld,
}

/// One NPC knowing one fact about the task, and from whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskKnowledge {
    /// Who knows.
    pub npc: NpcId,
    /// What they know.
    pub fact: TaskFact,
    /// When they learned it (game time).
    pub at: DateTime<Utc>,
    /// From whom.
    pub source: TaskSource,
}

/// What the authored lifecycle adds to a [`PlayerTask`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLifecycle {
    /// The [`TaskScript::id`] this record runs; `None` for a task the old
    /// assignment path made.
    #[serde(default)]
    pub script_id: Option<String>,
    /// Who the message goes to.
    #[serde(default)]
    pub recipient: Option<NpcId>,
    /// When the outcome falls, once the task is taken on.
    #[serde(default)]
    pub deadline: Option<DateTime<Utc>>,
    /// When the message reached its recipient.
    #[serde(default)]
    pub delivered_at: Option<DateTime<Utc>>,
    /// When the player told the giver it was done.
    #[serde(default)]
    pub claimed_done_at: Option<DateTime<Utc>>,
    /// Whether the player refused the standing offer.
    #[serde(default)]
    pub declined: bool,
    /// How and when it ended.
    #[serde(default)]
    pub ended: Option<TaskEnd>,
    /// When it ended: the player's line, or the outcome's authored time.
    #[serde(default)]
    pub ended_at: Option<DateTime<Utc>>,
    /// Count of changes, so replay applies only newer payloads.
    #[serde(default)]
    pub rev: u32,
    /// Who knows what.
    #[serde(default)]
    pub knowledge: Vec<TaskKnowledge>,
}

impl TaskLifecycle {
    /// Whether nothing here was ever set (the serialised form omits it).
    pub fn is_untouched(&self) -> bool {
        *self == Self::default()
    }

    fn learn(&mut self, npc: NpcId, fact: TaskFact, at: DateTime<Utc>, source: TaskSource) {
        self.knowledge
            .retain(|known| !(known.npc == npc && known.fact == fact));
        self.knowledge.push(TaskKnowledge {
            npc,
            fact,
            at,
            source,
        });
    }

    fn forget(&mut self, npc: NpcId, fact: TaskFact) {
        self.knowledge
            .retain(|known| !(known.npc == npc && known.fact == fact));
    }

    fn knows(&self, npc: NpcId, fact: TaskFact) -> bool {
        self.knowledge
            .iter()
            .any(|known| known.npc == npc && known.fact == fact)
    }
}

/// A change to the authored task, for events and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskTransition {
    /// The giver asked the player for the task.
    Offered,
    /// The player turned the offer down.
    Declined,
    /// The player took the task on.
    Assigned,
    /// The player told the recipient the message.
    Delivered,
    /// The player told the giver it was done.
    ReportedDone,
    /// The player told the giver they would not do it.
    Abandoned,
    /// The outcome held: completed and verified.
    Verified,
    /// The outcome came and nothing was delivered.
    Expired,
    /// The outcome showed a claim of done was false.
    FalseClaim,
}

impl TaskTransition {
    /// The event name for logs and the debug snapshot.
    pub fn name(self) -> &'static str {
        match self {
            Self::Offered => "PlayerTaskOffered",
            Self::Declined => "PlayerTaskDeclined",
            Self::Assigned => "PlayerTaskAssigned",
            Self::Delivered => "PlayerTaskDelivered",
            Self::ReportedDone => "PlayerTaskReportedDone",
            Self::Abandoned => "PlayerTaskAbandoned",
            Self::Verified => "PlayerTaskVerified",
            Self::Expired => "PlayerTaskExpired",
            Self::FalseClaim => "PlayerTaskFalseClaim",
        }
    }
}

/// Why the engine refused a lifecycle change. Nothing changes on an error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TaskError {
    /// The world has no authored task.
    #[error("the world has no authored task")]
    NoScript,
    /// The addressed NPC is not the one this change needs.
    #[error("the addressed NPC is not the one this step needs")]
    WrongNpc,
    /// The task is not in a state this change is valid from.
    #[error("the task is {0:?}, which this step is not valid from")]
    WrongState(Option<TaskStatus>),
    /// The change was already made.
    #[error("that step was already taken")]
    AlreadyDone,
    /// The outcome's time has come; the task is no longer doable.
    #[error("the outcome time has come")]
    TooLate,
    /// The ledger could not take the record.
    #[error(transparent)]
    Ledger(#[from] PlayerProgressError),
}

impl PlayerProgress {
    /// The mod's authored task, when the world has one.
    pub fn script(&self) -> Option<&TaskScript> {
        self.script.as_ref()
    }

    /// Gives the world its authored task. A save that already has one keeps
    /// its own copy.
    pub fn seed_script(&mut self, script: TaskScript) {
        if self.script.is_none() {
            self.script = Some(script);
        }
    }

    /// The ledger record running the authored task, once it was offered.
    pub fn script_task(&self) -> Option<&PlayerTask> {
        let id = self.script.as_ref()?.id.as_str();
        self.tasks
            .iter()
            .find(|task| task.lifecycle.script_id.as_deref() == Some(id))
    }

    fn script_index(&self) -> Option<usize> {
        let id = self.script.as_ref()?.id.as_str();
        self.tasks
            .iter()
            .position(|task| task.lifecycle.script_id.as_deref() == Some(id))
    }

    fn script_or_err(&self) -> Result<&TaskScript, TaskError> {
        self.script.as_ref().ok_or(TaskError::NoScript)
    }

    /// The giver asks the player for the task. Valid when it was never
    /// offered, or when an offer the player refused stands (the giver asks
    /// again).
    pub fn offer_task(
        &mut self,
        giver: NpcId,
        now: DateTime<Utc>,
    ) -> Result<PlayerTask, TaskError> {
        let script = self.script_or_err()?.clone();
        if giver != script.giver {
            return Err(TaskError::WrongNpc);
        }
        match self.script_index() {
            None => {
                let id = self.take_id()?;
                let mut task = PlayerTask {
                    id,
                    description: script.description.clone(),
                    assigned_by: script.giver,
                    location: script.site,
                    assigned_at: now,
                    status: TaskStatus::Offered,
                    started_at: None,
                    completed_at: None,
                    last_matching_action: None,
                    lifecycle: TaskLifecycle {
                        script_id: Some(script.id.clone()),
                        recipient: Some(script.recipient),
                        rev: 1,
                        ..TaskLifecycle::default()
                    },
                };
                task.lifecycle
                    .learn(script.giver, TaskFact::Offer, now, TaskSource::Player);
                self.tasks.push(task.clone());
                Ok(task)
            }
            Some(index) => {
                let task = &mut self.tasks[index];
                if task.status != TaskStatus::Offered {
                    return Err(TaskError::WrongState(Some(task.status)));
                }
                if !task.lifecycle.declined {
                    return Err(TaskError::AlreadyDone);
                }
                task.lifecycle.declined = false;
                task.lifecycle.forget(script.giver, TaskFact::Declined);
                task.lifecycle
                    .learn(script.giver, TaskFact::Offer, now, TaskSource::Player);
                task.lifecycle.rev += 1;
                Ok(task.clone())
            }
        }
    }

    /// The player takes on a standing offer from `giver`. The outcome's time
    /// is fixed from now.
    pub fn accept_offer(
        &mut self,
        giver: NpcId,
        now: DateTime<Utc>,
    ) -> Result<PlayerTask, TaskError> {
        let script = self.script_or_err()?.clone();
        let index = self.offer_index(giver)?;
        let task = &mut self.tasks[index];
        task.status = TaskStatus::Assigned;
        task.assigned_at = now;
        task.lifecycle.declined = false;
        task.lifecycle.deadline = Some(script.deadline(now));
        task.lifecycle.forget(giver, TaskFact::Declined);
        task.lifecycle
            .learn(giver, TaskFact::Accepted, now, TaskSource::Player);
        task.lifecycle.rev += 1;
        Ok(task.clone())
    }

    /// The player turns a standing offer down. The offer stays, refused.
    pub fn decline_offer(
        &mut self,
        giver: NpcId,
        now: DateTime<Utc>,
    ) -> Result<PlayerTask, TaskError> {
        self.script_or_err()?;
        let index = self.offer_index(giver)?;
        let task = &mut self.tasks[index];
        if task.lifecycle.declined {
            return Err(TaskError::AlreadyDone);
        }
        task.lifecycle.declined = true;
        task.lifecycle
            .learn(giver, TaskFact::Declined, now, TaskSource::Player);
        task.lifecycle.rev += 1;
        Ok(task.clone())
    }

    fn offer_index(&self, giver: NpcId) -> Result<usize, TaskError> {
        let script = self.script_or_err()?;
        if giver != script.giver {
            return Err(TaskError::WrongNpc);
        }
        let index = self.script_index().ok_or(TaskError::WrongState(None))?;
        match self.tasks[index].status {
            TaskStatus::Offered => Ok(index),
            other => Err(TaskError::WrongState(Some(other))),
        }
    }

    /// The player tells the recipient the message. Valid while the task is
    /// taken on, not yet delivered, and the outcome has not come.
    pub fn deliver(
        &mut self,
        recipient: NpcId,
        now: DateTime<Utc>,
    ) -> Result<PlayerTask, TaskError> {
        let script = self.script_or_err()?.clone();
        if recipient != script.recipient {
            return Err(TaskError::WrongNpc);
        }
        let index = self.script_index().ok_or(TaskError::WrongState(None))?;
        let task = &mut self.tasks[index];
        match task.status {
            TaskStatus::Assigned => {}
            TaskStatus::Delivered => return Err(TaskError::AlreadyDone),
            other => return Err(TaskError::WrongState(Some(other))),
        }
        if task
            .lifecycle
            .deadline
            .is_some_and(|deadline| now >= deadline)
        {
            return Err(TaskError::TooLate);
        }
        task.status = TaskStatus::Delivered;
        task.lifecycle.delivered_at = Some(now);
        task.lifecycle
            .learn(recipient, TaskFact::Message, now, TaskSource::Player);
        task.lifecycle.rev += 1;
        Ok(task.clone())
    }

    /// The player tells the giver the task is done. This records a claim,
    /// true or false; the giver has no way to tell until the outcome.
    pub fn report_done(
        &mut self,
        giver: NpcId,
        now: DateTime<Utc>,
    ) -> Result<PlayerTask, TaskError> {
        let index = self.held_index(giver)?;
        let task = &mut self.tasks[index];
        if task.lifecycle.claimed_done_at.is_some() {
            return Err(TaskError::AlreadyDone);
        }
        task.lifecycle.claimed_done_at = Some(now);
        task.lifecycle
            .learn(giver, TaskFact::ClaimedDone, now, TaskSource::Player);
        task.lifecycle.rev += 1;
        Ok(task.clone())
    }

    /// The player tells the giver they will not do it. Valid before the
    /// message is delivered.
    pub fn abandon(&mut self, giver: NpcId, now: DateTime<Utc>) -> Result<PlayerTask, TaskError> {
        let index = self.held_index(giver)?;
        let task = &mut self.tasks[index];
        if task.status != TaskStatus::Assigned {
            return Err(TaskError::WrongState(Some(task.status)));
        }
        task.status = TaskStatus::Abandoned;
        task.lifecycle.ended = Some(TaskEnd::Quit);
        task.lifecycle.ended_at = Some(now);
        task.lifecycle.forget(giver, TaskFact::ClaimedDone);
        task.lifecycle
            .learn(giver, TaskFact::Quit, now, TaskSource::Player);
        task.lifecycle.rev += 1;
        Ok(task.clone())
    }

    /// The index of the task the player holds from `giver`.
    fn held_index(&self, giver: NpcId) -> Result<usize, TaskError> {
        let script = self.script_or_err()?;
        if giver != script.giver {
            return Err(TaskError::WrongNpc);
        }
        let index = self.script_index().ok_or(TaskError::WrongState(None))?;
        match self.tasks[index].status {
            TaskStatus::Assigned | TaskStatus::Delivered => Ok(index),
            other => Err(TaskError::WrongState(Some(other))),
        }
    }

    /// Makes the authored outcome happen when its time has come: the truth
    /// is checked against what the player did, and the giver (and the
    /// recipient, if told) learn it. Deterministic and idempotent, so the
    /// world pump runs it on every advance, including after a save resumes
    /// and while the player is elsewhere. Returns each change made.
    pub fn resolve_due(&mut self, now: DateTime<Utc>) -> Vec<(PlayerTask, TaskTransition)> {
        let Some(script) = self.script.clone() else {
            return Vec::new();
        };
        let mut changes = Vec::new();
        for task in &mut self.tasks {
            if task.lifecycle.script_id.as_deref() != Some(script.id.as_str()) {
                continue;
            }
            let Some(deadline) = task.lifecycle.deadline else {
                continue;
            };
            if now < deadline {
                continue;
            }
            let claimed = task.lifecycle.claimed_done_at.is_some();
            let transition = match task.status {
                TaskStatus::Delivered => {
                    task.status = TaskStatus::Completed;
                    task.completed_at = Some(deadline);
                    task.lifecycle.ended = Some(TaskEnd::Verified);
                    task.lifecycle.forget(script.giver, TaskFact::ClaimedDone);
                    task.lifecycle.learn(
                        script.giver,
                        TaskFact::Kept,
                        deadline,
                        TaskSource::Witnessed,
                    );
                    if task.lifecycle.knows(script.recipient, TaskFact::Message) {
                        task.lifecycle.learn(
                            script.recipient,
                            TaskFact::LetterHeld,
                            deadline,
                            TaskSource::Witnessed,
                        );
                    }
                    TaskTransition::Verified
                }
                TaskStatus::Assigned if claimed => {
                    task.status = TaskStatus::Failed;
                    task.lifecycle.ended = Some(TaskEnd::FalseClaim);
                    task.lifecycle.forget(script.giver, TaskFact::ClaimedDone);
                    task.lifecycle.learn(
                        script.giver,
                        TaskFact::FalseClaim,
                        deadline,
                        TaskSource::Witnessed,
                    );
                    TaskTransition::FalseClaim
                }
                TaskStatus::Assigned => {
                    task.status = TaskStatus::Abandoned;
                    task.lifecycle.ended = Some(TaskEnd::Expired);
                    task.lifecycle.learn(
                        script.giver,
                        TaskFact::NeverBrought,
                        deadline,
                        TaskSource::Witnessed,
                    );
                    TaskTransition::Expired
                }
                _ => continue,
            };
            task.lifecycle.ended_at = Some(deadline);
            task.lifecycle.rev += 1;
            changes.push((task.clone(), transition));
        }
        changes
    }

    /// What `npc` knows of the authored task, as plain sentences for their
    /// dialogue input, oldest fact first. Empty when they know nothing: only
    /// what that NPC could know is ever written (the giver, what they asked
    /// and were answered; the recipient, only once the message reached them).
    pub fn knowledge_lines(&self, npc: NpcId) -> Vec<String> {
        let (Some(script), Some(task)) = (self.script.as_ref(), self.script_task()) else {
            return Vec::new();
        };
        let life = &task.lifecycle;
        let errand = if script.giver_errand.trim().is_empty() {
            errand_clause(&script.description)
        } else {
            errand_clause(&script.giver_errand)
        };
        let mut lines = Vec::new();
        if npc == script.giver {
            if life.knows(npc, TaskFact::Quit) {
                lines.push(format!(
                    "The stranger told you they will not {errand}, after agreeing to."
                ));
            } else if life.knows(npc, TaskFact::Accepted) {
                lines.push(format!("The stranger agreed to {errand}."));
            } else if life.knows(npc, TaskFact::Declined) {
                lines.push(format!(
                    "The stranger turned down your request to {errand}."
                ));
            } else if life.knows(npc, TaskFact::Offer) {
                lines.push(format!("You are asking the stranger to {errand}."));
            }
            let outcome = [
                (TaskFact::Kept, &script.giver_kept),
                (TaskFact::FalseClaim, &script.giver_false_claim),
                (TaskFact::NeverBrought, &script.giver_never_brought),
            ]
            .into_iter()
            .find(|(fact, _)| life.knows(npc, *fact));
            match outcome {
                Some((_, sentence)) => lines.push(sentence.clone()),
                None if life.knows(npc, TaskFact::ClaimedDone) => lines.push(
                    "The stranger says it is done, but you have no way yet to know if that is so."
                        .to_string(),
                ),
                None => {}
            }
        } else if npc == script.recipient {
            if life.knows(npc, TaskFact::Message) {
                lines.push(format!(
                    "The stranger told you {} {}",
                    script.giver_name, script.recipient_message
                ));
            }
            if life.knows(npc, TaskFact::LetterHeld) {
                lines.push(script.recipient_holding.clone());
            }
        }
        lines
    }

    /// Takes the next task id, making room by evicting the oldest ended task.
    fn take_id(&mut self) -> Result<PlayerTaskId, PlayerProgressError> {
        let after_existing = self
            .tasks
            .iter()
            .map(|task| task.id.0)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(PlayerProgressError::IdExhausted)?;
        let raw = self.next_task_id.max(after_existing).max(1);
        let following = raw.checked_add(1).ok_or(PlayerProgressError::IdExhausted)?;
        while self.tasks.len() >= MAX_PLAYER_TASKS {
            let Some(ended) = self.tasks.iter().position(PlayerTask::is_evictable) else {
                return Err(PlayerProgressError::ActiveTaskCapacity {
                    capacity: MAX_PLAYER_TASKS,
                });
            };
            self.tasks.remove(ended);
        }
        self.next_task_id = following;
        Ok(PlayerTaskId(raw))
    }
}

/// The task's wording as the end of "to …": the description with its first
/// letter lowered and its full stop dropped ("Tell Peig …" becomes "tell
/// Peig …").
fn errand_clause(description: &str) -> String {
    let text = description.trim().trim_end_matches('.');
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIVER: NpcId = NpcId(3);
    const RECIPIENT: NpcId = NpcId(1);
    const BYSTANDER: NpcId = NpcId(2);

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(1820, 3, day, hour, minute, 0).unwrap()
    }

    fn script() -> TaskScript {
        TaskScript {
            id: "hold-the-letters".into(),
            giver: GIVER,
            giver_name: "Róisín Connolly".into(),
            recipient: RECIPIENT,
            recipient_name: "Peig Hannigan".into(),
            site: LocationId(2),
            description: "Tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until Róisín calls for it.".into(),
            recipient_message: "asks you to hold any letter for the Connollys until she calls for it.".into(),
            outcome_after_days: 1,
            outcome_minute_of_day: 8 * 60,
            giver_kept: "Peig held the letter as you asked; the stranger kept their word.".into(),
            giver_false_claim: "The letter wasn't held; the stranger's word was false.".into(),
            giver_never_brought: "The stranger never brought your message to Peig.".into(),
            recipient_holding: "A letter came for the Connollys; you're holding it for Róisín.".into(),
            giver_errand: "tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until you call for it.".into(),
        }
    }

    fn progress() -> PlayerProgress {
        let mut progress = PlayerProgress::default();
        progress.seed_script(script());
        progress
    }

    fn assigned() -> PlayerProgress {
        let mut progress = progress();
        progress.offer_task(GIVER, at(20, 9, 0)).unwrap();
        progress.accept_offer(GIVER, at(20, 9, 5)).unwrap();
        progress
    }

    fn status(progress: &PlayerProgress) -> Option<TaskStatus> {
        progress.script_task().map(|task| task.status)
    }

    #[test]
    fn the_outcome_falls_on_the_authored_time_of_the_next_day() {
        let script = script();
        assert_eq!(script.deadline(at(20, 9, 5)), at(21, 8, 0));
        assert_eq!(script.deadline(at(20, 23, 59)), at(21, 8, 0));
        let mut same_day = script;
        same_day.outcome_after_days = 0;
        assert_eq!(same_day.deadline(at(20, 7, 0)), at(20, 8, 0));
        assert_eq!(
            same_day.deadline(at(20, 9, 0)),
            at(21, 8, 0),
            "never at or before the moment the task was taken on"
        );
    }

    #[test]
    fn the_task_runs_offer_accept_deliver_and_is_verified_at_the_outcome() {
        let mut progress = progress();
        assert_eq!(status(&progress), None);
        let offered = progress.offer_task(GIVER, at(20, 9, 0)).unwrap();
        assert_eq!(offered.status, TaskStatus::Offered);
        assert_eq!(offered.location, LocationId(2), "the authored site");
        assert_eq!(offered.lifecycle.recipient, Some(RECIPIENT));

        let assigned = progress.accept_offer(GIVER, at(20, 9, 5)).unwrap();
        assert_eq!(assigned.status, TaskStatus::Assigned);
        assert_eq!(assigned.lifecycle.deadline, Some(at(21, 8, 0)));

        let delivered = progress.deliver(RECIPIENT, at(20, 10, 0)).unwrap();
        assert_eq!(delivered.status, TaskStatus::Delivered);
        assert_eq!(delivered.lifecycle.delivered_at, Some(at(20, 10, 0)));

        assert!(progress.resolve_due(at(21, 7, 59)).is_empty());
        let changes = progress.resolve_due(at(21, 9, 30));
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1, TaskTransition::Verified);
        let done = progress.script_task().unwrap();
        assert_eq!(done.status, TaskStatus::Completed);
        assert_eq!(
            done.completed_at,
            Some(at(21, 8, 0)),
            "at the authored time, not the pump's"
        );
        assert_eq!(done.lifecycle.ended, Some(TaskEnd::Verified));
        assert!(progress.resolve_due(at(22, 8, 0)).is_empty(), "idempotent");
    }

    #[test]
    fn each_step_is_refused_from_the_wrong_state_or_the_wrong_npc() {
        let mut progress = progress();
        let now = at(20, 9, 0);
        assert_eq!(
            progress.accept_offer(GIVER, now),
            Err(TaskError::WrongState(None))
        );
        assert_eq!(
            progress.decline_offer(GIVER, now),
            Err(TaskError::WrongState(None))
        );
        assert_eq!(
            progress.deliver(RECIPIENT, now),
            Err(TaskError::WrongState(None))
        );
        assert_eq!(
            progress.report_done(GIVER, now),
            Err(TaskError::WrongState(None))
        );
        assert_eq!(
            progress.abandon(GIVER, now),
            Err(TaskError::WrongState(None))
        );
        assert_eq!(
            progress.offer_task(BYSTANDER, now),
            Err(TaskError::WrongNpc)
        );
        assert_eq!(
            progress.offer_task(RECIPIENT, now),
            Err(TaskError::WrongNpc)
        );

        progress.offer_task(GIVER, now).unwrap();
        assert_eq!(progress.offer_task(GIVER, now), Err(TaskError::AlreadyDone));
        assert_eq!(
            progress.accept_offer(BYSTANDER, now),
            Err(TaskError::WrongNpc)
        );
        assert_eq!(
            progress.deliver(RECIPIENT, now),
            Err(TaskError::WrongState(Some(TaskStatus::Offered)))
        );
        assert_eq!(
            progress.report_done(GIVER, now),
            Err(TaskError::WrongState(Some(TaskStatus::Offered)))
        );

        progress.accept_offer(GIVER, now).unwrap();
        assert_eq!(
            progress.accept_offer(GIVER, now),
            Err(TaskError::WrongState(Some(TaskStatus::Assigned)))
        );
        assert_eq!(progress.deliver(GIVER, now), Err(TaskError::WrongNpc));
        assert_eq!(progress.deliver(BYSTANDER, now), Err(TaskError::WrongNpc));
        assert_eq!(
            progress.report_done(RECIPIENT, now),
            Err(TaskError::WrongNpc)
        );
        assert_eq!(progress.abandon(BYSTANDER, now), Err(TaskError::WrongNpc));
        assert_eq!(
            progress.deliver(RECIPIENT, at(21, 8, 0)),
            Err(TaskError::TooLate)
        );

        progress.deliver(RECIPIENT, now).unwrap();
        assert_eq!(
            progress.deliver(RECIPIENT, now),
            Err(TaskError::AlreadyDone)
        );
        assert_eq!(
            progress.abandon(GIVER, now),
            Err(TaskError::WrongState(Some(TaskStatus::Delivered))),
            "a delivered message cannot be quit"
        );
    }

    #[test]
    fn a_refused_offer_stands_and_the_giver_may_ask_again() {
        let mut progress = progress();
        progress.offer_task(GIVER, at(20, 9, 0)).unwrap();
        let declined = progress.decline_offer(GIVER, at(20, 9, 1)).unwrap();
        assert_eq!(declined.status, TaskStatus::Offered, "not abandoned");
        assert!(declined.lifecycle.declined);
        assert_eq!(
            progress.decline_offer(GIVER, at(20, 9, 2)),
            Err(TaskError::AlreadyDone)
        );
        assert!(progress.knowledge_lines(GIVER)[0].contains("turned down"));

        let again = progress.offer_task(GIVER, at(20, 12, 0)).unwrap();
        assert!(!again.lifecycle.declined);
        assert!(progress.knowledge_lines(GIVER)[0].contains("You are asking the stranger"));
        let assigned = progress.accept_offer(GIVER, at(20, 12, 5)).unwrap();
        assert_eq!(assigned.status, TaskStatus::Assigned);
        assert_eq!(progress.len(), 1, "one record throughout");
    }

    #[test]
    fn the_player_can_quit_by_telling_the_giver() {
        let mut progress = assigned();
        let quit = progress.abandon(GIVER, at(20, 11, 0)).unwrap();
        assert_eq!(quit.status, TaskStatus::Abandoned);
        assert_eq!(quit.lifecycle.ended, Some(TaskEnd::Quit));
        assert!(progress.knowledge_lines(GIVER)[0].contains("will not tell Peig"));
        assert!(
            progress.resolve_due(at(21, 9, 0)).is_empty(),
            "nothing to verify"
        );
        assert_eq!(status(&progress), Some(TaskStatus::Abandoned));
        assert_eq!(
            progress.offer_task(GIVER, at(21, 9, 0)),
            Err(TaskError::WrongState(Some(TaskStatus::Abandoned)))
        );
    }

    #[test]
    fn not_delivering_expires_the_task_and_the_giver_learns_it_at_the_outcome() {
        let mut progress = assigned();
        let changes = progress.resolve_due(at(21, 8, 0));
        assert_eq!(changes[0].1, TaskTransition::Expired);
        let task = progress.script_task().unwrap();
        assert_eq!(task.status, TaskStatus::Abandoned);
        assert_eq!(task.lifecycle.ended, Some(TaskEnd::Expired));
        assert_eq!(
            progress.knowledge_lines(GIVER).last().unwrap(),
            "The stranger never brought your message to Peig."
        );
        assert!(progress.knowledge_lines(RECIPIENT).is_empty());
    }

    #[test]
    fn a_false_claim_is_unknowable_until_the_outcome_and_then_fails() {
        let mut progress = assigned();
        progress.report_done(GIVER, at(20, 11, 0)).unwrap();
        assert_eq!(
            progress.report_done(GIVER, at(20, 11, 5)),
            Err(TaskError::AlreadyDone)
        );
        assert_eq!(
            status(&progress),
            Some(TaskStatus::Assigned),
            "the claim moves nothing"
        );
        let before = progress.knowledge_lines(GIVER);
        assert_eq!(
            before.last().unwrap(),
            "The stranger says it is done, but you have no way yet to know if that is so."
        );
        let changes = progress.resolve_due(at(21, 8, 0));
        assert_eq!(changes[0].1, TaskTransition::FalseClaim);
        assert_eq!(status(&progress), Some(TaskStatus::Failed));
        let after = progress.knowledge_lines(GIVER);
        assert_eq!(
            after.last().unwrap(),
            "The letter wasn't held; the stranger's word was false."
        );
        assert!(!after.iter().any(|line| line.contains("no way yet")));
    }

    #[test]
    fn a_true_claim_is_just_as_unknowable_before_the_outcome() {
        let mut progress = assigned();
        progress.deliver(RECIPIENT, at(20, 10, 0)).unwrap();
        progress.report_done(GIVER, at(20, 11, 0)).unwrap();
        assert_eq!(
            progress.knowledge_lines(GIVER).last().unwrap(),
            "The stranger says it is done, but you have no way yet to know if that is so."
        );
        progress.resolve_due(at(21, 8, 0));
        assert_eq!(
            progress.knowledge_lines(GIVER).last().unwrap(),
            "Peig held the letter as you asked; the stranger kept their word."
        );
    }

    #[test]
    fn each_npc_knows_only_what_reached_them() {
        let mut progress = progress();
        for npc in [GIVER, RECIPIENT, BYSTANDER] {
            assert!(progress.knowledge_lines(npc).is_empty(), "before any offer");
        }
        progress.offer_task(GIVER, at(20, 9, 0)).unwrap();
        assert_eq!(
            progress.knowledge_lines(GIVER),
            [
                "You are asking the stranger to tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until you call for it."
            ]
        );
        assert!(progress.knowledge_lines(RECIPIENT).is_empty());
        progress.accept_offer(GIVER, at(20, 9, 5)).unwrap();
        assert!(progress.knowledge_lines(GIVER)[0].starts_with("The stranger agreed to tell Peig"));
        assert!(
            progress.knowledge_lines(RECIPIENT).is_empty(),
            "Peig is not told by the accept"
        );

        progress.deliver(RECIPIENT, at(20, 10, 0)).unwrap();
        assert_eq!(
            progress.knowledge_lines(RECIPIENT),
            [
                "The stranger told you Róisín Connolly asks you to hold any letter for the Connollys until she calls for it."
            ]
        );
        assert!(
            progress.knowledge_lines(BYSTANDER).is_empty(),
            "Mícheál is never told"
        );

        progress.resolve_due(at(21, 8, 0));
        assert_eq!(
            progress.knowledge_lines(RECIPIENT).last().unwrap(),
            "A letter came for the Connollys; you're holding it for Róisín."
        );
    }

    #[test]
    fn a_recipient_never_told_does_not_know_of_the_letter() {
        let mut progress = assigned();
        progress.resolve_due(at(21, 8, 0));
        assert!(progress.knowledge_lines(RECIPIENT).is_empty());
    }

    #[test]
    fn the_ledger_round_trips_and_old_ledgers_load() {
        let mut progress = assigned();
        progress.deliver(RECIPIENT, at(20, 10, 0)).unwrap();
        let json = serde_json::to_string(&progress).unwrap();
        let back: PlayerProgress = serde_json::from_str(&json).unwrap();
        assert_eq!(back, progress);

        // A ledger written before the lifecycle: no script, a plain task.
        let old = r#"{"tasks":[{"id":1,"description":"Dig the plot.","assigned_by":3,"location":2,"assigned_at":"1820-03-20T09:00:00Z","status":"in_progress"}],"next_task_id":2}"#;
        let loaded: PlayerProgress = serde_json::from_str(old).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(loaded.script().is_none());
        assert!(loaded.tasks()[0].lifecycle.is_untouched());
        assert!(
            !serde_json::to_string(&loaded)
                .unwrap()
                .contains("lifecycle")
        );
    }

    #[test]
    fn replay_keeps_the_newest_change_and_never_moves_a_task_back() {
        let mut live = assigned();
        let assigned_task = live.script_task().unwrap().clone();
        let delivered = live.deliver(RECIPIENT, at(20, 10, 0)).unwrap();
        live.resolve_due(at(21, 8, 0));
        let done = live.script_task().unwrap().clone();

        let mut replay = PlayerProgress::default();
        replay.seed_script(script());
        assert!(replay.apply_replayed_task(assigned_task.clone()).unwrap());
        assert!(replay.apply_replayed_task(delivered.clone()).unwrap());
        assert!(replay.apply_replayed_task(done.clone()).unwrap());
        assert!(!replay.apply_replayed_task(delivered).unwrap(), "stale");
        assert!(!replay.apply_replayed_task(assigned_task).unwrap(), "stale");
        assert!(
            !replay.apply_replayed_task(done.clone()).unwrap(),
            "duplicate"
        );
        assert_eq!(replay.script_task(), Some(&done));
    }

    #[test]
    fn replay_orders_a_refusal_after_its_offer_within_one_stage() {
        let mut live = progress();
        let offered = live.offer_task(GIVER, at(20, 9, 0)).unwrap();
        let declined = live.decline_offer(GIVER, at(20, 9, 1)).unwrap();
        let mut replay = PlayerProgress::default();
        replay.seed_script(script());
        assert!(replay.apply_replayed_task(offered).unwrap());
        assert!(replay.apply_replayed_task(declined.clone()).unwrap());
        assert_eq!(replay.script_task(), Some(&declined));
    }

    /// A full ledger evicts ended legacy tasks to make room but never an ended
    /// authored task: dropping it would let the giver offer it again.
    #[test]
    fn a_full_ledger_never_evicts_an_ended_authored_task() {
        let mut progress = progress();
        progress.offer_task(GIVER, at(20, 9, 0)).unwrap();
        progress.accept_offer(GIVER, at(20, 9, 4)).unwrap();
        progress.abandon(GIVER, at(20, 9, 5)).unwrap();
        assert_eq!(status(&progress), Some(TaskStatus::Abandoned));
        // Fill the ledger with ended legacy tasks, then keep assigning.
        for n in 0..MAX_PLAYER_TASKS * 2 {
            let id = progress
                .assign_task(&format!("job {n}"), NpcId(9), LocationId(1), at(20, 10, 0))
                .expect("an ended legacy task is evicted to make room");
            let task = progress.task(id).unwrap().clone();
            let mut ended = task;
            ended.status = TaskStatus::Completed;
            ended.lifecycle.rev = 1;
            progress.apply_replayed_task(ended).unwrap();
        }
        assert_eq!(
            status(&progress),
            Some(TaskStatus::Abandoned),
            "still there"
        );
        assert_eq!(
            progress.offer_task(GIVER, at(21, 9, 0)),
            Err(TaskError::WrongState(Some(TaskStatus::Abandoned))),
            "the giver cannot offer an ended task again"
        );

        // With only authored and active records in a full ledger nothing is evicted.
        let mut full = PlayerProgress::default();
        full.seed_script(script());
        full.offer_task(GIVER, at(20, 9, 0)).unwrap();
        full.accept_offer(GIVER, at(20, 9, 1)).unwrap();
        full.abandon(GIVER, at(20, 9, 2)).unwrap();
        for n in 0..MAX_PLAYER_TASKS - 1 {
            full.assign_task(
                &format!("active {n}"),
                NpcId(9),
                LocationId(1),
                at(20, 9, 3),
            )
            .unwrap();
        }
        assert_eq!(full.len(), MAX_PLAYER_TASKS);
        assert!(matches!(
            full.assign_task("one too many", NpcId(9), LocationId(1), at(20, 9, 4)),
            Err(PlayerProgressError::ActiveTaskCapacity { .. })
        ));
        assert_eq!(status(&full), Some(TaskStatus::Abandoned));
    }

    #[test]
    fn a_full_ledger_of_active_tasks_refuses_the_offer() {
        let mut progress = progress();
        for n in 0..MAX_PLAYER_TASKS {
            progress
                .assign_task(&format!("job {n}"), NpcId(9), LocationId(1), at(20, 9, 0))
                .unwrap();
        }
        assert!(matches!(
            progress.offer_task(GIVER, at(20, 9, 0)),
            Err(TaskError::Ledger(
                PlayerProgressError::ActiveTaskCapacity { .. }
            ))
        ));
    }
}

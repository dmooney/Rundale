//! The engine's side of the authored task (issue 2308,
//! `docs/design/task-engine-requirements.md` section 0).
//!
//! The intent Endpoint only proposes a classification of the player's line
//! ([`TaskChoice`]); this module decides whether the ledger and the world allow
//! it, and if so commits it to the turn's state and publishes the transition.
//! A choice that is not valid now (no offer to accept, the wrong person
//! addressed, the outcome already past) changes nothing: the line is just
//! talk. Nothing here reads a reply or the player's wording.

use limerick_types::{NpcId, PlayerTask, TaskError, TaskTransition};

use crate::intent_decision::TaskChoice;
use crate::world::WorldState;

/// Applies the player's task move to `world`, for a line spoken to
/// `addressed` alone. Returns the task's post-state when the move was valid
/// and made, and `None` when it was not (the reason is logged).
pub fn apply_task_choice(
    world: &mut WorldState,
    addressed: NpcId,
    choice: TaskChoice,
) -> Option<PlayerTask> {
    let now = world.clock.now();
    let progress = &mut world.player_progress;
    let (result, transition) = match choice {
        TaskChoice::None => return None,
        TaskChoice::Request => (progress.offer_task(addressed, now), TaskTransition::Offered),
        TaskChoice::Accept => (
            progress.accept_offer(addressed, now),
            TaskTransition::Assigned,
        ),
        TaskChoice::Decline => (
            progress.decline_offer(addressed, now),
            TaskTransition::Declined,
        ),
        TaskChoice::Deliver => (progress.deliver(addressed, now), TaskTransition::Delivered),
        TaskChoice::ReportDone => (
            progress.report_done(addressed, now),
            TaskTransition::ReportedDone,
        ),
        TaskChoice::Abandon => (progress.abandon(addressed, now), TaskTransition::Abandoned),
    };
    match result {
        Ok(task) => {
            publish(world, &task, transition, now);
            Some(task)
        }
        Err(reason) => {
            log_refusal(choice, addressed, &reason);
            None
        }
    }
}

/// Makes the authored outcome happen if its time has come, publishing each
/// change. Run by the world pump on every advance.
pub fn resolve_task_outcomes(world: &mut WorldState) -> Vec<PlayerTask> {
    let now = world.clock.now();
    let changes = world.player_progress.resolve_due(now);
    let mut tasks = Vec::with_capacity(changes.len());
    for (task, transition) in changes {
        let at = task.lifecycle.ended_at.unwrap_or(now);
        publish(world, &task, transition, at);
        tasks.push(task);
    }
    tasks
}

fn publish(
    world: &WorldState,
    task: &PlayerTask,
    transition: TaskTransition,
    timestamp: chrono::DateTime<chrono::Utc>,
) {
    world
        .event_bus
        .publish(limerick_types::GameEvent::PlayerTaskTransitioned {
            task: task.clone(),
            transition,
            timestamp,
        });
}

fn log_refusal(choice: TaskChoice, addressed: NpcId, reason: &TaskError) {
    tracing::debug!(
        ?choice,
        npc = addressed.0,
        %reason,
        "the intent's task choice is not valid now; the line is only talk"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use limerick_types::{GameEvent, LocationId, TaskScript, TaskStatus};

    const ROISIN: NpcId = NpcId(3);
    const PEIG: NpcId = NpcId(1);
    const MICHEAL: NpcId = NpcId(2);

    fn world() -> WorldState {
        let mut world = WorldState::new();
        world.player_progress.seed_script(TaskScript {
            id: "hold-letters".into(),
            giver: ROISIN,
            giver_name: "Róisín Connolly".into(),
            recipient: PEIG,
            recipient_name: "Peig Hannigan".into(),
            site: LocationId(2),
            description: "Tell Peig Hannigan to hold the letters.".into(),
            recipient_message: "asks you to hold the letters.".into(),
            outcome_after_days: 1,
            outcome_minute_of_day: 8 * 60,
            giver_kept: "kept".into(),
            giver_false_claim: "false".into(),
            giver_never_brought: "never".into(),
            recipient_holding: "holding".into(),
            giver_errand: String::new(),
        });
        world
    }

    fn status(world: &WorldState) -> Option<TaskStatus> {
        world.player_progress.script_task().map(|task| task.status)
    }

    #[test]
    fn a_valid_move_changes_the_ledger_and_publishes_one_event() {
        let mut world = world();
        let mut events = world.event_bus.subscribe();
        let task = apply_task_choice(&mut world, ROISIN, TaskChoice::Request).unwrap();
        assert_eq!(task.status, TaskStatus::Offered);
        assert_eq!(status(&world), Some(TaskStatus::Offered));
        match events.try_recv().unwrap() {
            GameEvent::PlayerTaskTransitioned {
                task, transition, ..
            } => {
                assert_eq!(transition, TaskTransition::Offered);
                assert_eq!(task.status, TaskStatus::Offered);
            }
            other => panic!("unexpected event {other:?}"),
        }
        assert!(events.try_recv().is_err(), "exactly one event");
    }

    #[test]
    fn an_invalid_move_changes_nothing_and_publishes_nothing() {
        let mut world = world();
        let mut events = world.event_bus.subscribe();
        // Every move is refused before the offer, and at the wrong person.
        for choice in [
            TaskChoice::Accept,
            TaskChoice::Decline,
            TaskChoice::Deliver,
            TaskChoice::ReportDone,
            TaskChoice::Abandon,
            TaskChoice::None,
        ] {
            assert!(apply_task_choice(&mut world, ROISIN, choice).is_none());
        }
        assert!(apply_task_choice(&mut world, MICHEAL, TaskChoice::Request).is_none());
        assert!(apply_task_choice(&mut world, PEIG, TaskChoice::Request).is_none());
        assert_eq!(status(&world), None);
        assert!(events.try_recv().is_err());
        let before = world.player_progress.clone();
        assert!(apply_task_choice(&mut world, ROISIN, TaskChoice::Request).is_some());
        assert!(
            apply_task_choice(&mut world, ROISIN, TaskChoice::Request).is_none(),
            "a second request while the offer stands is nothing"
        );
        assert_ne!(world.player_progress, before);
    }

    #[test]
    fn the_whole_errand_runs_and_the_pump_settles_it_at_the_outcome() {
        let mut world = world();
        let mut events = world.event_bus.subscribe();
        let day = Utc.with_ymd_and_hms(1820, 3, 20, 9, 0, 0).unwrap();
        world.clock = limerick_types::GameClock::new(day);
        world.clock.detach_from_wall_clock();
        for (npc, choice, expected) in [
            (ROISIN, TaskChoice::Request, TaskTransition::Offered),
            (ROISIN, TaskChoice::Accept, TaskTransition::Assigned),
            (PEIG, TaskChoice::Deliver, TaskTransition::Delivered),
            (ROISIN, TaskChoice::ReportDone, TaskTransition::ReportedDone),
        ] {
            assert!(
                apply_task_choice(&mut world, npc, choice).is_some(),
                "{choice:?}"
            );
            match events.try_recv().unwrap() {
                GameEvent::PlayerTaskTransitioned { transition, .. } => {
                    assert_eq!(transition, expected)
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(status(&world), Some(TaskStatus::Delivered));

        // Before the authored time nothing happens; at it, one verified change.
        world.clock.advance(22 * 60);
        assert!(resolve_task_outcomes(&mut world).is_empty());
        world.clock.advance(2 * 60);
        let settled = resolve_task_outcomes(&mut world);
        assert_eq!(settled.len(), 1);
        assert_eq!(status(&world), Some(TaskStatus::Completed));
        match events.try_recv().unwrap() {
            GameEvent::PlayerTaskTransitioned { transition, .. } => {
                assert_eq!(transition, TaskTransition::Verified)
            }
            other => panic!("{other:?}"),
        }
        assert!(resolve_task_outcomes(&mut world).is_empty(), "idempotent");
        assert!(events.try_recv().is_err());
    }
}

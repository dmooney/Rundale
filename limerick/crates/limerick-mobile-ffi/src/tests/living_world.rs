//! The five living-world proofs (product spec Milestone 6), through the C
//! boundary against the canonical world: memory, gossip, task, weather
//! behaviour and scheduled movement. `docs/test-plans/phase-6-test-cases.md`
//! numbers the cases; each test names its case.
//!
//! Inference is scripted at the Endpoint boundary: the test answers the
//! pending `rundale-intent` and `rundale-dialogue` calls, as the Swift host
//! does, so no model runs and every reply is fixed. The authored facts are
//! in `mods/rundale/living-world.json` and `world-sheet.txt`.
//!
//! All five proofs have landed. A proof whose issue has not would sit in a
//! `pending` module that fails on purpose; none does now.

use super::*;

const CATTLE_BUYER: &str = "cattle buyer";
const PEIG: &str = "Peig Hannigan";
const MICHEAL: &str = "Mícheál Connolly";
const ROISIN: &str = "Róisín Connolly";
/// How `/people` and the nearby list name Peig before she is introduced.
const PEIG_LOOKS: &str = "a sharp-eyed woman with a satchel of letters";

/// Walks to `place`, which must succeed.
fn go(game: &Game, place: &str) {
    let moved = game.submit(&format!("go to {place}"));
    assert_eq!(moved["terminalOutcome"], "succeeded", "{place}: {moved}");
}

fn wait(game: &Game, minutes: u32) {
    command(game, &format!("/wait {minutes}"));
}

/// The clock as `HH:MM`, from `/debug clock`.
fn clock(game: &Game) -> String {
    let view = command(game, "/debug clock");
    let rest = view
        .split("Game time: ")
        .nth(1)
        .unwrap_or_else(|| panic!("no clock in {view}"));
    rest[..5].to_string()
}

/// Sends `text` and answers the intent call as speech to `who`, returning
/// the pending dialogue call. The caller resolves it.
fn say(game: &Game, who: &str, text: &str) -> Value {
    game.submit(text);
    for _ in 0..4 {
        let pending = game.pending();
        assert!(!pending.is_null(), "{text}: no pending call");
        match pending["endpoint"]["role"].as_str() {
            Some("dialogue") => return pending,
            Some("intent") => {
                let option = option_named(&pending["input"], "present", who);
                game.resolve(&pending, talk_decision(&option, 0.95));
            }
            other => panic!("unexpected Endpoint role {other:?}"),
        }
    }
    panic!("{text}: no dialogue call for {who}");
}

/// Says `text` to `who`, answers with `reply`, and returns the dialogue
/// input the Endpoint was given: what `who` knew when answering.
fn hear(game: &Game, who: &str, text: &str, reply: &str) -> Value {
    let pending = say(game, who, text);
    assert_eq!(pending["input"]["aboutYou"]["name"], who);
    let input = pending["input"].clone();
    let done = game.resolve(&pending, json!({ "dialogue": reply }));
    assert_eq!(done["terminalOutcome"], "succeeded", "{done}");
    input
}

fn stranger(input: &Value) -> String {
    input["thisMoment"]["theStranger"]
        .as_str()
        .unwrap()
        .to_string()
}

fn gossip_of(game: &Game, who: &str) -> String {
    command(game, &format!("/debug gossip {who}"))
}

fn people_here(game: &Game) -> Vec<String> {
    people(&game.snapshot())
}

mod memory {
    use super::*;

    /// P6-01: the player gives a name and says what they are about to
    /// Mícheál. He remembers both as state (`/debug memory`), they reach his
    /// next dialogue input, a relaunch keeps them, and Róisín, who was not
    /// told, still sees a stranger. A repeat on a new game gives the same
    /// before and after.
    #[test]
    fn a_name_and_fact_given_to_one_npc_are_remembered_by_that_npc_across_a_relaunch() {
        for run in 1..=2 {
            let (mut game, _) = Game::new();
            game.go_to_the_cottage();

            let before = hear(&game, MICHEAL, "Good morning to you.", "And to you.");
            assert!(
                stranger(&before).starts_with("A stranger you have never seen"),
                "run {run}: {}",
                stranger(&before)
            );
            assert!(!command(&game, "/debug memory Mícheál").contains("Seán"));
            assert!(command(&game, "/debug memory Mícheál").contains("(nothing)"));

            hear(
                &game,
                MICHEAL,
                "My name is Seán and I am looking for work droving yearlings.",
                "Is that so, Seán? I might have work for you.",
            );
            let memory = command(&game, "/debug memory Mícheál");
            assert!(memory.contains("Seán"), "run {run}: {memory}");
            assert!(
                memory.contains("fact: I am looking for work droving yearlings."),
                "run {run}: the fact is held as state: {memory}"
            );

            let after = hear(&game, MICHEAL, "Do you remember my name?", "I do, Seán.");
            assert!(stranger(&after).contains("Seán"), "run {run}: {after}");
            assert!(
                stranger(&after)
                    .contains("They told you: \"I am looking for work droving yearlings.\""),
                "run {run}: the fact reaches his dialogue input: {after}"
            );

            game.relaunch();
            assert!(command(&game, "/debug memory Mícheál").contains("Seán"));
            let resumed = hear(&game, MICHEAL, "And what would you pay?", "A fair price.");
            assert!(
                stranger(&resumed).contains("Seán"),
                "run {run}: the memory survives the relaunch: {resumed}"
            );
            assert!(
                stranger(&resumed).contains("looking for work droving yearlings"),
                "run {run}: the fact survives the relaunch: {resumed}"
            );

            let roisin = hear(&game, ROISIN, "Good morning to you.", "And to you.");
            assert!(
                !stranger(&roisin).contains("Seán") && !stranger(&roisin).contains("yearlings"),
                "run {run}: Róisín was not told: {roisin}"
            );
        }
    }
}

mod gossip {
    use super::*;

    /// P6-02: before propagation only the source knows the fact; Peig and
    /// Róisín answer without it, and a relaunch changes nothing.
    #[test]
    fn the_fact_starts_with_its_source_alone_and_nobody_else_acts_on_it() {
        for run in 1..=2 {
            let (mut game, _) = Game::new();
            for _ in 0..2 {
                let overview = command(&game, "/debug gossip");
                assert!(overview.contains(CATTLE_BUYER), "run {run}: {overview}");
                assert!(overview.contains("source=NPC#2, known_by=1"), "{overview}");
                assert!(gossip_of(&game, "Mícheál").contains(CATTLE_BUYER));
                assert!(gossip_of(&game, "Róisín").contains("(0 items)"));
                assert!(gossip_of(&game, "Peig").contains("(0 items)"));
                game.relaunch();
            }

            // The player goes straight to the cottage, so the Connollys are
            // together only while the player is one step away for the single
            // gossip roll of this first turn (seeded by the game hour, so
            // it is the same in every run).
            go(&game, "Connolly Cottage");
            let roisin = hear(&game, ROISIN, "Good morning to you.", "And to you.");
            assert!(
                !roisin.to_string().contains(CATTLE_BUYER),
                "run {run}: Róisín has not heard it yet: {roisin}"
            );
            go(&game, "Kilteevan Village");
            wait(&game, 60);
            let peig = hear(&game, PEIG, "Good morning to you.", "And to you.");
            assert!(
                !peig.to_string().contains(CATTLE_BUYER),
                "run {run}: Peig is not told: {peig}"
            );
        }
    }

    /// P6-03: with the player away from the cottage, the fact
    /// spreads from Mícheál to Róisín as saved state and to no one
    /// else. Róisín then shows it in her next reply's context, the save
    /// keeps it, and Peig is never told. A repeat on a new game
    /// spreads it again.
    #[test]
    fn the_fact_reaches_roisin_from_micheal_and_never_peig() {
        for run in 1..=2 {
            let (mut game, _) = Game::new();
            // The player stays in the village, away from the cottage.
            let mut hours = 0;
            while !gossip_of(&game, "Róisín").contains(CATTLE_BUYER) {
                hours += 1;
                assert!(
                    hours <= 24,
                    "run {run}: the fact never reached Róisín in a game day"
                );
                wait(&game, 60);
            }
            assert!(gossip_of(&game, "Mícheál").contains(CATTLE_BUYER));
            assert!(gossip_of(&game, "Mícheál").contains("the source"));
            assert!(
                gossip_of(&game, "Róisín").contains("heard from Mícheál Connolly"),
                "{}",
                gossip_of(&game, "Róisín")
            );
            assert!(gossip_of(&game, "Peig").contains("(0 items)"));

            game.relaunch();
            assert!(gossip_of(&game, "Róisín").contains(CATTLE_BUYER));
            assert!(gossip_of(&game, "Róisín").contains("heard from Mícheál Connolly"));
            assert!(gossip_of(&game, "Peig").contains("(0 items)"));

            go(&game, "Connolly Cottage");
            let roisin = hear(&game, ROISIN, "Any news on the road?", "A buyer was about.");
            // She heard it from Mícheál, and her input says so.
            let knows = roisin["aboutYou"]["knows"].as_array().unwrap();
            let told: Vec<_> = knows
                .iter()
                .filter_map(|line| line.as_str())
                .filter(|line| line.contains(CATTLE_BUYER))
                .collect();
            assert_eq!(told.len(), 1, "run {run}: {knows:?}");
            assert!(
                told[0].starts_with("Mícheál Connolly told you: "),
                "run {run}: Róisín's context says who told her: {told:?}"
            );
            go(&game, "Letter Office");
            // Peig is in the village from 08:00 to 09:00, so how long the
            // spread took decides whether she is at her counter yet.
            let mut waits = 0;
            while people_here(&game).is_empty() {
                waits += 1;
                assert!(waits <= 12, "run {run}: Peig never reached her counter");
                wait(&game, 15);
            }
            let peig = hear(&game, PEIG, "Any news on the road?", "None that I know.");
            assert!(
                !peig.to_string().contains(CATTLE_BUYER),
                "run {run}: Peig is never told: {peig}"
            );
        }
    }
}

mod movement {
    use super::*;

    /// P6-05: Peig walks Letter Office to village at 07:00 and back at
    /// 09:00. `/people`, who can be spoken to, and the save agree at each
    /// point, including a save made on the walk out (07:00, before she
    /// has left) and one made on the walk back (09:01). A repeat on a new
    /// game gives the same sequence.
    #[test]
    fn peig_is_in_the_village_from_eight_to_nine_and_the_save_agrees() {
        for run in 1..=2 {
            let (mut game, _) = Game::new();
            assert_eq!(clock(&game), "07:00");
            assert!(
                command(&game, "/debug schedule Peig").contains("07:00-08:00  Kilteevan Village"),
                "run {run}"
            );
            assert!(
                people_here(&game).is_empty(),
                "run {run}: she is still on the way out at 07:00"
            );

            // A save made on the walk out resumes mid-walk, not in either place.
            game.relaunch();
            assert_eq!(clock(&game), "07:00", "run {run}: resumed on the walk out");
            assert!(people_here(&game).is_empty(), "run {run}: after relaunch");

            wait(&game, 60);
            assert_eq!(clock(&game), "08:00");
            assert_eq!(people_here(&game), [PEIG_LOOKS], "run {run}");
            assert!(command(&game, "/people").contains("satchel of letters"));
            let input = hear(&game, PEIG, "Good morning to you.", "And to you.");
            assert_eq!(input["thisMoment"]["where"], "Kilteevan Village");

            game.relaunch();
            assert_eq!(
                people_here(&game),
                [PEIG_LOOKS],
                "run {run}: relaunch at 08:00"
            );

            wait(&game, 59);
            assert_eq!(clock(&game), "08:59");
            assert_eq!(people_here(&game), [PEIG_LOOKS], "run {run}");

            // 09:01: she has left and is on the lane, in neither place.
            wait(&game, 2);
            assert_eq!(clock(&game), "09:01");
            assert!(people_here(&game).is_empty(), "run {run}: walking back");
            assert!(command(&game, "/people").contains("No one else is here"));
            game.submit("Good morning to you.");
            let pending = game.pending();
            assert!(
                pending.is_null() || pending["endpoint"]["role"] == "intent",
                "{pending}"
            );
            if !pending.is_null() {
                assert!(
                    pending["input"]["present"].as_array().unwrap().is_empty(),
                    "nobody can be spoken to: {pending}"
                );
                game.resolve(&pending, talk_decision("no_one", 0.95));
            }

            game.relaunch();
            assert_eq!(clock(&game), "09:01", "run {run}: the save was mid-walk");
            assert!(people_here(&game).is_empty(), "run {run}: after relaunch");

            wait(&game, 10);
            assert!(people_here(&game).is_empty());
            go(&game, "Letter Office");
            assert_eq!(
                people_here(&game),
                [PEIG_LOOKS],
                "run {run}: at her counter"
            );
            let input = hear(&game, PEIG, "Where were you this morning?", "On the road.");
            assert_eq!(input["thisMoment"]["where"], "Letter Office");

            game.relaunch();
            assert_eq!(people_here(&game), [PEIG_LOOKS], "run {run}");
        }
    }
}

mod weather {
    use super::*;

    /// P6-04 (#2198): in heavy rain Peig does not walk to the village at
    /// 07:00. At 08:00 the village is empty, she is at the Letter Office,
    /// and the save agrees. In clear weather the same game minute puts her
    /// in the village. A repeat gives the same outcomes.
    #[test]
    fn heavy_rain_keeps_peig_at_the_letter_office() {
        for run in 1..=2 {
            for (weather, in_village) in [("heavy rain", false), ("clear", true)] {
                let (mut game, _) = Game::new();
                assert!(
                    command(&game, &format!("/weather {weather}")).contains("The weather shifts"),
                    "run {run}"
                );
                wait(&game, 60);
                assert_eq!(clock(&game), "08:00");
                assert_eq!(
                    people_here(&game).is_empty(),
                    !in_village,
                    "run {run}, {weather}: {:?}",
                    people_here(&game)
                );
                game.relaunch();
                assert_eq!(people_here(&game).is_empty(), !in_village, "run {run}");
                // The save kept the weather the rule read, not just Peig's place.
                let kept = if in_village { "clear" } else { "heavy rain" };
                assert!(
                    command(&game, "/weather")
                        .to_lowercase()
                        .contains(&format!("the weather is {kept}")),
                    "run {run}, {weather}"
                );

                if in_village {
                    assert_eq!(people_here(&game), [PEIG_LOOKS], "run {run}, clear");
                    let input = hear(&game, PEIG, "Fine day.", "It is that.");
                    assert_eq!(input["thisMoment"]["where"], "Kilteevan Village");
                } else {
                    go(&game, "Letter Office");
                    assert_eq!(people_here(&game), [PEIG_LOOKS], "run {run}, {weather}");
                    let input = hear(&game, PEIG, "Terrible weather.", "It is that.");
                    assert_eq!(input["thisMoment"]["where"], "Letter Office");
                    assert!(
                        input["thisMoment"]["weather"]
                            .as_str()
                            .unwrap()
                            .contains("Rain"),
                        "{input}"
                    );
                }
            }
        }
    }
}

mod task {
    use super::*;

    const MESSAGE: &str = "The stranger told you Róisín Connolly asks you to hold any letter for the Connollys until she calls for it.";
    const ASKING: &str = "You are asking the stranger to tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until Róisín calls for it.";
    const AGREED: &str = "The stranger agreed to tell Peig Hannigan";
    const NO_WAY: &str =
        "The stranger says it is done, but you have no way yet to know if that is so.";
    const KEPT: &str = "Peig held the letter as you asked; the stranger kept their word.";
    const FALSE_CLAIM: &str = "The letter wasn't held; the stranger's word was false.";
    const NEVER_BROUGHT: &str = "The stranger never brought your message to Peig.";
    const HOLDING: &str = "A letter came for the Connollys; you're holding it for Róisín.";

    /// `/debug tasks`: the true state and each NPC's view.
    fn tasks(game: &Game) -> String {
        command(game, "/debug tasks")
    }

    /// `HH:MM` and `YYYY-MM-DD` from `/debug clock`.
    fn now(game: &Game) -> (String, String) {
        let view = command(game, "/debug clock");
        let rest = view
            .split("Game time: ")
            .nth(1)
            .unwrap_or_else(|| panic!("no clock in {view}"));
        (rest[..5].to_string(), rest[6..16].to_string())
    }

    /// Waits to 08:00 the next game day, the authored outcome of a task taken
    /// on today. The outcome itself happens in the pump on the next turn.
    fn wait_for_the_letter(game: &Game) {
        let (_, day) = now(game);
        for _ in 0..40 {
            let (time, today) = now(game);
            if today > day && time.as_str() >= "08:00" {
                return;
            }
            wait(game, 120);
        }
        panic!("the next morning never came");
    }

    /// Sends `text` to `who` with the intent answering `task` at confidence
    /// `p` (and speech to `who`), returning the intent input and the pending
    /// dialogue call. The caller resolves it.
    fn say_task(game: &Game, who: &str, text: &str, task: &str, p: f64) -> (Value, Value) {
        game.submit(text);
        let mut intent_input = Value::Null;
        for _ in 0..4 {
            let pending = game.pending();
            assert!(!pending.is_null(), "{text}: no pending call");
            match pending["endpoint"]["role"].as_str() {
                Some("dialogue") => return (intent_input, pending),
                Some("intent") => {
                    intent_input = pending["input"].clone();
                    let option = option_named(&pending["input"], "present", who);
                    let mut decision = talk_decision(&option, 0.95);
                    decision["task"] =
                        json!({"choice": task, "confidence": p, "probabilities": {task: p}});
                    game.resolve(&pending, decision);
                }
                other => panic!("unexpected Endpoint role {other:?}"),
            }
        }
        panic!("{text}: no dialogue call for {who}");
    }

    /// Says `text` to `who` with the intent's task answer, replies, and
    /// returns what `who` was told: the dialogue input.
    fn hear_task(game: &Game, who: &str, text: &str, task: &str, reply: &str) -> Value {
        let (_, pending) = say_task(game, who, text, task, 0.95);
        assert_eq!(pending["input"]["aboutYou"]["name"], who);
        let input = pending["input"].clone();
        let done = game.resolve(&pending, json!({ "dialogue": reply }));
        assert_eq!(done["terminalOutcome"], "succeeded", "{done}");
        input
    }

    fn tasks_in(intent: &Value) -> Vec<(String, String)> {
        intent["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| {
                (
                    task["person"].as_str().unwrap().to_string(),
                    task["situation"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    fn here(game: &Game) -> String {
        game.snapshot()["readModel"]["scene"]["name"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Goes to `place` by the village, which joins every place.
    fn walk_to(game: &Game, place: &str) {
        if here(game) == place {
            return;
        }
        if here(game) != "Kilteevan Village" {
            go(game, "Kilteevan Village");
        }
        if place != "Kilteevan Village" {
            go(game, place);
        }
    }

    /// Walks to the Letter Office and waits until Peig is there.
    fn reach_peig(game: &Game) {
        walk_to(game, "Letter Office");
        for _ in 0..20 {
            if people_here(game) == [PEIG_LOOKS] {
                return;
            }
            wait(game, 30);
        }
        panic!("Peig never came to the Letter Office");
    }

    /// Back to the cottage, from wherever the player is.
    fn return_to_roisin(game: &Game) {
        walk_to(game, "Connolly Cottage");
    }

    /// At the cottage: asks Róisín, who offers the errand, and agrees.
    fn take_on_the_errand(game: &Game) {
        let asked = hear_task(
            game,
            ROISIN,
            "Is there anything I can do for you?",
            "request",
            "Would you tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until I call for it?",
        );
        assert!(stranger(&asked).contains(ASKING), "{asked}");
        let agreed = hear_task(
            game,
            ROISIN,
            "I will tell her.",
            "accept",
            "God bless you for it.",
        );
        assert!(stranger(&agreed).contains(AGREED), "{agreed}");
        assert!(tasks(game).contains("[assigned]"));
    }

    /// P6-06 (#2308): Róisín asks the player to have Peig hold the
    /// Connollys' letters. Each step is the intent Endpoint's `task` answer
    /// acted on by the engine: the ledger moves offered, assigned, delivered,
    /// and the authored outcome (a letter at 08:00 the next day) completes it
    /// as verified. Each NPC is told only what reached them: Peig nothing
    /// until she is told, and Róisín only "says it is done" until the letter
    /// comes. A relaunch at each stage keeps the state.
    #[test]
    fn the_task_is_offered_taken_on_delivered_and_verified_through_the_world() {
        for run in 1..=2 {
            let (mut game, _) = Game::new();
            game.go_to_the_cottage();

            // Before: no task, and nobody has been told anything.
            let before = tasks(&game);
            assert!(before.contains("(no tasks)"), "run {run}: {before}");
            assert!(before.contains("Peig Hannigan: (nothing)"), "{before}");
            let calm = hear(&game, ROISIN, "Good morning to you.", "And to you.");
            assert!(
                stranger(&calm).starts_with("A stranger you have never seen"),
                "run {run}: {}",
                stranger(&calm)
            );

            // The request is the intent's answer: she offers the errand. The
            // offer is state before she speaks, so her input carries it; the
            // other person in the room sees nothing of it.
            let (intent, pending) = say_task(
                &game,
                ROISIN,
                "Is there anything I can do for you?",
                "request",
                0.95,
            );
            assert!(tasks_in(&intent).is_empty(), "no task to judge yet");
            assert!(stranger(&pending["input"]).contains(ASKING), "{pending}");
            let done = game.resolve(
                &pending,
                json!({"dialogue": "Would you tell Peig Hannigan at the Letter Office to hold any letter that comes for the Connollys until I call for it?"}),
            );
            assert_eq!(done["terminalOutcome"], "succeeded", "{done}");
            let offered = tasks(&game);
            assert!(
                offered.contains("[offered]") && offered.contains("hold any letter"),
                "run {run}: {offered}"
            );
            let micheal = hear(&game, MICHEAL, "Good morning to you.", "And to you.");
            assert!(
                !stranger(&micheal).contains("Peig Hannigan at the Letter Office"),
                "run {run}: Mícheál knows nothing of it: {micheal}"
            );
            game.relaunch();
            assert_eq!(tasks(&game), offered, "run {run}: the offer is saved");

            // Accepting: the intent now has the offer to judge, and her next
            // input says the stranger agreed.
            let (intent, pending) = say_task(&game, ROISIN, "I will tell her.", "accept", 0.95);
            assert_eq!(
                tasks_in(&intent),
                [(ROISIN.to_string(), "offer_pending".to_string())],
                "run {run}"
            );
            assert!(stranger(&pending["input"]).contains(AGREED), "{pending}");
            game.resolve(&pending, json!({"dialogue": "God bless you for it."}));
            let assigned = tasks(&game);
            assert!(assigned.contains("[assigned]"), "run {run}: {assigned}");
            assert!(
                assigned.contains("outcome at Tue 21 Mar 08:00"),
                "run {run}: the deadline is the authored outcome: {assigned}"
            );
            game.relaunch();
            assert_eq!(tasks(&game), assigned, "run {run}: the task is saved");

            // At the Letter Office Peig has not been told, and the intent is
            // offered the errand's message for her.
            reach_peig(&game);
            let (intent, pending) = say_task(&game, PEIG, "Good morning to you.", "none", 0.95);
            assert_eq!(
                tasks_in(&intent),
                [(PEIG.to_string(), "message_for_them".to_string())],
                "run {run}"
            );
            assert!(
                !stranger(&pending["input"]).contains("Róisín Connolly asks you"),
                "run {run}: Peig is not told: {}",
                stranger(&pending["input"])
            );
            game.resolve(&pending, json!({"dialogue": "Good morning."}));

            // Delivering: the engine moves the task, and Peig's input says the
            // stranger told her, as it reaches her.
            let (_, pending) = say_task(
                &game,
                PEIG,
                "Róisín asks you to hold any letter that comes for the Connollys until she calls for it.",
                "deliver",
                0.95,
            );
            assert!(stranger(&pending["input"]).contains(MESSAGE), "{pending}");
            game.resolve(&pending, json!({"dialogue": "I will hold them."}));
            let delivered = tasks(&game);
            assert!(delivered.contains("[delivered]"), "run {run}: {delivered}");
            game.relaunch();
            assert_eq!(tasks(&game), delivered, "run {run}: delivery is saved");

            // Telling Róisín it is done is only a claim: she cannot yet tell,
            // and the task is not completed by it.
            return_to_roisin(&game);
            let (intent, pending) = say_task(
                &game,
                ROISIN,
                "I told Peig, it's done.",
                "report_done",
                0.95,
            );
            assert_eq!(
                tasks_in(&intent),
                [(ROISIN.to_string(), "delivered_for_them".to_string())],
                "run {run}"
            );
            let told = stranger(&pending["input"]);
            assert!(told.contains(NO_WAY), "run {run}: {told}");
            assert!(!told.contains(KEPT), "run {run}: {told}");
            game.resolve(&pending, json!({"dialogue": "Thank you."}));
            let claimed = tasks(&game);
            assert!(
                claimed.contains("[delivered]") && claimed.contains("player claimed done"),
                "run {run}: {claimed}"
            );
            game.relaunch();
            assert_eq!(tasks(&game), claimed, "run {run}: the claim is saved");

            // The letter comes at 08:00 the next day. The pump makes it
            // happen on the next turn, the truth is checked, and she learns it.
            wait_for_the_letter(&game);
            let settled = tasks(&game);
            assert!(settled.contains("[completed]"), "run {run}: {settled}");
            assert!(settled.contains("ended Verified"), "{settled}");
            assert!(
                settled.contains(KEPT) && settled.contains(HOLDING),
                "{settled}"
            );
            let roisin = hear(&game, ROISIN, "Any word from the office?", "None yet.");
            assert!(stranger(&roisin).contains(KEPT), "run {run}: {roisin}");
            assert!(!stranger(&roisin).contains(NO_WAY), "run {run}: {roisin}");
            game.relaunch();
            assert!(tasks(&game).contains("[completed]"), "run {run}");

            // Peig, who was told, knows the letter has come; Mícheál, never.
            reach_peig(&game);
            let peig = hear(&game, PEIG, "Any post today?", "A letter, aye.");
            assert!(stranger(&peig).contains(MESSAGE), "run {run}: {peig}");
            assert!(stranger(&peig).contains(HOLDING), "run {run}: {peig}");
        }
    }

    /// A lie: claiming it done without delivering. She cannot tell, at the
    /// time or by the state, until the letter comes; then the truth is
    /// checked, she learns the word was false, and Peig never knew.
    #[test]
    fn a_false_claim_cannot_be_checked_until_the_letter_comes_and_then_fails() {
        let (game, _) = Game::new();
        game.go_to_the_cottage();
        take_on_the_errand(&game);

        let claim = hear_task(
            &game,
            ROISIN,
            "I told Peig, it's done.",
            "report_done",
            "Thank you.",
        );
        assert!(stranger(&claim).contains(NO_WAY), "{claim}");
        assert!(tasks(&game).contains("[assigned]"), "a claim moves nothing");
        let again = hear(&game, ROISIN, "Did you doubt me?", "I cannot say.");
        assert!(stranger(&again).contains(NO_WAY), "{again}");

        wait_for_the_letter(&game);
        let settled = tasks(&game);
        assert!(settled.contains("[failed]"), "{settled}");
        assert!(settled.contains("ended FalseClaim"), "{settled}");
        let roisin = hear(&game, ROISIN, "Any word?", "I have heard.");
        assert!(stranger(&roisin).contains(FALSE_CLAIM), "{roisin}");
        assert!(!stranger(&roisin).contains(NO_WAY), "{roisin}");
        assert!(
            settled.contains("Peig Hannigan: (nothing)"),
            "Peig was never told, so knows of no letter held: {settled}"
        );
    }

    /// A task never delivered ends at the letter: the giver learns the
    /// stranger never brought the message.
    #[test]
    fn a_task_never_delivered_expires_when_the_letter_comes() {
        let (game, _) = Game::new();
        game.go_to_the_cottage();
        take_on_the_errand(&game);
        wait_for_the_letter(&game);
        let settled = tasks(&game);
        assert!(settled.contains("[abandoned]"), "{settled}");
        assert!(settled.contains("ended Expired"), "{settled}");
        let roisin = hear(&game, ROISIN, "Good morning.", "And to you.");
        assert!(stranger(&roisin).contains(NEVER_BROUGHT), "{roisin}");
    }

    /// The player quits by telling the giver. The task is abandoned at once
    /// and the letter later changes nothing.
    #[test]
    fn telling_the_giver_they_will_not_do_it_abandons_the_task() {
        let (mut game, _) = Game::new();
        game.go_to_the_cottage();
        take_on_the_errand(&game);
        let quit = hear_task(
            &game,
            ROISIN,
            "I can't do that for you after all.",
            "abandon",
            "Then I will ask another.",
        );
        assert!(
            stranger(&quit).contains("The stranger told you they will not tell Peig"),
            "{quit}"
        );
        let abandoned = tasks(&game);
        assert!(
            abandoned.contains("[abandoned]") && abandoned.contains("ended Quit"),
            "{abandoned}"
        );
        wait_for_the_letter(&game);
        let later = tasks(&game);
        assert!(later.contains("ended Quit"), "{later}");
        assert!(!later.contains(NEVER_BROUGHT), "{later}");
        game.relaunch();
        assert!(tasks(&game).contains("ended Quit"));
    }

    /// Declining leaves the offer standing but refused; she may ask again,
    /// and the task is not abandoned.
    #[test]
    fn a_declined_offer_lapses_and_the_giver_may_offer_again() {
        let (mut game, _) = Game::new();
        game.go_to_the_cottage();
        hear_task(
            &game,
            ROISIN,
            "Is there anything I can do for you?",
            "request",
            "Would you tell Peig Hannigan to hold the letters?",
        );
        let declined = hear_task(
            &game,
            ROISIN,
            "I'm sorry, I can't today.",
            "decline",
            "Another time, then.",
        );
        assert!(
            stranger(&declined).contains("The stranger turned down your request"),
            "{declined}"
        );
        let view = tasks(&game);
        assert!(view.contains("[offered, declined]"), "{view}");
        assert!(!view.contains("abandoned"), "{view}");
        game.relaunch();
        assert!(tasks(&game).contains("[offered, declined]"));

        let again = hear_task(
            &game,
            ROISIN,
            "Have you anything after all?",
            "request",
            "Would you tell Peig Hannigan to hold the letters?",
        );
        assert!(stranger(&again).contains(ASKING), "{again}");
        assert!(!stranger(&again).contains("turned down"), "{again}");
        take_on_the_errand_after_offer(&game);
    }

    fn take_on_the_errand_after_offer(game: &Game) {
        hear_task(game, ROISIN, "Aye, I will.", "accept", "Thank you.");
        assert!(tasks(game).contains("[assigned]"));
        assert_eq!(
            command(game, "/debug tasks").matches("Task #").count(),
            1,
            "one record throughout"
        );
    }

    /// A task answer that is not valid now, is aimed at the wrong person, or
    /// is not confident changes nothing: the line is only talk.
    #[test]
    fn a_task_answer_that_is_invalid_unsure_or_misaddressed_changes_nothing() {
        let (game, _) = Game::new();
        game.go_to_the_cottage();
        let nothing = tasks(&game);

        // No offer yet: nothing to accept, decline, deliver, report or quit.
        for (text, answer) in [
            ("Yes, I will.", "accept"),
            ("No, I won't.", "decline"),
            ("Róisín asks you to hold her letters.", "deliver"),
            ("It's done.", "report_done"),
            ("I give it up.", "abandon"),
        ] {
            hear_task(&game, ROISIN, text, answer, "Hm.");
            assert_eq!(tasks(&game), nothing, "{answer} before any offer");
        }
        // Not confident: below the threshold is speech.
        let (_, pending) = say_task(
            &game,
            ROISIN,
            "Is there anything I can do for you?",
            "request",
            0.79,
        );
        game.resolve(&pending, json!({"dialogue": "Not that I know of."}));
        assert_eq!(tasks(&game), nothing, "an unsure request is speech");
        // Asked of someone who is not the giver.
        hear_task(
            &game,
            MICHEAL,
            "Is there anything I can do for you?",
            "request",
            "Not for me.",
        );
        assert_eq!(tasks(&game), nothing, "Mícheál has no errand to offer");
        // An answer the engine does not know is no answer.
        hear_task(&game, ROISIN, "Anything at all?", "marry_her", "No.");
        assert_eq!(tasks(&game), nothing);

        // With the task taken on, answers aimed at the wrong person, or that
        // the state does not allow, move nothing.
        take_on_the_errand(&game);
        let assigned = tasks(&game);
        for (who, text, answer) in [
            (ROISIN, "Aye, I will.", "accept"),
            (ROISIN, "Róisín asks you to hold her letters.", "deliver"),
            (MICHEAL, "I told Peig, it's done.", "report_done"),
            (MICHEAL, "I can't do it.", "abandon"),
            (ROISIN, "Is there anything else?", "request"),
        ] {
            hear_task(&game, who, text, answer, "Hm.");
            assert_eq!(tasks(&game), assigned, "{who}: {answer}");
        }
    }

    /// A stopped turn commits nothing, including the task move it carried.
    #[test]
    fn a_stopped_turn_does_not_offer_the_task() {
        let (game, _) = Game::new();
        game.go_to_the_cottage();
        let nothing = tasks(&game);
        let (_, pending) = say_task(
            &game,
            ROISIN,
            "Is there anything I can do for you?",
            "request",
            0.95,
        );
        assert!(stranger(&pending["input"]).contains(ASKING));
        let stopped = game.op(json!({"op": "stop"}));
        assert_eq!(stopped["terminalOutcome"], "cancelled", "{stopped}");
        assert_eq!(tasks(&game), nothing, "the offer died with the turn");
        let calm = hear(&game, ROISIN, "Good morning.", "And to you.");
        assert!(
            !stranger(&calm).contains(ASKING),
            "she has not asked: {calm}"
        );
    }
}

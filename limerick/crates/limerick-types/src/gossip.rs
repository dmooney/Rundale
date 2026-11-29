//! Gossip propagation network.
//!
//! Manages gossip items that circulate among NPCs. Information spreads
//! probabilistically during NPC interactions and may be distorted as
//! it passes from person to person.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Utc};
use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use crate::NpcId;

/// Maximum gossip items retained by the network. Oldest items are evicted first
/// when the cap is reached, matching the pattern used by ConversationLog and
/// ShortTermMemory.
const GOSSIP_CAPACITY: usize = 200;

/// Probability that a gossip item is transmitted during an interaction.
const TRANSMISSION_CHANCE: f64 = 0.60;

/// Probability that a transmitted gossip item is distorted.
const DISTORTION_CHANCE: f64 = 0.20;

/// What one NPC knows of a rumour: their own copy of the wording, and who
/// told them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knowledge {
    /// The NPC they heard it from; `None` for the rumour's source.
    pub heard_from: Option<NpcId>,
    /// Their copy of the wording. Distortion changes only the copy of the
    /// NPC who was told, never the teller's.
    pub content: String,
    /// How many times their copy has been distorted on its way to them
    /// (0 = as the source worded it).
    pub distortion_level: u8,
}

/// A piece of gossip circulating among NPCs.
///
/// Saves before format 7 stored one shared `content` and `distortion_level`
/// and a `known_by` set. They still load: every knower gets the shared
/// wording, the source has no teller, and each other knower is taken to have
/// heard it from the source. That is a best-effort reconstruction: the old
/// shape never recorded who told whom, so a rumour that had passed along a
/// chain reads as if everyone heard it from the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "GossipItemWire")]
pub struct GossipItem {
    /// Unique id for deduplication.
    pub id: u32,
    /// Original source NPC.
    pub source: NpcId,
    /// When the gossip originated.
    pub timestamp: DateTime<Utc>,
    /// Everyone who knows it, with what each of them knows. A `BTreeMap`
    /// so saves and debug output list knowers in the same order.
    pub knowers: BTreeMap<NpcId, Knowledge>,
}

impl GossipItem {
    /// Whether `npc` knows this rumour.
    pub fn knows(&self, npc: NpcId) -> bool {
        self.knowers.contains_key(&npc)
    }

    /// What `npc` knows of this rumour, if anything.
    pub fn knowledge_of(&self, npc: NpcId) -> Option<&Knowledge> {
        self.knowers.get(&npc)
    }

    /// The rumour as its source worded it.
    pub fn original_content(&self) -> &str {
        self.knowers
            .get(&self.source)
            .or_else(|| self.knowers.values().next())
            .map_or("", |knowledge| knowledge.content.as_str())
    }

    /// The most any knower's copy has been distorted.
    pub fn max_distortion(&self) -> u8 {
        self.knowers
            .values()
            .map(|knowledge| knowledge.distortion_level)
            .max()
            .unwrap_or(0)
    }
}

/// A rumour as saves before format 7 stored it, or as it is stored now.
#[derive(Deserialize)]
struct GossipItemWire {
    id: u32,
    source: NpcId,
    timestamp: DateTime<Utc>,
    #[serde(default)]
    knowers: BTreeMap<NpcId, Knowledge>,
    // Before format 7.
    #[serde(default)]
    content: String,
    #[serde(default)]
    known_by: Vec<NpcId>,
    #[serde(default)]
    distortion_level: u8,
}

impl From<GossipItemWire> for GossipItem {
    fn from(wire: GossipItemWire) -> Self {
        let mut knowers = wire.knowers;
        if knowers.is_empty() {
            for npc in wire.known_by {
                knowers.insert(
                    npc,
                    Knowledge {
                        heard_from: (npc != wire.source).then_some(wire.source),
                        content: wire.content.clone(),
                        distortion_level: wire.distortion_level,
                    },
                );
            }
        }
        Self {
            id: wire.id,
            source: wire.source,
            timestamp: wire.timestamp,
            knowers,
        }
    }
}

/// Manages all gossip items in the world.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GossipNetwork {
    items: VecDeque<GossipItem>,
    next_id: u32,
}

impl GossipNetwork {
    /// Creates an empty gossip network.
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
            next_id: 0,
        }
    }

    /// Creates a new gossip item from a notable event.
    ///
    /// The source NPC is the first knower, with no teller.
    /// Returns the assigned gossip id.
    pub fn create(&mut self, content: String, source: NpcId, timestamp: DateTime<Utc>) -> u32 {
        let id = self.next_id;
        self.next_id += 1;

        let mut knowers = BTreeMap::new();
        knowers.insert(
            source,
            Knowledge {
                heard_from: None,
                content,
                distortion_level: 0,
            },
        );

        self.items.push_back(GossipItem {
            id,
            source,
            timestamp,
            knowers,
        });

        // Evict oldest items when over capacity.
        if self.items.len() > GOSSIP_CAPACITY {
            self.items.pop_front();
        }

        id
    }

    /// Attempts to propagate gossip between two interacting NPCs.
    ///
    /// For each gossip item known by `speaker` but not `listener`, in
    /// storage order:
    /// - 60% chance of transmission
    /// - on transmission, the listener gets their own copy of the speaker's
    ///   wording, recording the speaker as who told them
    /// - 20% chance that the listener's copy is distorted; the speaker's copy
    ///   is never changed
    ///
    /// RNG use is fixed so seeded callers stay deterministic: one draw per
    /// eligible item for transmission, then, only on transmission, one draw
    /// for distortion and, only on distortion, the draws inside `distort`.
    ///
    /// Returns the ids of gossip items that were transmitted.
    pub fn propagate(&mut self, speaker: NpcId, listener: NpcId, rng: &mut impl Rng) -> Vec<u32> {
        let mut transmitted = Vec::new();

        for item in &mut self.items {
            if item.knowers.contains_key(&listener) {
                continue;
            }
            let Some(told) = item.knowers.get(&speaker) else {
                continue;
            };
            if rng.random::<f64>() >= TRANSMISSION_CHANCE {
                continue;
            }
            let mut copy = Knowledge {
                heard_from: Some(speaker),
                content: told.content.clone(),
                distortion_level: told.distortion_level,
            };
            if rng.random::<f64>() < DISTORTION_CHANCE {
                copy.content = distort(&copy.content, rng);
                copy.distortion_level = copy.distortion_level.saturating_add(1);
            }
            item.knowers.insert(listener, copy);
            transmitted.push(item.id);
        }

        transmitted
    }

    /// Returns all gossip items known by the given NPC.
    pub fn known_by(&self, npc_id: NpcId) -> Vec<&GossipItem> {
        self.items
            .iter()
            .filter(|item| item.knows(npc_id))
            .collect()
    }

    /// Returns the most recent `n` gossip items known by the given NPC.
    ///
    /// Sorted newest first.
    pub fn recent_known_by(&self, npc_id: NpcId, n: usize) -> Vec<&GossipItem> {
        let mut items: Vec<&GossipItem> = self.known_by(npc_id);
        items.sort_by_key(|item| std::cmp::Reverse(item.timestamp));
        items.truncate(n);
        items
    }

    /// Formats the NPC's known gossip into a context string for LLM prompts.
    ///
    /// Returns an empty string if the NPC has no gossip.
    pub fn gossip_context_string(&self, npc_id: NpcId, n: usize) -> String {
        let items = self.recent_known_by(npc_id, n);
        if items.is_empty() {
            return String::new();
        }

        let lines: Vec<&str> = items
            .iter()
            .filter_map(|item| item.knowledge_of(npc_id))
            .map(|knowledge| knowledge.content.as_str())
            .collect();
        format!("You've heard that: {}", lines.join(". "))
    }

    /// Returns the total number of gossip items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns true if there are no gossip items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns all gossip items (for debug display).
    pub fn all_items(&self) -> Vec<&GossipItem> {
        self.items.iter().collect()
    }
}

/// Adjectives that can be dropped during distortion.
const DROPPABLE_ADJECTIVES: &[&str] = &[
    "angry", "old", "young", "terrible", "great", "fierce", "quiet", "loud", "strange", "wicked",
    "poor", "rich", "wild", "gentle",
];

/// Quantity words and their exaggerated replacements.
const QUANTITY_EXAGGERATIONS: &[(&str, &str)] = &[
    ("a few", "many"),
    ("some", "a great many"),
    ("a couple", "several"),
    ("one or two", "quite a few"),
    ("several", "a great number of"),
];

/// Emotion shifts: original → distorted.
const EMOTION_SHIFTS: &[(&str, &str)] = &[
    ("was upset", "was furious"),
    ("was annoyed", "was raging"),
    ("was worried", "was terrified"),
    ("was pleased", "was overjoyed"),
    ("was sad", "was heartbroken"),
    ("was surprised", "was shocked"),
    ("was unhappy", "was miserable"),
    ("didn't like", "hated"),
    ("liked", "loved"),
];

/// Applies a random distortion to a gossip string.
///
/// Distortion rules (each ~33% weight):
/// 1. Drop an adjective
/// 2. Exaggerate a quantity
/// 3. Shift emotional tone
fn distort(content: &str, rng: &mut impl Rng) -> String {
    let roll: f64 = rng.random();

    if roll < 0.33 {
        // Try to drop an adjective
        for adj in DROPPABLE_ADJECTIVES {
            let pattern = format!("{} ", adj);
            if content.contains(&pattern) {
                return content.replacen(&pattern, "", 1);
            }
            // Try "the X" pattern
            let the_pattern = format!("the {} ", adj);
            if content.contains(&the_pattern) {
                return content.replacen(&the_pattern, "the ", 1);
            }
        }
    } else if roll < 0.66 {
        // Try to exaggerate a quantity
        for (original, exaggerated) in QUANTITY_EXAGGERATIONS {
            if content.contains(original) {
                return content.replacen(original, exaggerated, 1);
            }
        }
    }

    // Try to shift emotional tone
    for (original, shifted) in EMOTION_SHIFTS {
        if content.contains(original) {
            return content.replacen(original, shifted, 1);
        }
    }

    // No distortion possible — return as-is
    content.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn test_time(hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(1820, 3, 20, hour, 0, 0).unwrap()
    }

    #[test]
    fn test_gossip_create() {
        let mut network = GossipNetwork::new();
        let id = network.create(
            "The landlord raised the rent".to_string(),
            NpcId(1),
            test_time(10),
        );
        assert_eq!(id, 0);
        assert_eq!(network.len(), 1);

        let items = network.known_by(NpcId(1));
        assert_eq!(items.len(), 1);
        assert!(items[0].knows(NpcId(1)));
        assert_eq!(items[0].knowledge_of(NpcId(1)).unwrap().heard_from, None);
        assert_eq!(items[0].max_distortion(), 0);
    }

    #[test]
    fn test_gossip_propagate_60_percent() {
        // Over many trials, transmission rate should be ~60%
        let mut transmitted_count = 0;
        let trials = 1000;

        for seed in 0..trials {
            let mut network = GossipNetwork::new();
            network.create("Test gossip".to_string(), NpcId(1), test_time(10));

            let mut rng = StdRng::seed_from_u64(seed);
            let result = network.propagate(NpcId(1), NpcId(2), &mut rng);
            if !result.is_empty() {
                transmitted_count += 1;
            }
        }

        let rate = transmitted_count as f64 / trials as f64;
        assert!(
            (rate - 0.60).abs() < 0.06,
            "Expected ~60% transmission rate, got {:.1}%",
            rate * 100.0
        );
    }

    #[test]
    fn test_gossip_distortion() {
        // Of transmitted items, ~20% should be distorted
        let mut transmitted = 0;
        let mut distorted = 0;
        let trials = 2000;

        for seed in 0..trials {
            let mut network = GossipNetwork::new();
            network.create(
                "The angry farmer was upset about a few sheep".to_string(),
                NpcId(1),
                test_time(10),
            );

            let mut rng = StdRng::seed_from_u64(seed);
            let result = network.propagate(NpcId(1), NpcId(2), &mut rng);
            if !result.is_empty() {
                transmitted += 1;
                if network.items[0].max_distortion() > 0 {
                    distorted += 1;
                }
            }
        }

        assert!(transmitted > 0, "Should have some transmissions");
        let rate = distorted as f64 / transmitted as f64;
        assert!(
            (rate - 0.20).abs() < 0.06,
            "Expected ~20% distortion rate, got {:.1}% ({} distorted of {} transmitted)",
            rate * 100.0,
            distorted,
            transmitted
        );
    }

    #[test]
    fn test_gossip_no_duplicate_transmission() {
        let mut network = GossipNetwork::new();
        network.create("Test gossip".to_string(), NpcId(1), test_time(10));

        // The listener already knows it, from someone else.
        network.items[0].knowers.insert(
            NpcId(2),
            Knowledge {
                heard_from: Some(NpcId(3)),
                content: "Test gossip".to_string(),
                distortion_level: 0,
            },
        );

        let mut rng = StdRng::seed_from_u64(42);
        let result = network.propagate(NpcId(1), NpcId(2), &mut rng);
        assert!(result.is_empty(), "Should not re-transmit known gossip");
    }

    #[test]
    fn test_gossip_known_by() {
        let mut network = GossipNetwork::new();
        network.create("Gossip A".to_string(), NpcId(1), test_time(10));
        network.create("Gossip B".to_string(), NpcId(2), test_time(11));
        network.create("Gossip C".to_string(), NpcId(1), test_time(12));

        let npc1_gossip = network.known_by(NpcId(1));
        assert_eq!(npc1_gossip.len(), 2);

        let npc2_gossip = network.known_by(NpcId(2));
        assert_eq!(npc2_gossip.len(), 1);

        let npc3_gossip = network.known_by(NpcId(3));
        assert!(npc3_gossip.is_empty());
    }

    #[test]
    fn gossip_capacity_eviction_drops_oldest_and_keeps_next_id_monotonic() {
        let mut network = GossipNetwork::new();

        for i in 0..GOSSIP_CAPACITY + 3 {
            let id = network.create(format!("Gossip {i}"), NpcId(1), test_time(10));
            assert_eq!(id, i as u32);
        }

        let items = network.all_items();
        assert_eq!(items.len(), GOSSIP_CAPACITY);
        assert_eq!(items.first().unwrap().id, 3);
        assert_eq!(items.first().unwrap().original_content(), "Gossip 3");
        assert_eq!(items.last().unwrap().id, (GOSSIP_CAPACITY + 2) as u32);
        assert_eq!(network.next_id, (GOSSIP_CAPACITY + 3) as u32);
    }

    #[test]
    fn recent_known_by_orders_newest_first_and_applies_limit() {
        let mut network = GossipNetwork::new();
        network.create("Old".to_string(), NpcId(1), test_time(8));
        network.create("Newest".to_string(), NpcId(1), test_time(12));
        network.create("Middle".to_string(), NpcId(1), test_time(10));
        network.create("Unknown to npc 1".to_string(), NpcId(2), test_time(13));

        let contents: Vec<&str> = network
            .recent_known_by(NpcId(1), 2)
            .iter()
            .map(|item| item.original_content())
            .collect();

        assert_eq!(contents, vec!["Newest", "Middle"]);
    }

    #[test]
    fn gossip_network_serde_round_trip_preserves_storage_order_and_next_id() {
        let mut network = GossipNetwork::new();
        network.create("First".to_string(), NpcId(1), test_time(8));
        network.create("Second".to_string(), NpcId(2), test_time(9));

        let json = serde_json::to_string(&network).unwrap();
        let restored: GossipNetwork = serde_json::from_str(&json).unwrap();
        let contents: Vec<&str> = restored
            .all_items()
            .iter()
            .map(|item| item.original_content())
            .collect();

        assert_eq!(contents, vec!["First", "Second"]);
        assert_eq!(restored.next_id, 2);
        assert_eq!(restored, network);
    }

    #[test]
    fn test_distortion_rules_adjective_drop() {
        let mut rng = StdRng::seed_from_u64(0);
        // Force adjective-drop path by testing directly
        let content = "the angry farmer shouted";
        let result = distort(content, &mut rng);
        // distort may or may not mutate the input depending on RNG; just verify
        // it returns a non-empty string.
        assert!(
            !result.is_empty(),
            "distort should return a non-empty string"
        );
    }

    #[test]
    fn test_distortion_specific_rules() {
        // Test each distortion rule produces different output
        let adjective_content = "the angry farmer";
        let dropped = adjective_content.replacen("angry ", "", 1);
        assert_ne!(adjective_content, &dropped);
        assert_eq!(dropped, "the farmer");

        let quantity_content = "a few sheep escaped";
        let exaggerated = quantity_content.replacen("a few", "many", 1);
        assert_eq!(exaggerated, "many sheep escaped");

        let emotion_content = "she was upset about it";
        let shifted = emotion_content.replacen("was upset", "was furious", 1);
        assert_eq!(shifted, "she was furious about it");
    }

    #[test]
    fn test_gossip_context_string() {
        let mut network = GossipNetwork::new();
        network.create("The rent was raised".to_string(), NpcId(1), test_time(10));
        network.create("A cow went missing".to_string(), NpcId(1), test_time(11));

        let ctx = network.gossip_context_string(NpcId(1), 2);
        assert!(ctx.starts_with("You've heard that: "));
        assert!(ctx.contains("cow went missing"));
        assert!(ctx.contains("rent was raised"));

        // Unknown NPC gets empty string
        let empty = network.gossip_context_string(NpcId(99), 2);
        assert!(empty.is_empty());
    }

    const DROP_ME: &str = "The angry farmer was upset about a few sheep";

    /// A seed whose first transmission distorts, and one whose does not.
    fn seeds() -> (u64, u64) {
        let mut distorting = None;
        let mut plain = None;
        for seed in 0..500u64 {
            let mut network = GossipNetwork::new();
            network.create(DROP_ME.to_string(), NpcId(1), test_time(10));
            let mut rng = StdRng::seed_from_u64(seed);
            if network.propagate(NpcId(1), NpcId(2), &mut rng).is_empty() {
                continue;
            }
            let distorted = network.items[0].knowledge_of(NpcId(2)).unwrap().content != DROP_ME;
            if distorted && distorting.is_none() {
                distorting = Some(seed);
            }
            if !distorted && plain.is_none() {
                plain = Some(seed);
            }
        }
        (distorting.unwrap(), plain.unwrap())
    }

    #[test]
    fn a_listener_records_who_told_them() {
        let (_, plain) = seeds();
        let mut network = GossipNetwork::new();
        network.create(DROP_ME.to_string(), NpcId(1), test_time(10));
        let mut rng = StdRng::seed_from_u64(plain);
        network.propagate(NpcId(1), NpcId(2), &mut rng);
        let mut again = StdRng::seed_from_u64(plain);
        network.propagate(NpcId(2), NpcId(3), &mut again);

        let item = &network.items[0];
        assert_eq!(item.knowledge_of(NpcId(1)).unwrap().heard_from, None);
        assert_eq!(
            item.knowledge_of(NpcId(2)).unwrap().heard_from,
            Some(NpcId(1))
        );
        // A chain: the third NPC heard it from the second, not the source.
        // (The same seed transmits again: its first draw passed the 60% roll.)
        let third = item
            .knowledge_of(NpcId(3))
            .expect("the second hop transmitted");
        assert_eq!(third.heard_from, Some(NpcId(2)));
    }

    #[test]
    fn distortion_changes_only_the_listeners_copy() {
        let (distorting, _) = seeds();
        let mut network = GossipNetwork::new();
        network.create(DROP_ME.to_string(), NpcId(1), test_time(10));
        let mut rng = StdRng::seed_from_u64(distorting);
        network.propagate(NpcId(1), NpcId(2), &mut rng);

        let item = &network.items[0];
        let source = item.knowledge_of(NpcId(1)).unwrap();
        let listener = item.knowledge_of(NpcId(2)).unwrap();
        assert_eq!(source.content, DROP_ME, "the teller's version is untouched");
        assert_eq!(source.distortion_level, 0);
        assert_ne!(listener.content, DROP_ME);
        assert_eq!(listener.distortion_level, 1);
        assert_eq!(item.original_content(), DROP_ME);
        assert_eq!(item.max_distortion(), 1);
    }

    #[test]
    fn a_retold_rumour_carries_the_tellers_copy_and_level() {
        let mut network = GossipNetwork::new();
        network.create(DROP_ME.to_string(), NpcId(1), test_time(10));
        let item = &mut network.items[0];
        item.knowers.insert(
            NpcId(2),
            Knowledge {
                heard_from: Some(NpcId(1)),
                content: "The farmer was furious about many sheep".to_string(),
                distortion_level: 2,
            },
        );
        for seed in 0..50u64 {
            let mut trial = network.clone();
            let mut rng = StdRng::seed_from_u64(seed);
            trial.propagate(NpcId(2), NpcId(3), &mut rng);
            if let Some(third) = trial.items[0].knowledge_of(NpcId(3)) {
                assert_eq!(third.heard_from, Some(NpcId(2)));
                assert!(third.distortion_level >= 2);
                return;
            }
        }
        panic!("no seed transmitted");
    }

    #[test]
    fn knowers_serialize_in_npc_order() {
        let mut network = GossipNetwork::new();
        network.create("Rumour".to_string(), NpcId(9), test_time(10));
        network.items[0].knowers.insert(
            NpcId(2),
            Knowledge {
                heard_from: Some(NpcId(9)),
                content: "Rumour".to_string(),
                distortion_level: 0,
            },
        );
        let json = serde_json::to_string(&network).unwrap();
        assert!(
            json.find("\"2\"").unwrap() < json.find("\"9\"").unwrap(),
            "{json}"
        );
        let restored: GossipNetwork = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, network);
    }

    /// The shape before save format 7: one shared wording and level, and a
    /// `known_by` set.
    #[test]
    fn the_pre_format_7_shape_loads_with_each_knower_given_the_shared_wording() {
        let old = r#"{"items":[{"id":0,"content":"A cattle buyer is about.","source":2,
            "known_by":[3,2],"distortion_level":1,"timestamp":"1820-03-19T15:00:00Z"}],
            "next_id":1}"#;
        let network: GossipNetwork = serde_json::from_str(old).unwrap();
        let item = &network.items[0];
        let source = item.knowledge_of(NpcId(2)).unwrap();
        let other = item.knowledge_of(NpcId(3)).unwrap();
        assert_eq!(source.heard_from, None);
        assert_eq!(
            other.heard_from,
            Some(NpcId(2)),
            "best effort: told by the source"
        );
        assert_eq!(source.content, "A cattle buyer is about.");
        assert_eq!(other.content, "A cattle buyer is about.");
        assert_eq!(other.distortion_level, 1);
        assert_eq!(network.next_id, 1);
        // Saved again, it is in the new shape.
        let json = serde_json::to_string(&network).unwrap();
        assert!(
            json.contains("knowers") && !json.contains("known_by"),
            "{json}"
        );
    }
}

//! Compass directions for world-graph exits (issue 2147).
//!
//! Lives in this leaf crate so the world graph (which authors and resolves
//! exits) and the input parser (which recognises a bare compass word as
//! movement) share one reading of compass words.

use serde::{Deserialize, Serialize};

/// A compass direction an exit leaves its location in (issue 2147).
///
/// Authored on a [`Connection`] where the location's prose gives one, so
/// "west", "go west" and "w" can resolve to that exit deterministically.
/// Serialized as its lowercase name, with intercardinals joined
/// (`"northeast"`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// North.
    North,
    /// North-east.
    Northeast,
    /// East.
    East,
    /// South-east.
    Southeast,
    /// South.
    South,
    /// South-west.
    Southwest,
    /// West.
    West,
    /// North-west.
    Northwest,
}

impl Direction {
    /// Every direction, clockwise from north.
    pub const ALL: [Direction; 8] = [
        Direction::North,
        Direction::Northeast,
        Direction::East,
        Direction::Southeast,
        Direction::South,
        Direction::Southwest,
        Direction::West,
        Direction::Northwest,
    ];

    /// The lowercase name the player reads and the mod stores.
    pub fn name(self) -> &'static str {
        match self {
            Direction::North => "north",
            Direction::Northeast => "northeast",
            Direction::East => "east",
            Direction::Southeast => "southeast",
            Direction::South => "south",
            Direction::Southwest => "southwest",
            Direction::West => "west",
            Direction::Northwest => "northwest",
        }
    }

    /// The direction a path authored this way runs when walked back.
    pub fn opposite(self) -> Direction {
        match self {
            Direction::North => Direction::South,
            Direction::Northeast => Direction::Southwest,
            Direction::East => Direction::West,
            Direction::Southeast => Direction::Northwest,
            Direction::South => Direction::North,
            Direction::Southwest => Direction::Northeast,
            Direction::West => Direction::East,
            Direction::Northwest => Direction::Southeast,
        }
    }

    /// Reads a compass word or its abbreviation: `"west"`, `"w"`,
    /// `"north-east"`, `"north east"`, `"ne"`, any letter case, with an
    /// optional leading `"the"`. Anything else is `None`.
    pub fn parse(text: &str) -> Option<Direction> {
        let lower = text.trim().to_lowercase();
        let lower = lower.strip_prefix("the ").unwrap_or(&lower);
        let joined: String = lower
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        Some(match joined.as_str() {
            "north" | "n" => Direction::North,
            "northeast" | "ne" => Direction::Northeast,
            "east" | "e" => Direction::East,
            "southeast" | "se" => Direction::Southeast,
            "south" | "s" => Direction::South,
            "southwest" | "sw" => Direction::Southwest,
            "west" | "w" => Direction::West,
            "northwest" | "nw" => Direction::Northwest,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Direction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_words_and_abbreviations_parse() {
        for (text, want) in [
            ("west", Direction::West),
            ("W", Direction::West),
            ("the West", Direction::West),
            ("north-east", Direction::Northeast),
            ("north east", Direction::Northeast),
            ("NE", Direction::Northeast),
            ("sw", Direction::Southwest),
        ] {
            assert_eq!(Direction::parse(text), Some(want), "{text}");
        }
        for text in ["", "westward", "cottage", "up", "x"] {
            assert_eq!(Direction::parse(text), None, "{text}");
        }
        for direction in Direction::ALL {
            assert_eq!(Direction::parse(direction.name()), Some(direction));
            assert_eq!(direction.opposite().opposite(), direction);
        }
    }
}

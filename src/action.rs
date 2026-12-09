//! Click action vocabulary and parsing.
//!
//! Upstream parses a config line by removing the leading `[type]` identifier; everything after it
//! is the executable. This module keeps that split and leaves placeholder resolution, economy
//! access and host effects to [`crate::engine::MenuEngine`].

use crate::error::ActionParseError;

/// A supported DeluxeMenus click action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Player,
    Console,
    Message,
    OpenMenu,
    Close,
    Sound,
    TakeMoney,
    GiveMoney,
    Refresh,
}

impl ActionKind {
    pub fn identifier(self) -> &'static str {
        match self {
            Self::Player => "[player]",
            Self::Console => "[console]",
            Self::Message => "[message]",
            Self::OpenMenu => "[openmenu]",
            Self::Close => "[close]",
            Self::Sound => "[sound]",
            Self::TakeMoney => "[takemoney]",
            Self::GiveMoney => "[givemoney]",
            Self::Refresh => "[refresh]",
        }
    }

    fn from_identifier(identifier: &str) -> Option<Self> {
        match identifier {
            "[player]" => Some(Self::Player),
            "[console]" => Some(Self::Console),
            "[message]" => Some(Self::Message),
            "[openmenu]" | "[openguimenu]" => Some(Self::OpenMenu),
            "[close]" => Some(Self::Close),
            "[sound]" => Some(Self::Sound),
            "[takemoney]" => Some(Self::TakeMoney),
            "[givemoney]" => Some(Self::GiveMoney),
            "[refresh]" => Some(Self::Refresh),
            _ => None,
        }
    }
}

/// One parsed action line: its kind plus the raw executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSpec {
    pub kind: ActionKind,
    /// Unparsed text after the identifier. Placeholders are resolved at dispatch time.
    pub payload: String,
}

impl ActionSpec {
    pub fn parse(line: &str) -> Result<Self, ActionParseError> {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('[') else {
            return Err(ActionParseError {
                line: trimmed.to_string(),
                reason: "expected a [type] prefix",
            });
        };
        let Some((identifier, payload)) = rest.split_once(']') else {
            return Err(ActionParseError {
                line: trimmed.to_string(),
                reason: "missing closing ']'",
            });
        };
        let identifier = format!("[{}]", identifier.to_ascii_lowercase());
        let Some(kind) = ActionKind::from_identifier(&identifier) else {
            return Err(ActionParseError {
                line: trimmed.to_string(),
                reason: "unsupported action type",
            });
        };

        Ok(Self {
            kind,
            payload: payload.trim().to_string(),
        })
    }
}

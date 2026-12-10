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

/// One parsed action line: its kind, the raw executable and the timing modifiers.
///
/// `<delay=N>` and `<chance=P>` are stripped from the executable while parsing; both accept
/// placeholders, resolved at dispatch time. Chance is a percentage, as upstream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSpec {
    pub kind: ActionKind,
    /// Unparsed text after the identifier. Placeholders are resolved at dispatch time.
    pub payload: String,
    /// Raw delay expression in server ticks, resolved at dispatch time.
    pub delay: Option<String>,
    /// Raw chance expression in percent, resolved at dispatch time.
    pub chance: Option<String>,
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

        let (delay, payload) = take_tag(payload.trim(), "delay");
        let (chance, payload) = take_tag(&payload, "chance");

        Ok(Self {
            kind,
            payload: payload.trim().to_string(),
            delay,
            chance,
        })
    }
}

/// Remove the first `<name=value>` tag, case-insensitively, returning its value.
///
/// Mirrors upstream's `<delay=([^<>]+)>` / `<chance=([^<>]+)>` matchers: a value may not contain
/// angle brackets, and a malformed tag is left in the payload untouched.
fn take_tag(input: &str, name: &str) -> (Option<String>, String) {
    let lower = input.to_ascii_lowercase();
    let needle = format!("<{name}=");
    let Some(start) = lower.find(&needle) else {
        return (None, input.to_string());
    };
    let value_start = start + needle.len();
    let Some(relative_end) = lower[value_start..].find('>') else {
        return (None, input.to_string());
    };
    let value = &input[value_start..value_start + relative_end];
    if value.is_empty() || value.contains('<') {
        return (None, input.to_string());
    }

    let end = value_start + relative_end;
    let mut rest = String::with_capacity(input.len());
    rest.push_str(&input[..start]);
    rest.push_str(&input[end + 1..]);
    (Some(value.trim().to_string()), rest)
}

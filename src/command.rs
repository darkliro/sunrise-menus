//! Command-source vocabulary for the `/dm` and `/menu` router.

use crate::PlayerRef;
use crate::engine::RenderedMenu;
use crate::error::ActionError;

/// Who issued a command. Console bypasses permission checks, as upstream does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sender {
    Player(PlayerRef),
    Console,
}

impl Sender {
    pub fn player(&self) -> Option<&PlayerRef> {
        match self {
            Self::Player(player) => Some(player),
            Self::Console => None,
        }
    }

    pub fn is_player(&self) -> bool {
        matches!(self, Self::Player(_))
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Player(player) => &player.name,
            Self::Console => "Console",
        }
    }
}

/// Router output. `opened` carries the rendered menu so the host can display it; action errors
/// are surfaced instead of aborting the rest of the batch.
#[derive(Debug, Clone)]
pub struct CommandReply {
    pub messages: Vec<String>,
    pub opened: Option<RenderedMenu>,
    pub errors: Vec<ActionError>,
}

impl CommandReply {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            messages: vec![message.into()],
            opened: None,
            errors: Vec::new(),
        }
    }

    pub fn messages(messages: Vec<String>) -> Self {
        Self {
            messages,
            opened: None,
            errors: Vec::new(),
        }
    }

    pub fn opened(menu: RenderedMenu, errors: Vec<ActionError>) -> Self {
        Self {
            messages: Vec::new(),
            opened: Some(menu),
            errors,
        }
    }
}

pub const USAGE: &str = "Usage: /dm <open|list|help> or /menu <name>";
pub const NO_PERMISSION: &str = "You do not have permission to do that.";
pub const PLAYERS_ONLY: &str = "Only players can open menus.";

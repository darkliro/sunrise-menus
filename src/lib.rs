//! `sunrise-menus`: first-party, transport-agnostic DeluxeMenus parity for Sunrise servers.
//!
//! The upstream oracle is `HelpChat/DeluxeMenus` (2.x). This crate keeps the observable menu
//! contract — chest GUI definitions, slot priority, view/click/open requirements and the click
//! action vocabulary — while dropping Bukkit inventories, schedulers and Vault plugin lookups.
//!
//! The host server owns the inventory, the command source and the tick loop. This crate owns
//! parsing, requirement evaluation, placeholder resolution and action dispatch. Data access is
//! pushed behind [`bridge`] traits; UI effects go through [`host::MenuHost`].

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod action;
pub mod bridge;
pub mod command;
pub mod config;
pub mod engine;
pub mod error;
pub mod host;
pub mod menu;
pub mod registry;
pub mod requirement;

use serde::{Deserialize, Serialize};

/// Unique player identifier (128-bit UUID, same convention as the other Sunrise crates).
pub type PlayerId = u128;

/// Stable player identity used by providers, requirements and rendered menus.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlayerRef {
    pub id: PlayerId,
    pub name: String,
}

impl PlayerRef {
    pub fn new(id: PlayerId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
        }
    }
}

pub use action::{ActionKind, ActionSpec};
pub use bridge::{EconomyProvider, PermissionProvider, PlaceholderProvider};
pub use command::{CommandReply, Sender};
pub use config::parse_menu;
pub use engine::{ClickKind, ClickOutcome, MenuEngine, OpenOutcome, RenderedItem, RenderedMenu};
pub use error::{ActionError, ActionParseError, ConfigError, EconomyError, MenuError};
pub use host::MenuHost;
pub use menu::{
    AmountSpec, ClickHandlerDefinition, ClickHandlers, MenuDefinition, MenuItemDefinition,
};
pub use registry::MenuRegistry;
pub use requirement::{
    ComparisonOp, EvalContext, Requirement, RequirementEntry, RequirementEvaluation,
    RequirementList, StringOp,
};

/// Shared vocabulary re-exported for implementers of the individual modules.
pub mod prelude {
    pub use crate::action::{ActionKind, ActionSpec};
    pub use crate::bridge::{EconomyProvider, PermissionProvider, PlaceholderProvider};
    pub use crate::command::{CommandReply, Sender};
    pub use crate::config::parse_menu;
    pub use crate::engine::{ClickKind, ClickOutcome, MenuEngine, OpenOutcome, RenderedMenu};
    pub use crate::error::{ActionError, ConfigError, EconomyError, MenuError};
    pub use crate::host::MenuHost;
    pub use crate::menu::{MenuDefinition, MenuItemDefinition};
    pub use crate::registry::MenuRegistry;
    pub use crate::requirement::{EvalContext, Requirement, RequirementList};
    pub use crate::{PlayerId, PlayerRef};
}

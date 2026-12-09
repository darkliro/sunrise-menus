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
pub use sunrise_plugin_sdk as sdk;
pub use sunrise_plugin_sdk::identity::{PlayerId as SdkPlayerId, PlayerRef as SdkPlayerRef};
pub use sunrise_plugin_sdk::permission::PermissionProvider as SdkPermissionProvider;
pub use sunrise_plugin_sdk::spatial::Location as SdkLocation;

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
impl From<&PlayerRef> for sunrise_plugin_sdk::identity::PlayerRef {
    fn from(player: &PlayerRef) -> Self {
        Self::new(
            sunrise_plugin_sdk::identity::PlayerId::new(player.id),
            &player.name,
        )
    }
}

impl From<PlayerRef> for sunrise_plugin_sdk::identity::PlayerRef {
    fn from(player: PlayerRef) -> Self {
        Self::new(
            sunrise_plugin_sdk::identity::PlayerId::new(player.id),
            player.name,
        )
    }
}

impl From<&sunrise_plugin_sdk::identity::PlayerRef> for PlayerRef {
    fn from(player: &sunrise_plugin_sdk::identity::PlayerRef) -> Self {
        Self::new(player.id.as_u128(), &player.name)
    }
}

impl From<sunrise_plugin_sdk::identity::PlayerRef> for PlayerRef {
    fn from(player: sunrise_plugin_sdk::identity::PlayerRef) -> Self {
        Self::new(player.id.as_u128(), player.name)
    }
}

pub use bridge::{EconomyProvider, PermissionProvider, PlaceholderProvider, SdkPermissionBridge};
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
    pub use crate::bridge::{
        EconomyProvider, PermissionProvider, PlaceholderProvider, SdkPermissionBridge,
    };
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

#[cfg(test)]
mod sdk_bridge_tests {
    use super::*;
    use sunrise_plugin_sdk::permission::{AllowAll, DenyAll, MapPermissionProvider, Tristate};

    #[test]
    fn player_ref_and_sdk_player_ref_round_trip() {
        let player = PlayerRef::new(99, "Alex");
        let sdk_ref = SdkPlayerRef::from(&player);
        assert_eq!(sdk_ref.id, SdkPlayerId::new(99));
        assert_eq!(sdk_ref.name, "Alex");
        assert_eq!(PlayerRef::from(&sdk_ref), player);
        assert_eq!(PlayerRef::from(sdk_ref), player);
    }

    #[test]
    fn sdk_permission_bridge_delegates_to_sdk_provider() {
        let mut perms = MapPermissionProvider::new();
        let player = PlayerRef::new(7, "Steve");
        perms.set(SdkPlayerId::new(player.id), "menus.shop", Tristate::True);

        let bridge = SdkPermissionBridge::new(perms);
        assert!(bridge.has(&player, "menus.shop"));
        assert!(!bridge.has(&player, "menus.admin"));

        assert!(SdkPermissionBridge::new(AllowAll).has(&player, "menus.any"));
        assert!(!SdkPermissionBridge::new(DenyAll).has(&player, "menus.any"));
    }
}

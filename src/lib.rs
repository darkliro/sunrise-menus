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
pub mod sdk_plugin;

use serde::{Deserialize, Serialize};

pub use sdk_plugin::MenusPlugin;

/// Unique player identifier (128-bit UUID, same convention as the other Sunrise crates).
pub use sunrise_plugin_sdk as sdk;
pub use sunrise_plugin_sdk::component::Component as SdkComponent;
pub use sunrise_plugin_sdk::identity::{PlayerId as SdkPlayerId, PlayerRef as SdkPlayerRef};
pub use sunrise_plugin_sdk::inventory::{
    Inventory as SdkInventory, InventoryKind as SdkInventoryKind,
};
pub use sunrise_plugin_sdk::item::{ItemStack as SdkItemStack, MaterialId as SdkMaterialId};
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

pub use bridge::{
    EconomyProvider, PermissionProvider, PlaceholderProvider, SdkPermissionBridge,
    from_sdk_component, from_sdk_item_stack, to_sdk_component, to_sdk_inventory, to_sdk_item_stack,
};
pub use command::{CommandReply, Sender};
pub use config::parse_menu;
pub use engine::{
    ClickKind, ClickOutcome, CloseOutcome, MenuEngine, OpenOutcome, RenderedItem, RenderedMenu,
};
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
        from_sdk_component, from_sdk_item_stack, to_sdk_component, to_sdk_inventory,
        to_sdk_item_stack,
    };
    pub use crate::command::{CommandReply, Sender};
    pub use crate::config::parse_menu;
    pub use crate::engine::{
        ClickKind, ClickOutcome, CloseOutcome, MenuEngine, OpenOutcome, RenderedMenu,
    };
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

    #[test]
    fn component_round_trips_legacy_text() {
        let comp = to_sdk_component("&6&lShop &7Menu");
        assert_eq!(comp.to_plain_text(), "Shop Menu");
        let legacy = from_sdk_component(&comp);
        assert_eq!(to_sdk_component(&legacy).to_plain_text(), "Shop Menu");
        assert_eq!(to_sdk_component(&legacy), comp);
    }

    #[test]
    fn item_stack_round_trips_rendered_item() -> Result<(), Box<dyn std::error::Error>> {
        let item = RenderedItem {
            item_id: "diamond_btn".to_string(),
            slot: 13,
            material: "DIAMOND_SWORD".to_string(),
            amount: 3,
            display_name: Some("&bDiamond Sword".to_string()),
            lore: vec!["&7Line 1".to_string(), "&aLine 2".to_string()],
            enchantments: vec![("sharpness".to_string(), 2)],
            hide_attributes: true,
            hide_enchantments: true,
            model_data: Some(7),
        };
        let stack = SdkItemStack::try_from(&item)?;
        assert_eq!(stack.material.to_string(), "minecraft:diamond_sword");
        assert_eq!(stack.amount, 3);
        assert_eq!(
            stack
                .components
                .custom_name
                .as_ref()
                .map(|c| c.to_plain_text()),
            Some("Diamond Sword".to_string())
        );
        assert_eq!(stack.components.lore.len(), 2);

        let back = from_sdk_item_stack("diamond_btn", 13, &stack);
        assert_eq!(back.item_id, "diamond_btn");
        assert_eq!(back.slot, 13);
        assert_eq!(back.material, "minecraft:diamond_sword");
        assert_eq!(back.amount, 3);
        assert_eq!(
            back.enchantments,
            vec![("minecraft:sharpness".to_string(), 2)]
        );
        assert!(back.hide_attributes);
        assert!(back.hide_enchantments);
        assert_eq!(back.model_data, Some(7));
        let stack_again = to_sdk_item_stack(&back)?;
        assert_eq!(stack_again, stack);
        Ok(())
    }

    #[test]
    fn item_stack_rejects_excessive_amount() {
        let item = RenderedItem {
            item_id: "too_many".to_string(),
            slot: 0,
            material: "stone".to_string(),
            amount: 500,
            display_name: None,
            lore: Vec::new(),
            enchantments: Vec::new(),
            hide_attributes: false,
            hide_enchantments: false,
            model_data: None,
        };
        assert!(to_sdk_item_stack(&item).is_err());
    }

    #[test]
    fn inventory_converts_rendered_menu_and_rejects_bad_size()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut items = std::collections::BTreeMap::new();
        items.insert(
            4,
            RenderedItem {
                item_id: "center".to_string(),
                slot: 4,
                material: "emerald".to_string(),
                amount: 1,
                display_name: Some("&aBuy".to_string()),
                lore: vec!["&e100 coins".to_string()],
                enchantments: Vec::new(),
                hide_attributes: false,
                hide_enchantments: false,
                model_data: None,
            },
        );
        let menu = RenderedMenu {
            name: "shop".to_string(),
            title: "&6Server Shop".to_string(),
            size: 27,
            items,
        };
        let inv = SdkInventory::try_from(&menu)?;
        assert_eq!(inv.kind(), SdkInventoryKind::Chest(3));
        assert_eq!(inv.size(), 27);
        assert_eq!(
            inv.title().map(|t| t.to_plain_text()),
            Some("Server Shop".to_string())
        );
        let Some(slot4) = inv.get(4)? else {
            return Err("expected item in slot 4".into());
        };
        assert_eq!(slot4.material.to_string(), "minecraft:emerald");
        assert!(inv.get(0)?.is_none());

        let bad_menu = RenderedMenu {
            name: "bad".to_string(),
            title: "Bad".to_string(),
            size: 10,
            items: std::collections::BTreeMap::new(),
        };
        assert!(to_sdk_inventory(&bad_menu).is_err());
        Ok(())
    }
}

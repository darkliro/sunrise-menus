//! Bridge contracts for data that lives outside this crate.
//!
//! DeluxeMenus reaches into PlaceholderAPI and Vault directly. Sunrise ships first-party
//! equivalents, so the port keeps the *menu-facing surface* and pushes data access behind these
//! object-safe traits. Adapters are a separate, thin concern.

use crate::PlayerRef;
use crate::error::EconomyError;

/// PlaceholderAPI-parity text expansion (`%identifier_params%`).
pub trait PlaceholderProvider: Send + Sync {
    /// Replace every placeholder the provider knows; unknown placeholders are left untouched.
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String;
}

/// Vault permissions (`net.milkbowl.vault.permission.Permission`).
pub trait PermissionProvider: Send + Sync {
    fn has(&self, player: &PlayerRef, node: &str) -> bool;
}

pub struct SdkPermissionBridge<P>(pub P);

impl<P> SdkPermissionBridge<P> {
    pub fn new(provider: P) -> Self {
        Self(provider)
    }
}

impl<P: sunrise_plugin_sdk::permission::PermissionProvider> PermissionProvider
    for SdkPermissionBridge<P>
{
    fn has(&self, player: &PlayerRef, node: &str) -> bool {
        self.0
            .has_permission(sunrise_plugin_sdk::identity::PlayerId::new(player.id), node)
    }
}

/// Vault economy (`net.milkbowl.vault.economy.Economy`).
pub trait EconomyProvider: Send + Sync {
    fn balance(&self, player: &PlayerRef) -> Option<f64>;

    fn withdraw(&self, player: &PlayerRef, amount: f64) -> Result<(), EconomyError>;

    fn deposit(&self, player: &PlayerRef, amount: f64) -> Result<(), EconomyError>;
}

/// Convert a legacy `&`/`§` formatted string into an SDK [`Component`].
pub fn to_sdk_component(legacy: &str) -> sunrise_plugin_sdk::component::Component {
    sunrise_plugin_sdk::component::Component::from_legacy(legacy)
}

/// Convert an SDK [`Component`] back into a legacy `§`-formatted string.
pub fn from_sdk_component(component: &sunrise_plugin_sdk::component::Component) -> String {
    component.to_legacy()
}

/// Convert a [`RenderedItem`] into an SDK [`ItemStack`].
pub fn to_sdk_item_stack(
    item: &crate::engine::RenderedItem,
) -> sunrise_plugin_sdk::error::SdkResult<sunrise_plugin_sdk::item::ItemStack> {
    let normalized = item.material.trim().to_ascii_lowercase();
    let material = sunrise_plugin_sdk::item::MaterialId::parse(&normalized)?;
    let amount = u8::try_from(item.amount).map_err(|_| {
        sunrise_plugin_sdk::error::SdkError::InvalidArgument(format!(
            "item stack amount {} exceeds u8 range",
            item.amount
        ))
    })?;
    let mut stack = sunrise_plugin_sdk::item::ItemStack::new(material, amount)?;
    if let Some(name) = &item.display_name {
        stack = stack.with_display_name(to_sdk_component(name));
    }
    if !item.lore.is_empty() {
        let lore = item
            .lore
            .iter()
            .map(|line| to_sdk_component(line))
            .collect();
        stack = stack.with_lore(lore);
    }
    for (name, level) in &item.enchantments {
        let Ok(key) = sunrise_plugin_sdk::pdc::NamespacedKey::parse(&name.to_ascii_lowercase())
        else {
            continue;
        };
        stack = stack.with_enchantment(key, *level);
    }
    if let Some(data) = item.model_data {
        stack = stack.with_custom_model_data(data);
    }
    if item.hide_attributes {
        stack = stack.with_flag(sunrise_plugin_sdk::item_meta::ItemFlag::HideAttributes);
    }
    if item.hide_enchantments {
        stack = stack.with_flag(sunrise_plugin_sdk::item_meta::ItemFlag::HideEnchants);
    }
    Ok(stack)
}

/// Convert an SDK [`ItemStack`] back into a [`RenderedItem`] for a given item id and slot.
pub fn from_sdk_item_stack(
    item_id: impl Into<String>,
    slot: usize,
    stack: &sunrise_plugin_sdk::item::ItemStack,
) -> crate::engine::RenderedItem {
    crate::engine::RenderedItem {
        item_id: item_id.into(),
        slot,
        material: stack.material.to_string(),
        amount: u32::from(stack.amount),
        display_name: stack
            .components
            .custom_name
            .as_ref()
            .map(from_sdk_component),
        lore: stack
            .components
            .lore
            .iter()
            .map(from_sdk_component)
            .collect(),
        enchantments: stack
            .components
            .enchantments
            .iter()
            .map(|(key, level)| (key.to_string(), *level))
            .collect(),
        hide_attributes: stack
            .components
            .flags
            .contains(&sunrise_plugin_sdk::item_meta::ItemFlag::HideAttributes),
        hide_enchantments: stack
            .components
            .flags
            .contains(&sunrise_plugin_sdk::item_meta::ItemFlag::HideEnchants),
        model_data: stack.components.custom_model_data,
    }
}

impl TryFrom<&crate::engine::RenderedItem> for sunrise_plugin_sdk::item::ItemStack {
    type Error = sunrise_plugin_sdk::error::SdkError;

    fn try_from(item: &crate::engine::RenderedItem) -> Result<Self, Self::Error> {
        to_sdk_item_stack(item)
    }
}

/// Convert a [`RenderedMenu`] into an SDK chest [`Inventory`].
pub fn to_sdk_inventory(
    menu: &crate::engine::RenderedMenu,
) -> sunrise_plugin_sdk::error::SdkResult<sunrise_plugin_sdk::inventory::Inventory> {
    if menu.size == 0 || !menu.size.is_multiple_of(9) || menu.size > 54 {
        return Err(sunrise_plugin_sdk::error::SdkError::InvalidArgument(
            format!("invalid chest menu size: {}", menu.size),
        ));
    }
    let rows = (menu.size / 9) as u8;
    let mut inventory = sunrise_plugin_sdk::inventory::Inventory::new(
        sunrise_plugin_sdk::inventory::InventoryKind::Chest(rows),
    )
    .with_title(to_sdk_component(&menu.title));
    for (&slot, item) in &menu.items {
        let stack = to_sdk_item_stack(item)?;
        inventory.set(slot, Some(stack))?;
    }
    Ok(inventory)
}

impl TryFrom<&crate::engine::RenderedMenu> for sunrise_plugin_sdk::inventory::Inventory {
    type Error = sunrise_plugin_sdk::error::SdkError;

    fn try_from(menu: &crate::engine::RenderedMenu) -> Result<Self, Self::Error> {
        to_sdk_inventory(menu)
    }
}

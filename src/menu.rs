//! Parsed menu model shared by the loader, renderer and registry.

use crate::action::ActionSpec;
use crate::requirement::RequirementList;

/// A fully validated chest menu.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuDefinition {
    pub name: String,
    /// Raw titles; one entry per render, cycling in order. Placeholders resolve per render.
    pub titles: Vec<String>,
    /// Inventory size, always a multiple of 9 in `9..=54`.
    pub size: usize,
    /// Lowercase command aliases that open this menu.
    pub open_commands: Vec<String>,
    pub open_requirements: Option<RequirementList>,
    pub open_actions: Vec<ActionSpec>,
    /// Actions run when the inventory closes.
    pub close_actions: Vec<ActionSpec>,
    /// Refresh cadence in server ticks (upstream `update_interval`).
    pub update_interval: u64,
    pub items: Vec<MenuItemDefinition>,
}

impl MenuDefinition {
    pub fn item(&self, id: &str) -> Option<&MenuItemDefinition> {
        self.items.iter().find(|item| item.id == id)
    }
}

/// One config item, which may occupy several slots and several click lanes.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItemDefinition {
    pub id: String,
    pub material: String,
    pub slots: Vec<usize>,
    /// Lower numbers win when several items claim the same slot.
    pub priority: i64,
    pub amount: AmountSpec,
    pub display_name: Option<String>,
    pub lore: Vec<String>,
    /// Enchantment name and level, in config order.
    pub enchantments: Vec<(String, u16)>,
    pub hide_attributes: bool,
    pub hide_enchantments: bool,
    pub model_data: Option<i32>,
    pub view_requirements: Option<RequirementList>,
    pub handlers: ClickHandlers,
}

/// Fixed stack size or a placeholder-bearing expression parsed at render time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmountSpec {
    Fixed(u32),
    Dynamic(String),
}

impl AmountSpec {
    pub fn raw(&self) -> String {
        match self {
            Self::Fixed(amount) => amount.to_string(),
            Self::Dynamic(text) => text.clone(),
        }
    }
}

/// Click lanes modelled by the crate. Each lane is independently gated by requirements.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClickHandlers {
    pub any: Option<ClickHandlerDefinition>,
    pub left: Option<ClickHandlerDefinition>,
    pub right: Option<ClickHandlerDefinition>,
    pub middle: Option<ClickHandlerDefinition>,
    pub shift_left: Option<ClickHandlerDefinition>,
    pub shift_right: Option<ClickHandlerDefinition>,
}

/// Actions and requirements bound to one click lane.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickHandlerDefinition {
    pub actions: Vec<ActionSpec>,
    pub requirements: Option<RequirementList>,
}

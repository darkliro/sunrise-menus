//! Menu and command-alias lookup.
//!
//! Registration is atomic: a menu with a duplicate name or a conflicting/reserved command alias
//! is rejected without mutating the registry.

use std::collections::BTreeMap;

use crate::error::MenuError;
use crate::menu::MenuDefinition;

/// Commands owned by the router; a menu may not claim them as open aliases.
pub const RESERVED_COMMANDS: [&str; 2] = ["dm", "menu"];

#[derive(Debug, Default, Clone)]
pub struct MenuRegistry {
    menus: BTreeMap<String, MenuDefinition>,
    commands: BTreeMap<String, String>,
}

impl MenuRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a menu and all of its open aliases.
    pub fn insert(&mut self, menu: MenuDefinition) -> Result<(), MenuError> {
        if self.menus.contains_key(&menu.name) {
            return Err(MenuError::DuplicateMenu(menu.name));
        }

        for command in &menu.open_commands {
            if RESERVED_COMMANDS.contains(&command.as_str()) {
                return Err(MenuError::ReservedCommand(command.clone()));
            }
            if self.commands.contains_key(command) {
                return Err(MenuError::DuplicateCommand(command.clone()));
            }
        }

        for command in &menu.open_commands {
            self.commands.insert(command.clone(), menu.name.clone());
        }
        self.menus.insert(menu.name.clone(), menu);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&MenuDefinition> {
        self.menus.get(name)
    }

    pub fn remove(&mut self, name: &str) -> Option<MenuDefinition> {
        let menu = self.menus.remove(name)?;
        self.commands.retain(|_, owner| owner != name);
        Some(menu)
    }

    pub fn menu_for_command(&self, command: &str) -> Option<&str> {
        self.commands.get(command).map(String::as_str)
    }

    /// Menu names in stable order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.menus.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.menus.len()
    }

    pub fn is_empty(&self) -> bool {
        self.menus.is_empty()
    }
}

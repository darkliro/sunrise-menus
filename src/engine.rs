//! Rendering, requirement evaluation, click dispatch and the command router.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::PlayerRef;
use crate::action::{ActionKind, ActionSpec};
use crate::bridge::{EconomyProvider, PermissionProvider, PlaceholderProvider};
use crate::command::{CommandReply, NO_PERMISSION, PLAYERS_ONLY, Sender, USAGE};
use crate::error::{ActionError, MenuError};
use crate::host::MenuHost;
use crate::menu::{AmountSpec, MenuDefinition, MenuItemDefinition};
use crate::registry::MenuRegistry;
use crate::requirement::EvalContext;

pub const OPEN_PERMISSION: &str = "deluxemenus.open";
pub const LIST_PERMISSION: &str = "deluxemenus.list";
pub const RELOAD_PERMISSION: &str = "deluxemenus.reload";

const HELP: [&str; 3] = [
    "/dm open <menu> - open a menu",
    "/dm list - list loaded menus",
    "/menu <menu> - open a menu",
];

/// Which physical click triggered dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickKind {
    Left,
    Right,
    Middle,
    ShiftLeft,
    ShiftRight,
}

/// A slot ready to be turned into an inventory item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedItem {
    pub item_id: String,
    pub slot: usize,
    pub material: String,
    pub amount: u32,
    pub display_name: Option<String>,
    pub lore: Vec<String>,
    pub enchantments: Vec<(String, u16)>,
    pub hide_attributes: bool,
    pub hide_enchantments: bool,
    pub model_data: Option<i32>,
}

/// One fully resolved menu frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMenu {
    pub name: String,
    pub title: String,
    pub size: usize,
    pub items: BTreeMap<usize, RenderedItem>,
}

/// Result of an open attempt. Requirements failures are errors; action failures are reported.
#[derive(Debug, Clone)]
pub struct OpenOutcome {
    pub menu: RenderedMenu,
    pub errors: Vec<ActionError>,
}

/// Result of a click. `handled` means a matching lane consumed the click, even if its
/// requirements denied the actions (upstream behaves the same way).
#[derive(Debug, Clone)]
pub struct ClickOutcome {
    pub handled: bool,
    pub errors: Vec<ActionError>,
}

/// Result of running a menu's close actions.
#[derive(Debug, Clone)]
pub struct CloseOutcome {
    pub errors: Vec<ActionError>,
}

pub struct MenuEngine {
    placeholders: Arc<dyn PlaceholderProvider>,
    permissions: Arc<dyn PermissionProvider>,
    economy: Option<Arc<dyn EconomyProvider>>,
    registry: MenuRegistry,
    render_sequence: AtomicU64,
}

impl MenuEngine {
    pub fn new(
        placeholders: Arc<dyn PlaceholderProvider>,
        permissions: Arc<dyn PermissionProvider>,
        economy: Option<Arc<dyn EconomyProvider>>,
    ) -> Self {
        Self {
            placeholders,
            permissions,
            economy,
            registry: MenuRegistry::new(),
            render_sequence: AtomicU64::new(0),
        }
    }

    pub fn register(&mut self, menu: MenuDefinition) -> Result<(), MenuError> {
        self.registry.insert(menu)
    }

    pub fn register_toml(&mut self, name: &str, source: &str) -> Result<(), MenuError> {
        let menu = crate::config::parse_menu(name, source)?;
        self.registry.insert(menu)
    }

    /// Remove a registered menu, releasing its command aliases.
    pub fn remove(&mut self, name: &str) -> Option<MenuDefinition> {
        self.registry.remove(name)
    }

    pub fn registry(&self) -> &MenuRegistry {
        &self.registry
    }

    pub fn menu(&self, name: &str) -> Option<&MenuDefinition> {
        self.registry.get(name)
    }

    pub fn permissions(&self) -> &dyn PermissionProvider {
        self.permissions.as_ref()
    }

    /// Resolve every permission node reachable from menus and built-in commands for `viewer`.
    pub fn permission_nodes(&self, viewer: &PlayerRef) -> BTreeSet<String> {
        let mut nodes = BTreeSet::new();
        for node in [OPEN_PERMISSION, LIST_PERMISSION, RELOAD_PERMISSION] {
            nodes.insert(node.to_owned());
        }
        for name in self.registry.names() {
            let Some(menu) = self.registry.get(name) else {
                continue;
            };
            if let Some(requirements) = &menu.open_requirements {
                self.collect_permission_nodes(requirements, viewer, &mut nodes);
            }
            for item in &menu.items {
                if let Some(requirements) = &item.view_requirements {
                    self.collect_permission_nodes(requirements, viewer, &mut nodes);
                }
                for handler in [
                    item.handlers.any.as_ref(),
                    item.handlers.left.as_ref(),
                    item.handlers.right.as_ref(),
                    item.handlers.middle.as_ref(),
                    item.handlers.shift_left.as_ref(),
                    item.handlers.shift_right.as_ref(),
                ]
                .into_iter()
                .flatten()
                {
                    if let Some(requirements) = &handler.requirements {
                        self.collect_permission_nodes(requirements, viewer, &mut nodes);
                    }
                }
            }
        }
        nodes
    }

    fn collect_permission_nodes(
        &self,
        requirements: &crate::requirement::RequirementList,
        viewer: &PlayerRef,
        out: &mut BTreeSet<String>,
    ) {
        for entry in &requirements.entries {
            if let crate::requirement::Requirement::Permission { node, .. } = &entry.requirement {
                out.insert(self.placeholders.resolve(viewer, node));
            }
        }
    }

    pub fn render(&self, viewer: &PlayerRef, menu_name: &str) -> Result<RenderedMenu, MenuError> {
        self.render_with_permissions(viewer, menu_name, self.permissions.as_ref())
    }

    pub fn render_with_permissions(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        permissions: &dyn PermissionProvider,
    ) -> Result<RenderedMenu, MenuError> {
        let menu = self
            .registry
            .get(menu_name)
            .ok_or_else(|| MenuError::UnknownMenu(menu_name.to_string()))?;
        let context = self.context_with(viewer, permissions);
        Ok(self.render_definition(menu, &context))
    }

    pub fn open(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        host: &mut dyn MenuHost,
    ) -> Result<OpenOutcome, MenuError> {
        self.open_with_permissions(viewer, menu_name, host, self.permissions.as_ref())
    }

    pub fn open_with_permissions(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        host: &mut dyn MenuHost,
        permissions: &dyn PermissionProvider,
    ) -> Result<OpenOutcome, MenuError> {
        let menu = self
            .registry
            .get(menu_name)
            .ok_or_else(|| MenuError::UnknownMenu(menu_name.to_string()))?;
        let context = self.context_with(viewer, permissions);
        let mut errors = Vec::new();

        if let Some(requirements) = &menu.open_requirements {
            let evaluation = requirements.evaluate(&context);
            errors.extend(self.execute_actions(&evaluation.actions, viewer, host));
            if !evaluation.passed {
                return Err(MenuError::RequirementsNotMet(menu.name.clone()));
            }
        }

        errors.extend(self.execute_actions(&menu.open_actions, viewer, host));
        let rendered = self.render_definition(menu, &context);

        Ok(OpenOutcome {
            menu: rendered,
            errors,
        })
    }

    /// Run a menu's close actions. The host calls this from its inventory-close listener.
    pub fn close(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        host: &mut dyn MenuHost,
    ) -> Result<CloseOutcome, MenuError> {
        let menu = self
            .registry
            .get(menu_name)
            .ok_or_else(|| MenuError::UnknownMenu(menu_name.to_string()))?;
        let errors = self.execute_actions(&menu.close_actions, viewer, host);
        Ok(CloseOutcome { errors })
    }

    pub fn click(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        slot: usize,
        click: ClickKind,
        host: &mut dyn MenuHost,
    ) -> Result<ClickOutcome, MenuError> {
        self.click_with_permissions(
            viewer,
            menu_name,
            slot,
            click,
            host,
            self.permissions.as_ref(),
        )
    }

    pub fn click_with_permissions(
        &self,
        viewer: &PlayerRef,
        menu_name: &str,
        slot: usize,
        click: ClickKind,
        host: &mut dyn MenuHost,
        permissions: &dyn PermissionProvider,
    ) -> Result<ClickOutcome, MenuError> {
        let menu = self
            .registry
            .get(menu_name)
            .ok_or_else(|| MenuError::UnknownMenu(menu_name.to_string()))?;
        let context = self.context_with(viewer, permissions);

        let Some(item) = self.select_item(menu, slot, &context) else {
            return Ok(ClickOutcome {
                handled: false,
                errors: Vec::new(),
            });
        };

        let mut handlers = Vec::new();
        if let Some(handler) = &item.handlers.any {
            handlers.push(handler);
        }
        match click {
            ClickKind::Left => handlers.extend(item.handlers.left.as_ref()),
            ClickKind::Right => handlers.extend(item.handlers.right.as_ref()),
            ClickKind::Middle => handlers.extend(item.handlers.middle.as_ref()),
            ClickKind::ShiftLeft => handlers.extend(item.handlers.shift_left.as_ref()),
            ClickKind::ShiftRight => handlers.extend(item.handlers.shift_right.as_ref()),
        }

        let Some(handler) = handlers.into_iter().next() else {
            return Ok(ClickOutcome {
                handled: false,
                errors: Vec::new(),
            });
        };

        let mut errors = Vec::new();
        if let Some(requirements) = &handler.requirements {
            let evaluation = requirements.evaluate(&context);
            errors.extend(self.execute_actions(&evaluation.actions, viewer, host));
            if !evaluation.passed {
                return Ok(ClickOutcome {
                    handled: true,
                    errors,
                });
            }
        }
        errors.extend(self.execute_actions(&handler.actions, viewer, host));
        Ok(ClickOutcome {
            handled: true,
            errors,
        })
    }

    /// Route `/dm`, `/menu` and registered menu aliases.
    pub fn dispatch(
        &self,
        sender: &Sender,
        input: &str,
        host: &mut dyn MenuHost,
    ) -> Result<CommandReply, MenuError> {
        self.dispatch_with_permissions(sender, input, host, self.permissions.as_ref())
    }

    pub fn dispatch_with_permissions(
        &self,
        sender: &Sender,
        input: &str,
        host: &mut dyn MenuHost,
        permissions: &dyn PermissionProvider,
    ) -> Result<CommandReply, MenuError> {
        let line = input.trim().trim_start_matches('/');
        let mut parts = line.split_whitespace();
        let Some(command) = parts.next() else {
            return Ok(CommandReply::messages(help()));
        };
        let command = command.to_ascii_lowercase();
        let args: Vec<&str> = parts.collect();

        match command.as_str() {
            "dm" => self.dispatch_dm(sender, &args, host, permissions),
            "menu" => {
                let Some(menu) = args.first() else {
                    return Ok(CommandReply::message(USAGE));
                };
                self.open_for_sender(sender, menu, host, permissions)
            }
            alias => {
                let Some(menu) = self.registry.menu_for_command(alias).map(str::to_string) else {
                    return Ok(CommandReply::message(format!(
                        "Unknown command or menu: /{alias}"
                    )));
                };
                self.open_for_sender(sender, &menu, host, permissions)
            }
        }
    }

    fn dispatch_dm(
        &self,
        sender: &Sender,
        args: &[&str],
        host: &mut dyn MenuHost,
        permissions: &dyn PermissionProvider,
    ) -> Result<CommandReply, MenuError> {
        let Some(subcommand) = args.first() else {
            return Ok(CommandReply::messages(help()));
        };

        match subcommand.to_ascii_lowercase().as_str() {
            "help" => Ok(CommandReply::messages(help())),
            "list" => {
                if !allowed_with_permissions(sender, LIST_PERMISSION, permissions) {
                    return Ok(CommandReply::message(NO_PERMISSION));
                }
                let names: Vec<&str> = self.registry.names().collect();
                if names.is_empty() {
                    return Ok(CommandReply::message("No menus loaded."));
                }
                Ok(CommandReply::message(names.join(", ")))
            }
            "open" => {
                if !allowed_with_permissions(sender, OPEN_PERMISSION, permissions) {
                    return Ok(CommandReply::message(NO_PERMISSION));
                }
                let Some(menu) = args.get(1) else {
                    return Ok(CommandReply::message(USAGE));
                };
                self.open_for_sender(sender, menu, host, permissions)
            }
            _ => Ok(CommandReply::message(USAGE)),
        }
    }

    fn open_for_sender(
        &self,
        sender: &Sender,
        menu_name: &str,
        host: &mut dyn MenuHost,
        permissions: &dyn PermissionProvider,
    ) -> Result<CommandReply, MenuError> {
        let Some(player) = sender.player() else {
            return Ok(CommandReply::message(PLAYERS_ONLY));
        };
        let outcome = self.open_with_permissions(player, menu_name, host, permissions)?;
        Ok(CommandReply::opened(outcome.menu, outcome.errors))
    }

    pub fn allowed(&self, sender: &Sender, node: &str) -> bool {
        allowed_with_permissions(sender, node, self.permissions.as_ref())
    }

    pub fn allowed_with_permissions(
        &self,
        sender: &Sender,
        node: &str,
        permissions: &dyn PermissionProvider,
    ) -> bool {
        allowed_with_permissions(sender, node, permissions)
    }

    fn context_with<'a>(
        &'a self,
        viewer: &'a PlayerRef,
        permissions: &'a dyn PermissionProvider,
    ) -> EvalContext<'a> {
        EvalContext {
            viewer,
            placeholders: self.placeholders.as_ref(),
            permissions,
            economy: self.economy.as_deref(),
        }
    }

    fn render_definition(&self, menu: &MenuDefinition, context: &EvalContext<'_>) -> RenderedMenu {
        let mut items = BTreeMap::new();
        for slot in 0..menu.size {
            let Some(item) = self.select_item(menu, slot, context) else {
                continue;
            };
            items.insert(
                slot,
                RenderedItem {
                    item_id: item.id.clone(),
                    slot,
                    material: item.material.clone(),
                    amount: render_amount(&item.amount, context),
                    display_name: item
                        .display_name
                        .as_deref()
                        .map(|name| context.resolve(name)),
                    lore: item.lore.iter().map(|line| context.resolve(line)).collect(),
                    enchantments: item.enchantments.clone(),
                    hide_attributes: item.hide_attributes,
                    hide_enchantments: item.hide_enchantments,
                    model_data: item.model_data,
                },
            );
        }

        let frame = self.render_sequence.fetch_add(1, Ordering::Relaxed);
        let title = menu
            .titles
            .get(frame as usize % menu.titles.len().max(1))
            .map_or("", String::as_str);

        RenderedMenu {
            name: menu.name.clone(),
            title: context.resolve(title),
            size: menu.size,
            items,
        }
    }

    fn select_item<'a>(
        &self,
        menu: &'a MenuDefinition,
        slot: usize,
        context: &EvalContext<'_>,
    ) -> Option<&'a MenuItemDefinition> {
        let mut candidates: Vec<&MenuItemDefinition> = menu
            .items
            .iter()
            .filter(|item| item.slots.contains(&slot))
            .collect();
        candidates.sort_by(|left, right| {
            left.priority
                .cmp(&right.priority)
                .then_with(|| left.id.cmp(&right.id))
        });
        candidates
            .into_iter()
            .find(|item| match &item.view_requirements {
                Some(requirements) => requirements.evaluate(context).passed,
                None => true,
            })
    }

    fn execute_actions(
        &self,
        actions: &[ActionSpec],
        viewer: &PlayerRef,
        host: &mut dyn MenuHost,
    ) -> Vec<ActionError> {
        let mut errors = Vec::new();
        for action in actions {
            if !self.chance_passes(action, viewer) {
                continue;
            }
            let delay = self.action_delay(action, viewer);
            if delay > 0 {
                host.schedule_delayed(viewer, delay, action);
                continue;
            }
            if let Err(error) = self.execute_action(action, viewer, host) {
                errors.push(error);
            }
        }
        errors
    }

    fn chance_passes(&self, action: &ActionSpec, viewer: &PlayerRef) -> bool {
        let Some(raw) = &action.chance else {
            return true;
        };
        let Ok(chance) = self.placeholders.resolve(viewer, raw).trim().parse::<f64>() else {
            return false;
        };
        if !chance.is_finite() {
            return false;
        }
        chance >= 100.0 || random_percent() <= chance
    }

    fn action_delay(&self, action: &ActionSpec, viewer: &PlayerRef) -> u64 {
        let Some(raw) = &action.delay else {
            return 0;
        };
        self.placeholders
            .resolve(viewer, raw)
            .trim()
            .parse::<u64>()
            .unwrap_or(0)
    }

    /// Execute one action immediately, ignoring its delay and chance modifiers.
    ///
    /// Hosts call this from their scheduler once a delayed action is due; the chance check
    /// already happened when the action was queued.
    pub fn execute_action(
        &self,
        action: &ActionSpec,
        viewer: &PlayerRef,
        host: &mut dyn MenuHost,
    ) -> Result<(), ActionError> {
        let payload = self.placeholders.resolve(viewer, &action.payload);

        match action.kind {
            ActionKind::Player => {
                let command = command_text(&payload);
                if command.is_empty() {
                    return Err(ActionError::EmptyPayload {
                        action: action.kind.identifier(),
                    });
                }
                host.player_command(viewer, command);
            }
            ActionKind::Console => {
                let command = command_text(&payload);
                if command.is_empty() {
                    return Err(ActionError::EmptyPayload {
                        action: action.kind.identifier(),
                    });
                }
                host.console_command(command);
            }
            ActionKind::Message => host.message(viewer, &payload),
            ActionKind::OpenMenu => {
                let Some(menu) = payload.split_whitespace().next() else {
                    return Err(ActionError::EmptyPayload {
                        action: action.kind.identifier(),
                    });
                };
                if self.registry.get(menu).is_none() {
                    return Err(ActionError::UnknownMenu(menu.to_string()));
                }
                host.open_menu(viewer, menu).map_err(ActionError::Host)?;
            }
            ActionKind::Close => host.close_menu(viewer),
            ActionKind::Sound => {
                let (sound, volume, pitch) = parse_sound(&payload)?;
                host.play_sound(viewer, sound, volume, pitch);
            }
            ActionKind::TakeMoney => {
                let amount = parse_amount(&payload)?;
                let economy = self.economy.as_deref().ok_or(ActionError::MissingEconomy)?;
                economy.withdraw(viewer, amount)?;
            }
            ActionKind::GiveMoney => {
                let amount = parse_amount(&payload)?;
                let economy = self.economy.as_deref().ok_or(ActionError::MissingEconomy)?;
                economy.deposit(viewer, amount)?;
            }
            ActionKind::Refresh => host.refresh_menu(viewer),
        }

        Ok(())
    }
}

fn allowed_with_permissions(
    sender: &Sender,
    node: &str,
    permissions: &dyn PermissionProvider,
) -> bool {
    match sender {
        Sender::Console => true,
        Sender::Player(player) => permissions.has(player, node),
    }
}

fn render_amount(amount: &AmountSpec, context: &EvalContext<'_>) -> u32 {
    let amount = match amount {
        AmountSpec::Fixed(amount) => *amount,
        AmountSpec::Dynamic(text) => context
            .resolve(text)
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|amount| *amount >= 1)
            .unwrap_or(1),
    };
    amount.clamp(1, 64)
}

fn command_text(payload: &str) -> &str {
    let command = payload.trim();
    command.strip_prefix('/').unwrap_or(command)
}

fn parse_amount(text: &str) -> Result<f64, ActionError> {
    let text = text.trim();
    let amount = text
        .parse::<f64>()
        .map_err(|_| ActionError::InvalidAmount(text.to_string()))?;
    if !amount.is_finite() || amount < 0.0 {
        return Err(ActionError::InvalidAmount(text.to_string()));
    }
    Ok(amount)
}

fn parse_sound(payload: &str) -> Result<(&str, f32, f32), ActionError> {
    let mut parts = payload.split_whitespace();
    let Some(name) = parts.next() else {
        return Err(ActionError::EmptyPayload { action: "[sound]" });
    };

    let volume = match parts.next() {
        Some(value) => value
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| ActionError::InvalidSound(payload.to_string()))?,
        None => 1.0,
    };
    let pitch = match parts.next() {
        Some(value) => value
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| ActionError::InvalidSound(payload.to_string()))?,
        None => 1.0,
    };

    if parts.next().is_some() {
        return Err(ActionError::InvalidSound(payload.to_string()));
    }

    Ok((name, volume, pitch))
}

fn help() -> Vec<String> {
    HELP.iter().map(|line| (*line).to_string()).collect()
}

/// Uniform percentage in `0.0..100.0` with two decimals, matching upstream's roll shape.
fn random_percent() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    hasher.write_u128(nanos);
    (hasher.finish() % 10_000) as f64 / 100.0
}

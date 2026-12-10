//! `sunrise-plugin-sdk` v3.3.0 host binding for the chest-GUI menus engine.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sunrise_plugin_sdk::actor::{CommandActor, MessageSink};
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::{Cancellable, EventPriority};
use sunrise_plugin_sdk::events::{InventoryClickEvent, InventoryCloseEvent};
use sunrise_plugin_sdk::feedback::{Sound, SoundCategory};
use sunrise_plugin_sdk::identity::PlayerId as SdkPlayerId;
use sunrise_plugin_sdk::inventory::{ClickType, InventorySection};
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::pdc::NamespacedKey;
use sunrise_plugin_sdk::plugin::{CommandResult, PluginMeta};
use sunrise_plugin_sdk::server::ServerContext;

use crate::bridge::{PermissionProvider, PlaceholderProvider};
use crate::{
    ClickKind, MenuDefinition, MenuEngine, MenuError, MenuHost, PlayerRef, RenderedMenu, Sender,
    to_sdk_component, to_sdk_inventory,
};

const MAX_NESTED_OPENS: usize = 16;

/// Placeholder expansion that resolves only the viewer name, leaving unknown tokens untouched.
#[derive(Debug, Default)]
struct ViewerNamePlaceholders;

impl PlaceholderProvider for ViewerNamePlaceholders {
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String {
        input.replace("%player_name%", &viewer.name)
    }
}

/// Default permission gate; the host swaps in a real provider through [`MenusPlugin::with_engine`].
#[derive(Debug, Default)]
struct AllowAllPermissions;

impl PermissionProvider for AllowAllPermissions {
    fn has(&self, _player: &PlayerRef, _node: &str) -> bool {
        true
    }
}

#[derive(Debug, Default)]
struct MenusCounters {
    opens: AtomicU64,
    clicks: AtomicU64,
    closes: AtomicU64,
}

/// Shared menus core exposed to other plugins through the service registry.
#[derive(Clone)]
pub struct MenusService {
    engine: Arc<Mutex<MenuEngine>>,
    open_menus: Arc<Mutex<BTreeMap<u128, String>>>,
    counters: Arc<MenusCounters>,
}

impl MenusService {
    pub fn new(engine: MenuEngine) -> Self {
        Self {
            engine: Arc::new(Mutex::new(engine)),
            open_menus: Arc::new(Mutex::new(BTreeMap::new())),
            counters: Arc::new(MenusCounters::default()),
        }
    }

    fn engine(&self) -> MutexGuard<'_, MenuEngine> {
        self.engine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open_menus(&self) -> MutexGuard<'_, BTreeMap<u128, String>> {
        self.open_menus
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn register(&self, menu: MenuDefinition) -> Result<(), MenuError> {
        self.engine().register(menu)
    }

    pub fn register_toml(&self, name: &str, source: &str) -> Result<(), MenuError> {
        self.engine().register_toml(name, source)
    }

    pub fn menu_names(&self) -> Vec<String> {
        self.engine()
            .registry()
            .names()
            .map(str::to_owned)
            .collect()
    }

    pub fn render(&self, viewer: &PlayerRef, menu: &str) -> Result<RenderedMenu, MenuError> {
        self.engine().render(viewer, menu)
    }

    pub fn open_menu_name(&self, viewer: &PlayerRef) -> Option<String> {
        self.open_menus().get(&viewer.id).cloned()
    }

    pub fn is_open(&self, viewer: &PlayerRef) -> bool {
        self.open_menus().contains_key(&viewer.id)
    }

    pub fn open_count(&self) -> u64 {
        self.counters.opens.load(Ordering::Relaxed)
    }

    pub fn click_count(&self) -> u64 {
        self.counters.clicks.load(Ordering::Relaxed)
    }

    pub fn close_count(&self) -> u64 {
        self.counters.closes.load(Ordering::Relaxed)
    }

    fn record_open(&self, viewer: &PlayerRef, menu: String) {
        self.open_menus().insert(viewer.id, menu);
        self.counters.opens.fetch_add(1, Ordering::Relaxed);
    }

    fn record_close(&self, viewer: &PlayerRef) {
        self.open_menus().remove(&viewer.id);
        self.counters.closes.fetch_add(1, Ordering::Relaxed);
    }

    fn record_click(&self) {
        self.counters.clicks.fetch_add(1, Ordering::Relaxed);
    }

    fn clear_open_menus(&self) {
        self.open_menus().clear();
    }
}

/// First-party menus plugin descriptor; owns the engine and registers the menu service.
pub struct MenusPlugin {
    meta: PluginMeta,
    service: MenusService,
}

impl Default for MenusPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl MenusPlugin {
    pub const NAME: &'static str = "sunrise-menus";
    pub const PAPI_SOFT_DEPENDENCY: &'static str = "sunrise-papi";

    /// Menus engine with viewer-name placeholders, permissive gates and no economy provider.
    pub fn new() -> Self {
        Self::with_engine(MenuEngine::new(
            Arc::new(ViewerNamePlaceholders),
            Arc::new(AllowAllPermissions),
            None,
        ))
    }

    /// Menus engine owned by the caller, so the host decides placeholders, permissions and economy.
    pub fn with_engine(engine: MenuEngine) -> Self {
        let mut meta = PluginMeta::new(Self::NAME, env!("CARGO_PKG_VERSION"));
        meta.soft_depends
            .push(Self::PAPI_SOFT_DEPENDENCY.to_owned());
        Self {
            meta,
            service: MenusService::new(engine),
        }
    }

    pub fn service(&self) -> MenusService {
        self.service.clone()
    }
}

impl Plugin for MenusPlugin {
    fn meta(&self) -> &PluginMeta {
        &self.meta
    }

    fn on_enable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        ctx.register_service(Arc::new(self.service.clone()))?;

        let menu_service = self.service.clone();
        ctx.register_command(
            CommandSpec::new("menu")
                .alias("menus")
                .description("Open a menu by name")
                .usage("/menu <menu>")
                .arg(ArgSpec::optional("menu")),
            Box::new(move |command, server, sink| {
                run_command(&menu_service, command, server, sink)
            }),
        )?;

        let dm_service = self.service.clone();
        ctx.register_command(
            CommandSpec::new("dm")
                .alias("deluxemenus")
                .description("Open and inspect loaded menus")
                .usage("/dm <open|list|help> [menu]")
                .arg(ArgSpec::optional("args").with_suggestions(["open", "list", "help"])),
            Box::new(move |command, server, sink| run_command(&dm_service, command, server, sink)),
        )?;

        let click_service = self.service.clone();
        ctx.subscribe_cancellable::<InventoryClickEvent>(
            EventPriority::Normal,
            true,
            move |event, server| handle_click(&click_service, event, server),
        );

        let close_service = self.service.clone();
        ctx.subscribe::<InventoryCloseEvent>(EventPriority::Normal, move |event, server| {
            close_service.record_close(&player_ref_for(server, event.player));
        });

        Ok(())
    }

    fn on_disable(&mut self, _ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        self.service.clear_open_menus();
        Ok(())
    }
}

fn run_command(
    service: &MenusService,
    command: &CommandContext<'_>,
    server: &mut dyn ServerContext,
    sink: &mut dyn MessageSink,
) -> CommandResult {
    let sender = sender_for(command.actor);
    let line = command_line(command);
    match dispatch_line(service, &sender, &line, server) {
        Ok(result) => {
            for (_, message) in &result.messages {
                sink.send_message(message);
            }
            if result.opened.is_some() || result.messages.is_empty() {
                CommandResult::Ok(None)
            } else {
                let joined = result
                    .messages
                    .iter()
                    .map(|(_, message)| message.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                CommandResult::Ok(Some(joined))
            }
        }
        Err(err) => CommandResult::Error(err.to_string()),
    }
}

struct DispatchResult {
    messages: Vec<(PlayerRef, String)>,
    opened: Option<RenderedMenu>,
}

fn dispatch_line(
    service: &MenusService,
    sender: &Sender,
    line: &str,
    server: &mut dyn ServerContext,
) -> Result<DispatchResult, MenuError> {
    let mut adapter = SdkMenuHost::new(server);
    let reply = {
        let engine = service.engine();
        let reply = engine.dispatch(sender, line, &mut adapter)?;
        if let (Some(menu), Some(viewer)) = (reply.opened.as_ref(), sender.player()) {
            adapter.display(viewer, menu, service);
        }
        adapter.flush(&engine, service);
        reply
    };
    let mut messages = Vec::new();
    if !reply.messages.is_empty() {
        let viewer = sender
            .player()
            .cloned()
            .unwrap_or_else(|| PlayerRef::new(0, "Console"));
        messages.extend(
            reply
                .messages
                .iter()
                .map(|message| (viewer.clone(), message.clone())),
        );
    }
    messages.extend(adapter.messages);
    Ok(DispatchResult {
        messages,
        opened: reply.opened,
    })
}

fn sender_for(actor: &CommandActor) -> Sender {
    actor.player_ref().map_or(Sender::Console, |player| {
        Sender::Player(PlayerRef::from(player))
    })
}

fn command_line(command: &CommandContext<'_>) -> String {
    let mut line = String::from(command.label);
    for arg in command.args {
        line.push(' ');
        line.push_str(arg);
    }
    line
}

fn player_ref_for(server: &dyn ServerContext, id: SdkPlayerId) -> PlayerRef {
    let name = server
        .online_players()
        .into_iter()
        .find(|player| player.id == id)
        .map(|player| player.name)
        .unwrap_or_default();
    PlayerRef::new(id.as_u128(), name)
}

fn click_kind(click: ClickType) -> Option<ClickKind> {
    match click {
        ClickType::Left => Some(ClickKind::Left),
        ClickType::Right => Some(ClickKind::Right),
        ClickType::ShiftLeft => Some(ClickKind::ShiftLeft),
        ClickType::ShiftRight => Some(ClickKind::ShiftRight),
        _ => None,
    }
}

fn handle_click(
    service: &MenusService,
    event: &mut InventoryClickEvent,
    server: &mut dyn ServerContext,
) {
    let viewer = player_ref_for(server, event.player);
    let Some(menu) = service.open_menu_name(&viewer) else {
        return;
    };
    if event.clicked_section != Some(InventorySection::Top) {
        return;
    }
    let Ok(slot) = usize::try_from(event.slot) else {
        return;
    };
    // A tracked top-inventory click never reaches the vanilla inventory.
    event.set_cancelled(true);
    let Some(click) = click_kind(event.click) else {
        return;
    };

    let mut adapter = SdkMenuHost::new(server);
    let engine = service.engine();
    match engine.click(&viewer, &menu, slot, click, &mut adapter) {
        Ok(_) => adapter.flush(&engine, service),
        Err(err) => adapter.messages.push((viewer.clone(), err.to_string())),
    }
    drop(engine);
    adapter.flush_messages();
    service.record_click();
}

struct SdkMenuHost<'a> {
    server: &'a mut dyn ServerContext,
    messages: Vec<(PlayerRef, String)>,
    pending_opens: VecDeque<(PlayerRef, String)>,
    pending_close: Option<PlayerRef>,
    pending_refresh: Option<PlayerRef>,
}

impl<'a> SdkMenuHost<'a> {
    fn new(server: &'a mut dyn ServerContext) -> Self {
        Self {
            server,
            messages: Vec::new(),
            pending_opens: VecDeque::new(),
            pending_close: None,
            pending_refresh: None,
        }
    }

    fn display(&mut self, viewer: &PlayerRef, menu: &RenderedMenu, service: &MenusService) {
        let inventory = match to_sdk_inventory(menu) {
            Ok(inventory) => inventory,
            Err(err) => {
                self.messages.push((
                    viewer.clone(),
                    format!("menu '{}' could not be displayed: {err}", menu.name),
                ));
                return;
            }
        };
        let title = to_sdk_component(&menu.title);
        let mut opened = false;
        self.server
            .with_player(SdkPlayerId::new(viewer.id), &mut |player| {
                opened = player
                    .open_inventory(inventory.clone(), title.clone())
                    .is_ok();
            });
        if opened {
            service.record_open(viewer, menu.name.clone());
        } else {
            self.messages
                .push((viewer.clone(), "player is not online".to_owned()));
        }
    }

    fn flush(&mut self, engine: &MenuEngine, service: &MenusService) {
        let mut queue = std::mem::take(&mut self.pending_opens);
        let mut depth = 0;
        while let Some((viewer, name)) = queue.pop_front() {
            if depth >= MAX_NESTED_OPENS {
                self.messages.push((
                    viewer,
                    "nested menu opens exceeded the safety limit".to_owned(),
                ));
                break;
            }
            depth += 1;
            match engine.open(&viewer, &name, self) {
                Ok(outcome) => self.display(&viewer, &outcome.menu, service),
                Err(err) => self.messages.push((viewer, err.to_string())),
            }
            queue.extend(std::mem::take(&mut self.pending_opens));
        }

        if let Some(viewer) = self.pending_close.take() {
            self.server
                .with_player(SdkPlayerId::new(viewer.id), &mut |player| {
                    player.close_inventory();
                });
            service.record_close(&viewer);
        }

        if let Some(viewer) = self.pending_refresh.take()
            && let Some(name) = service.open_menu_name(&viewer)
            && let Ok(outcome) = engine.open(&viewer, &name, self)
        {
            self.display(&viewer, &outcome.menu, service);
        }
    }

    fn flush_messages(&mut self) {
        for (viewer, text) in std::mem::take(&mut self.messages) {
            let component = to_sdk_component(&text);
            self.server
                .with_player(SdkPlayerId::new(viewer.id), &mut |player| {
                    player.send_component(&component);
                });
        }
    }
}

impl MenuHost for SdkMenuHost<'_> {
    fn message(&mut self, viewer: &PlayerRef, text: &str) {
        self.messages.push((viewer.clone(), text.to_owned()));
    }

    fn player_command(&mut self, _viewer: &PlayerRef, command: &str) {
        self.server.logger().warn(
            MenusPlugin::NAME,
            &format!("menu action command '{command}' skipped: the SDK surface has no dispatcher"),
        );
    }

    fn console_command(&mut self, command: &str) {
        self.server.logger().warn(
            MenusPlugin::NAME,
            &format!("menu console command '{command}' skipped: the SDK surface has no dispatcher"),
        );
    }

    fn open_menu(&mut self, viewer: &PlayerRef, menu: &str) -> Result<(), String> {
        if self.pending_opens.len() >= MAX_NESTED_OPENS {
            return Err("nested menu opens exceeded the safety limit".to_owned());
        }
        self.pending_opens
            .push_back((viewer.clone(), menu.to_owned()));
        Ok(())
    }

    fn close_menu(&mut self, viewer: &PlayerRef) {
        self.pending_close = Some(viewer.clone());
    }

    fn play_sound(&mut self, viewer: &PlayerRef, sound: &str, volume: f32, pitch: f32) {
        let Ok(key) = NamespacedKey::parse(sound) else {
            return;
        };
        let Ok(sound) = Sound::new(key, SoundCategory::Players, volume, pitch) else {
            return;
        };
        self.server
            .feedback_mut()
            .play_sound(SdkPlayerId::new(viewer.id), &sound);
    }

    fn refresh_menu(&mut self, viewer: &PlayerRef) {
        self.pending_refresh = Some(viewer.clone());
    }
}

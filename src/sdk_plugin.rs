//! `sunrise-plugin-sdk v8.1.2` host binding for the chest-GUI menus engine.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sunrise_plugin_sdk::actor::{CommandActor, MessageSink};
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::{Cancellable, EventPriority};
use sunrise_plugin_sdk::events::{InventoryClickEvent, InventoryCloseEvent};
use sunrise_plugin_sdk::feedback::{Sound, SoundCategory};
use sunrise_plugin_sdk::folia::{FoliaOwner, FoliaTaskId};
use sunrise_plugin_sdk::identity::PlayerId as SdkPlayerId;
use sunrise_plugin_sdk::inventory::{ClickType, InventorySection};
use sunrise_plugin_sdk::inventory_tx::{
    InventoryRef, InventorySlot, InventoryTx, InventoryTxOwner,
};
use sunrise_plugin_sdk::lifecycle::PluginLogger;
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::pdc::NamespacedKey;
use sunrise_plugin_sdk::plugin::{ApiVersion, CommandResult, PluginMeta};
use sunrise_plugin_sdk::server::ServerContext;

use crate::bridge::{PermissionProvider, PlaceholderProvider};
use crate::{
    ActionSpec, ClickKind, MenuDefinition, MenuEngine, MenuError, MenuHost, PlayerRef,
    RenderedMenu, Sender, to_sdk_component, to_sdk_inventory,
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

/// Fail-closed engine default; SDK handlers check permissions against the live server.
#[derive(Debug, Default)]
struct DenyAllPermissions;

impl PermissionProvider for DenyAllPermissions {
    fn has(&self, _player: &PlayerRef, _node: &str) -> bool {
        false
    }
}

#[derive(Debug, Default)]
struct SnapshotPermissions {
    granted: BTreeMap<String, bool>,
}

impl PermissionProvider for SnapshotPermissions {
    fn has(&self, _player: &PlayerRef, node: &str) -> bool {
        self.granted.get(node).copied().unwrap_or(false)
    }
}

fn snapshot_permissions(
    engine: &MenuEngine,
    server: &dyn ServerContext,
    viewer: &PlayerRef,
) -> SnapshotPermissions {
    let nodes = engine.permission_nodes(viewer);
    let provider = server.permissions();
    let player = SdkPlayerId::new(viewer.id);
    SnapshotPermissions {
        granted: nodes
            .into_iter()
            .map(|node| {
                let allowed = provider.has_permission(player, &node);
                (node, allowed)
            })
            .collect(),
    }
}

#[derive(Debug, Default)]
struct MenusCounters {
    opens: AtomicU64,
    clicks: AtomicU64,
    closes: AtomicU64,
}

/// Outcome of a data-directory scan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReloadReport {
    pub loaded: usize,
    pub failed: usize,
}

/// Shared menus core exposed to other plugins through the service registry.
#[derive(Clone)]
pub struct MenusService {
    engine: Arc<Mutex<MenuEngine>>,
    open_menus: Arc<Mutex<BTreeMap<u128, String>>>,
    counters: Arc<MenusCounters>,
    data_dir: Arc<Mutex<Option<PathBuf>>>,
    file_menus: Arc<Mutex<BTreeSet<String>>>,
    closing_via_action: Arc<AtomicBool>,
    tx_owner: Arc<Mutex<Option<InventoryTxOwner>>>,
    server_permissions: bool,
    folia_owner: Arc<Mutex<Option<FoliaOwner>>>,
    scheduled_tasks: Arc<Mutex<Vec<FoliaTaskId>>>,
}

impl MenusService {
    pub fn new(engine: MenuEngine) -> Self {
        Self {
            engine: Arc::new(Mutex::new(engine)),
            open_menus: Arc::new(Mutex::new(BTreeMap::new())),
            counters: Arc::new(MenusCounters::default()),
            data_dir: Arc::new(Mutex::new(None)),
            file_menus: Arc::new(Mutex::new(BTreeSet::new())),
            closing_via_action: Arc::new(AtomicBool::new(false)),
            tx_owner: Arc::new(Mutex::new(None)),
            server_permissions: false,
            folia_owner: Arc::new(Mutex::new(None)),
            scheduled_tasks: Arc::new(Mutex::new(Vec::new())),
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

    fn data_dir(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.data_dir.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn file_menus(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.file_menus
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Remember where menu files are discovered; called once by the plugin on enable.
    pub fn set_data_dir(&self, dir: PathBuf) {
        *self.data_dir() = Some(dir);
    }

    /// Load menu files from the remembered data directory, replacing previously loaded files.
    pub fn reload(&self, logger: &dyn PluginLogger) -> ReloadReport {
        let Some(dir) = self.data_dir().clone() else {
            return ReloadReport::default();
        };
        self.load_dir(&dir, logger, true)
    }

    fn load_dir(&self, dir: &Path, logger: &dyn PluginLogger, replace: bool) -> ReloadReport {
        let mut report = ReloadReport::default();
        let files = menu_files(dir);
        let mut engine = self.engine();
        let mut file_menus = self.file_menus();

        if replace {
            for name in std::mem::take(&mut *file_menus) {
                engine.remove(&name);
            }
        }

        for path in files {
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.is_empty() {
                warn_file(logger, &path, "file name has no menu stem");
                report.failed += 1;
                continue;
            }
            let source = match std::fs::read_to_string(&path) {
                Ok(source) => source,
                Err(error) => {
                    warn_file(logger, &path, &error.to_string());
                    report.failed += 1;
                    continue;
                }
            };
            match engine.register_toml(&name, &source) {
                Ok(()) => {
                    file_menus.insert(name);
                    report.loaded += 1;
                }
                Err(error) => {
                    warn_file(logger, &path, &error.to_string());
                    report.failed += 1;
                }
            }
        }

        report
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

    fn begin_action_close(&self) {
        self.closing_via_action.store(true, Ordering::SeqCst);
    }

    fn end_action_close(&self) {
        self.closing_via_action.store(false, Ordering::SeqCst);
    }

    fn is_action_close(&self) -> bool {
        self.closing_via_action.load(Ordering::SeqCst)
    }

    fn inventory_tx_owner(&self) -> MutexGuard<'_, Option<InventoryTxOwner>> {
        self.tx_owner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_inventory_tx_owner(&self, owner: Option<InventoryTxOwner>) {
        *self.inventory_tx_owner() = owner;
    }

    fn uses_server_permissions(&self) -> bool {
        self.server_permissions
    }

    fn folia_owner(&self) -> MutexGuard<'_, Option<FoliaOwner>> {
        self.folia_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn scheduled_tasks(&self) -> MutexGuard<'_, Vec<FoliaTaskId>> {
        self.scheduled_tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn menu_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_toml(dir, &mut files);
    collect_toml(&dir.join("menus"), &mut files);
    files.sort();
    files.dedup();
    files
}

fn collect_toml(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
        {
            out.push(path);
        }
    }
}

fn warn_file(logger: &dyn PluginLogger, path: &Path, reason: &str) {
    logger.warn(
        MenusPlugin::NAME,
        &format!("skipping menu file {}: {reason}", path.display()),
    );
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

    /// Menus engine with viewer-name placeholders, server-side permission checks and no economy.
    pub fn new() -> Self {
        Self::from_engine(
            MenuEngine::new(
                Arc::new(ViewerNamePlaceholders),
                Arc::new(DenyAllPermissions),
                None,
            ),
            true,
        )
    }

    /// Menus engine owned by the caller, so the host decides placeholders, permissions and economy.
    pub fn with_engine(engine: MenuEngine) -> Self {
        Self::from_engine(engine, false)
    }

    fn from_engine(engine: MenuEngine, server_permissions: bool) -> Self {
        let mut meta = PluginMeta::new(Self::NAME, env!("CARGO_PKG_VERSION"))
            .with_api_version(ApiVersion::new(8, 0));
        meta.soft_depends
            .push(Self::PAPI_SOFT_DEPENDENCY.to_owned());
        let mut service = MenusService::new(engine);
        service.server_permissions = server_permissions;
        Self { meta, service }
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
        *self.service.folia_owner() = Some(ctx.folia_owner());
        self.service.scheduled_tasks().clear();
        let owner = ctx.inventory_tx_owner();
        let has_tx_host = ctx.server().inventory_tx_host().is_some();
        self.service
            .set_inventory_tx_owner(has_tx_host.then_some(owner));
        let data_dir = ctx.data_dir();
        self.service.set_data_dir(data_dir.clone());
        self.service.load_dir(&data_dir, ctx.logger(), false);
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
            handle_close(&close_service, event, server);
        });

        Ok(())
    }

    fn on_disable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        let owner = self.service.folia_owner().take();
        let tasks = std::mem::take(&mut *self.service.scheduled_tasks());
        if let Some(owner) = owner {
            let scheduler = ctx.server().global_scheduler_mut();
            for id in tasks {
                let _ = scheduler.cancel(&owner, id);
            }
        }
        self.service.set_inventory_tx_owner(None);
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
    if is_dm_reload(&line) {
        return reload_menus(service, &sender, server, sink);
    }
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

fn is_dm_reload(line: &str) -> bool {
    let mut parts = line.trim().trim_start_matches('/').split_whitespace();
    matches!(parts.next(), Some(command) if command.eq_ignore_ascii_case("dm"))
        && matches!(parts.next(), Some(subcommand) if subcommand.eq_ignore_ascii_case("reload"))
}

fn reload_menus(
    service: &MenusService,
    sender: &Sender,
    server: &mut dyn ServerContext,
    sink: &mut dyn MessageSink,
) -> CommandResult {
    let allowed = {
        let engine = service.engine();
        if service.uses_server_permissions() {
            let viewer = sender
                .player()
                .cloned()
                .unwrap_or_else(|| PlayerRef::new(0, "Console"));
            let snapshot = snapshot_permissions(&engine, server, &viewer);
            engine.allowed_with_permissions(sender, crate::engine::RELOAD_PERMISSION, &snapshot)
        } else {
            engine.allowed(sender, crate::engine::RELOAD_PERMISSION)
        }
    };
    if !allowed {
        sink.send_message(crate::command::NO_PERMISSION);
        return CommandResult::Ok(None);
    }
    let report = service.reload(server.logger());
    let message = format!(
        "Reloaded {} menu(s) ({} failed).",
        report.loaded, report.failed
    );
    sink.send_message(&message);
    CommandResult::Ok(None)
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
    let viewer = sender
        .player()
        .cloned()
        .unwrap_or_else(|| PlayerRef::new(0, "Console"));
    let engine = service.engine();
    let snapshot;
    let permissions: &dyn PermissionProvider = if service.uses_server_permissions() {
        snapshot = snapshot_permissions(&engine, server, &viewer);
        &snapshot
    } else {
        engine.permissions()
    };
    let mut adapter = SdkMenuHost::new(server, service);
    let reply = {
        let reply = engine.dispatch_with_permissions(sender, line, &mut adapter, permissions)?;
        if let (Some(menu), Some(viewer)) = (reply.opened.as_ref(), sender.player()) {
            adapter.display(viewer, menu, service);
        }
        adapter.flush(&engine, service, permissions);
        reply
    };
    let mut messages = Vec::new();
    if !reply.messages.is_empty() {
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
        ClickType::Middle => Some(ClickKind::Middle),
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

    let engine = service.engine();
    let snapshot;
    let permissions: &dyn PermissionProvider = if service.uses_server_permissions() {
        snapshot = snapshot_permissions(&engine, server, &viewer);
        &snapshot
    } else {
        engine.permissions()
    };
    let mut tx = begin_click_tx(service, server, event.player, slot);
    let mut adapter = SdkMenuHost::new(server, service);
    let outcome =
        engine.click_with_permissions(&viewer, &menu, slot, click, &mut adapter, permissions);
    let tx_outcome = match &outcome {
        Ok(_) => match tx.take() {
            Some(mut transaction) => {
                let result = transaction.commit();
                if result.is_err() {
                    transaction.abort();
                }
                result
            }
            None => Ok(()),
        },
        Err(_) => {
            if let Some(mut transaction) = tx.take() {
                transaction.abort();
            }
            Ok(())
        }
    };
    match outcome {
        Ok(_) => adapter.flush(&engine, service, permissions),
        Err(err) => adapter.messages.push((viewer.clone(), err.to_string())),
    }
    drop(engine);
    adapter.flush_messages();
    drop(adapter);
    if let Err(error) = tx_outcome {
        server.logger().warn(
            MenusPlugin::NAME,
            &format!("menu click transaction rolled back: {error}"),
        );
    }
    service.record_click();
}

fn begin_click_tx(
    service: &MenusService,
    server: &mut dyn ServerContext,
    player: SdkPlayerId,
    slot: usize,
) -> Option<Box<dyn InventoryTx>> {
    let owner = service.inventory_tx_owner().clone()?;
    let slot = u16::try_from(slot).ok()?;
    let transaction = {
        let host = server.inventory_tx_host()?;
        host.begin_transaction(&owner)
    };
    let mut transaction = match transaction {
        Ok(transaction) => transaction,
        Err(error) => {
            server.logger().warn(
                MenusPlugin::NAME,
                &format!("menu click transaction refused: {error}"),
            );
            return None;
        }
    };
    let slots = [InventorySlot::new(InventoryRef::Player(player), slot)];
    if let Err(error) = transaction.reserve(&slots) {
        transaction.abort();
        server.logger().warn(
            MenusPlugin::NAME,
            &format!("menu click transaction could not reserve slots: {error}"),
        );
        return None;
    }
    Some(transaction)
}

fn handle_close(
    service: &MenusService,
    event: &mut InventoryCloseEvent,
    server: &mut dyn ServerContext,
) {
    let viewer = player_ref_for(server, event.player);
    let menu = service.open_menu_name(&viewer);
    service.record_close(&viewer);
    if service.is_action_close() {
        return;
    }
    let Some(menu) = menu else {
        return;
    };

    let engine = service.engine();
    let snapshot;
    let permissions: &dyn PermissionProvider = if service.uses_server_permissions() {
        snapshot = snapshot_permissions(&engine, server, &viewer);
        &snapshot
    } else {
        engine.permissions()
    };
    let mut adapter = SdkMenuHost::new(server, service);
    match engine.close(&viewer, &menu, &mut adapter) {
        Ok(_) => adapter.flush(&engine, service, permissions),
        Err(err) => adapter.messages.push((viewer.clone(), err.to_string())),
    }
    drop(engine);
    adapter.flush_messages();
}

struct SdkMenuHost<'a> {
    server: &'a mut dyn ServerContext,
    service: &'a MenusService,
    messages: Vec<(PlayerRef, String)>,
    pending_opens: VecDeque<(PlayerRef, String)>,
    pending_close: Option<PlayerRef>,
    pending_refresh: Option<PlayerRef>,
}

impl<'a> SdkMenuHost<'a> {
    fn new(server: &'a mut dyn ServerContext, service: &'a MenusService) -> Self {
        Self {
            server,
            service,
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

    fn flush(
        &mut self,
        engine: &MenuEngine,
        service: &MenusService,
        permissions: &dyn PermissionProvider,
    ) {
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
            match engine.open_with_permissions(&viewer, &name, self, permissions) {
                Ok(outcome) => self.display(&viewer, &outcome.menu, service),
                Err(err) => self.messages.push((viewer, err.to_string())),
            }
            queue.extend(std::mem::take(&mut self.pending_opens));
        }

        if let Some(viewer) = self.pending_close.take() {
            service.begin_action_close();
            self.server
                .with_player(SdkPlayerId::new(viewer.id), &mut |player| {
                    player.close_inventory();
                });
            service.end_action_close();
            service.record_close(&viewer);
        }

        if let Some(viewer) = self.pending_refresh.take()
            && let Some(name) = service.open_menu_name(&viewer)
            && let Ok(outcome) = engine.open_with_permissions(&viewer, &name, self, permissions)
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

    fn schedule_delayed(&mut self, viewer: &PlayerRef, delay_ticks: u64, action: &ActionSpec) {
        let owner = self.service.folia_owner().clone();
        let Some(owner) = owner else {
            self.server.logger().warn(
                MenusPlugin::NAME,
                &format!(
                    "delayed action '{}' (+{delay_ticks} ticks) skipped: plugin is not enabled",
                    action.kind.identifier()
                ),
            );
            return;
        };
        let service = self.service.clone();
        let viewer = viewer.clone();
        let action = action.clone();
        let identifier = action.kind.identifier();
        let task = Box::new(move |server: &mut dyn ServerContext| {
            run_delayed_action(&service, &viewer, &action, server);
        });
        let result = self
            .server
            .global_scheduler_mut()
            .run_delayed(&owner, delay_ticks, task);
        match result {
            Ok(id) => self.service.scheduled_tasks().push(id),
            Err(error) => self.server.logger().warn(
                MenusPlugin::NAME,
                &format!(
                    "delayed action '{identifier}' (+{delay_ticks} ticks) could not be scheduled: {error}"
                ),
            ),
        }
    }
}

fn run_delayed_action(
    service: &MenusService,
    viewer: &PlayerRef,
    action: &ActionSpec,
    server: &mut dyn ServerContext,
) {
    let engine = service.engine();
    let snapshot;
    let permissions: &dyn PermissionProvider = if service.uses_server_permissions() {
        snapshot = snapshot_permissions(&engine, server, viewer);
        &snapshot
    } else {
        engine.permissions()
    };
    let mut adapter = SdkMenuHost::new(server, service);
    if let Err(error) = engine.execute_action(action, viewer, &mut adapter) {
        adapter.messages.push((viewer.clone(), error.to_string()));
    }
    adapter.flush(&engine, service, permissions);
    drop(engine);
    adapter.flush_messages();
}

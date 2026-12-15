use std::path::Path;
use std::sync::Arc;

use sunrise_plugin_sdk::admin::{BanList, OperatorList, Whitelist};
use sunrise_plugin_sdk::capabilities::BatchHost;
use sunrise_plugin_sdk::command::{
    CommandDispatcher, CommandHandler, CommandOwner, CommandSpec, TabCompleter,
};
use sunrise_plugin_sdk::component::Component;
use sunrise_plugin_sdk::config::ConfigStore;
use sunrise_plugin_sdk::entity::EntityId;
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::EventBus;
use sunrise_plugin_sdk::feedback::FeedbackSink;
use sunrise_plugin_sdk::folia::{
    AsyncScheduler, EntityScheduler, FoliaHost, FoliaSchedulerHandle, GlobalRegionScheduler,
    RegionScheduler,
};
use sunrise_plugin_sdk::identity::{PlayerId, PlayerRef as SdkPlayerRef, WorldId};
use sunrise_plugin_sdk::lifecycle::PluginLogger;
use sunrise_plugin_sdk::manager::{PluginManager, PluginState};
use sunrise_plugin_sdk::player::{OfflinePlayer, Player};
use sunrise_plugin_sdk::plugin::ServiceRegistry;
use sunrise_plugin_sdk::prelude::{LiveServerHost, Location, MockPlayer};
use sunrise_plugin_sdk::recipe::RecipeRegistry;
use sunrise_plugin_sdk::scoreboard::Scoreboard;
use sunrise_plugin_sdk::server::{CommandHost, DynScheduler, PluginHost, ServerContext, TickPhase};
use sunrise_plugin_sdk::world::{ContainerWorld, World};

use sunrise_plugin_sdk::permission::PermissionProvider as SdkPermissionProvider;
use sunrise_menus::sdk_plugin::{MenusPlugin, MenusService};
use sunrise_menus::{
    MenuEngine, PermissionProvider as MenuPermissionProvider,
    PlaceholderProvider as MenuPlaceholderProvider, PlayerRef as MenuPlayerRef,
};
use sunrise_plugin_sdk::actor::{CommandActor, VecMessageSink};
use sunrise_plugin_sdk::event::dispatch_event;
use sunrise_plugin_sdk::events::{InventoryClickEvent, InventoryCloseEvent};
use sunrise_plugin_sdk::identity::InventoryId;
use sunrise_plugin_sdk::inventory::{ClickType, InventoryAction, InventoryKind, InventorySection};
use sunrise_plugin_sdk::inventory_tx::{
    InventoryRef, InventorySlot, InventoryTxEngine, InventoryTxHost,
};
use sunrise_plugin_sdk::plugin::CommandResult;

struct TestHost {
    inner: LiveServerHost,
    inventory_tx: InventoryTxEngine,
    tx_enabled: bool,
}

impl TestHost {
    fn new() -> Self {
        Self::with_tx_host(true)
    }

    fn with_tx_host(tx_enabled: bool) -> Self {
        Self {
            inner: LiveServerHost::new(),
            inventory_tx: InventoryTxEngine::new(),
            tx_enabled,
        }
    }

    fn inner(&self) -> &LiveServerHost {
        &self.inner
    }

    fn inner_mut(&mut self) -> &mut LiveServerHost {
        &mut self.inner
    }

    fn tx(&self) -> &InventoryTxEngine {
        &self.inventory_tx
    }

    fn tx_mut(&mut self) -> &mut InventoryTxEngine {
        &mut self.inventory_tx
    }
}

impl ServerContext for TestHost {
    fn with_world(&mut self, id: &WorldId, f: &mut dyn FnMut(&mut dyn World)) -> bool {
        ServerContext::with_world(&mut self.inner, id, f)
    }

    fn with_container_world(
        &mut self,
        id: &WorldId,
        f: &mut dyn FnMut(&mut dyn ContainerWorld),
    ) -> bool {
        ServerContext::with_container_world(&mut self.inner, id, f)
    }

    fn batch_host(&mut self) -> Option<&mut dyn BatchHost> {
        None
    }

    fn chunk_world_host(
        &mut self,
    ) -> Option<&mut dyn sunrise_plugin_sdk::chunk_world::ChunkWorldHost> {
        ServerContext::chunk_world_host(&mut self.inner)
    }

    fn display_host(&mut self) -> Option<&mut dyn sunrise_plugin_sdk::display::DisplayHost> {
        None
    }

    fn inventory_tx_host(
        &mut self,
    ) -> Option<&mut dyn InventoryTxHost> {
        self.tx_enabled
            .then_some(&mut self.inventory_tx as &mut dyn InventoryTxHost)
    }

    fn network_host(&mut self) -> Option<&mut dyn sunrise_plugin_sdk::network::NetworkHost> {
        None
    }

    fn custom_entity_host(
        &mut self,
    ) -> Option<&mut dyn sunrise_plugin_sdk::custom_entity::CustomEntityHost> {
        None
    }

    fn effect_host(&mut self) -> Option<&mut dyn sunrise_plugin_sdk::effect::EffectHost> {
        None
    }

    fn hologram_host(
        &mut self,
    ) -> Option<&mut dyn sunrise_plugin_sdk::hologram::HologramHost> {
        None
    }

    fn player_by_entity(&self, id: EntityId) -> Option<PlayerId> {
        ServerContext::player_by_entity(&self.inner, id)
    }

    fn is_primary_thread(&self) -> bool {
        true
    }

    fn tick_phase(&self) -> TickPhase {
        TickPhase::Idle
    }

    fn world_ids(&self) -> Vec<WorldId> {
        ServerContext::world_ids(&self.inner)
    }

    fn online_players(&self) -> Vec<SdkPlayerRef> {
        ServerContext::online_players(&self.inner)
    }

    fn with_player(&mut self, id: PlayerId, f: &mut dyn FnMut(&mut dyn Player)) -> bool {
        ServerContext::with_player(&mut self.inner, id, f)
    }

    fn player_by_name(&self, name: &str) -> Option<PlayerId> {
        ServerContext::player_by_name(&self.inner, name)
    }

    fn online_player_ids(&self) -> Vec<PlayerId> {
        ServerContext::online_player_ids(&self.inner)
    }

    fn offline_player(&self, id: PlayerId) -> Option<&dyn OfflinePlayer> {
        ServerContext::offline_player(&self.inner, id)
    }

    fn offline_player_by_name(&self, name: &str) -> Option<&dyn OfflinePlayer> {
        ServerContext::offline_player_by_name(&self.inner, name)
    }

    fn broadcast(&mut self, msg: &Component) {
        ServerContext::broadcast(&mut self.inner, msg);
    }

    fn send_plugin_message(
        &mut self,
        player: PlayerId,
        channel: &str,
        data: &[u8],
    ) -> SdkResult<()> {
        ServerContext::send_plugin_message(&mut self.inner, player, channel, data)
    }

    fn feedback_mut(&mut self) -> &mut dyn FeedbackSink {
        ServerContext::feedback_mut(&mut self.inner)
    }

    fn permissions(&self) -> &dyn SdkPermissionProvider {
        ServerContext::permissions(&self.inner)
    }

    fn permissions_mut(&mut self) -> &mut dyn SdkPermissionProvider {
        ServerContext::permissions_mut(&mut self.inner)
    }

    fn config(&self) -> &dyn ConfigStore {
        ServerContext::config(&self.inner)
    }

    fn logger(&self) -> &dyn PluginLogger {
        ServerContext::logger(&self.inner)
    }

    fn data_dir(&self) -> &Path {
        ServerContext::data_dir(&self.inner)
    }

    fn folia_handle(&self) -> FoliaSchedulerHandle {
        ServerContext::folia_handle(&self.inner)
    }

    fn scheduler_mut(&mut self) -> &mut dyn DynScheduler {
        ServerContext::scheduler_mut(&mut self.inner)
    }

    fn services(&self) -> &ServiceRegistry {
        ServerContext::services(&self.inner)
    }

    fn services_mut(&mut self) -> &mut ServiceRegistry {
        ServerContext::services_mut(&mut self.inner)
    }

    fn scoreboard(&self) -> &Scoreboard {
        ServerContext::scoreboard(&self.inner)
    }

    fn scoreboard_mut(&mut self) -> &mut Scoreboard {
        ServerContext::scoreboard_mut(&mut self.inner)
    }

    fn ban_list_mut(&mut self) -> &mut BanList {
        ServerContext::ban_list_mut(&mut self.inner)
    }

    fn whitelist_mut(&mut self) -> &mut Whitelist {
        ServerContext::whitelist_mut(&mut self.inner)
    }

    fn operators_mut(&mut self) -> &mut OperatorList {
        ServerContext::operators_mut(&mut self.inner)
    }

    fn register_command(
        &mut self,
        owner: CommandOwner<'_>,
        spec: CommandSpec,
        handler: CommandHandler,
    ) -> SdkResult<()> {
        ServerContext::register_command(&mut self.inner, owner, spec, handler)
    }

    fn register_command_with_completer(
        &mut self,
        owner: CommandOwner<'_>,
        spec: CommandSpec,
        handler: CommandHandler,
        completer: TabCompleter,
    ) -> SdkResult<()> {
        ServerContext::register_command_with_completer(
            &mut self.inner,
            owner,
            spec,
            handler,
            completer,
        )
    }

    fn recipes_mut(&mut self) -> &mut RecipeRegistry {
        ServerContext::recipes_mut(&mut self.inner)
    }

    fn event_bus(&self) -> &EventBus {
        ServerContext::event_bus(&self.inner)
    }

    fn event_bus_mut(&mut self) -> &mut EventBus {
        ServerContext::event_bus_mut(&mut self.inner)
    }

    fn global_scheduler_mut(&mut self) -> &mut dyn GlobalRegionScheduler {
        ServerContext::global_scheduler_mut(&mut self.inner)
    }

    fn region_scheduler_mut(&mut self) -> &mut dyn RegionScheduler {
        ServerContext::region_scheduler_mut(&mut self.inner)
    }

    fn entity_scheduler_mut(&mut self) -> &mut dyn EntityScheduler {
        ServerContext::entity_scheduler_mut(&mut self.inner)
    }

    fn async_scheduler_mut(&mut self) -> &mut dyn AsyncScheduler {
        ServerContext::async_scheduler_mut(&mut self.inner)
    }

    fn dispatch_depth(&self) -> usize {
        ServerContext::dispatch_depth(&self.inner)
    }

    fn enter_dispatch(&mut self) -> SdkResult<()> {
        ServerContext::enter_dispatch(&mut self.inner)
    }

    fn exit_dispatch(&mut self) {
        ServerContext::exit_dispatch(&mut self.inner);
    }
}

impl CommandHost for TestHost {
    fn commands_mut(&mut self) -> &mut CommandDispatcher {
        CommandHost::commands_mut(&mut self.inner)
    }
}

impl FoliaHost for TestHost {
    fn cancel_plugin(&mut self, plugin: &str) -> usize {
        FoliaHost::cancel_plugin(&mut self.inner, plugin)
    }
}

impl PluginHost for TestHost {
    fn cancel_plugin_tasks(&mut self, name: &str) -> usize {
        PluginHost::cancel_plugin_tasks(&mut self.inner, name)
    }

    fn revoke_plugin_generations(&mut self, name: &str) {
        PluginHost::revoke_plugin_generations(&mut self.inner, name);
    }
}


const MENU: &str = r#"
menu_title = "Shop"
size = 9

[items.button]
material = "STONE"
slot = 0
left_click_commands = ["[message] bought"]
"#;

struct ViewerNames;

impl MenuPlaceholderProvider for ViewerNames {
    fn resolve(&self, viewer: &MenuPlayerRef, input: &str) -> String {
        input.replace("%player_name%", &viewer.name)
    }
}

struct PermitAll;

impl MenuPermissionProvider for PermitAll {
    fn has(&self, _player: &MenuPlayerRef, _node: &str) -> bool {
        true
    }
}

fn dispatch(
    host: &mut TestHost,
    actor: &CommandActor,
    line: &str,
) -> (SdkResult<CommandResult>, Vec<String>) {
    let dispatcher = std::mem::take(host.commands_mut());
    let mut sink = VecMessageSink::new();
    let result = dispatcher.dispatch(actor, host, line, &mut sink);
    *host.commands_mut() = dispatcher;
    (result, sink.messages().to_vec())
}

fn enable_menus(host: &mut TestHost) -> SdkResult<(PluginManager, MenusService)> {
    let engine = MenuEngine::new(Arc::new(ViewerNames), Arc::new(PermitAll), None);
    let plugin = MenusPlugin::with_engine(engine);
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    assert_eq!(manager.enable_all(host)?, vec![MenusPlugin::NAME]);
    service
        .register_toml("shop", MENU)
        .expect("register shop menu");
    Ok((manager, service))
}

fn click_slot_zero(host: &mut TestHost, player: PlayerId) -> SdkResult<InventoryClickEvent> {
    let mut click = InventoryClickEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
        title: None,
        clicked_section: Some(InventorySection::Top),
        slot: 0,
        raw_slot: 0,
        click: ClickType::Left,
        action: InventoryAction::PickupOne,
        current_item: None,
        cursor: None,
        hotbar_button: None,
        cancelled: false,
    };
    host.tx_mut().begin_click_event(
        player,
        &[InventorySlot::new(InventoryRef::Player(player), 0)],
    );
    dispatch_event(host, &mut click)?;
    Ok(click)
}

#[test]
fn plugin_adopts_inventory_tx_host_and_cleans_up_on_reload_and_disable() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00;
    let player = PlayerId::new(raw);
    let viewer = MenuPlayerRef::new(raw, "Steve");
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = TestHost::new();
    host.inner_mut()
        .server_mut()
        .add_player(MockPlayer::new(player, "Steve", spawn.clone()));
    let (mut manager, service) = enable_menus(&mut host)?;
    let actor = CommandActor::player(SdkPlayerRef::new(player, "Steve"), Some(spawn));

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert!(service.is_open(&viewer));

    let click = click_slot_zero(&mut host, player)?;
    assert!(click.cancelled);
    assert_eq!(service.click_count(), 1);
    assert!(
        host.tx_mut().take_click_suppressed(),
        "a committed menu transaction must suppress the vanilla click"
    );
    assert_eq!(host.tx().open_transaction_count(), 0);
    assert!(
        host.inner()
            .server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "bought")
    );

    manager.reload_plugin(MenusPlugin::NAME, &mut host)?;
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Enabled)
    );
    assert!(!service.is_open(&viewer));
    assert_eq!(host.tx().open_transaction_count(), 0);

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    let click = click_slot_zero(&mut host, player)?;
    assert!(click.cancelled);
    assert_eq!(service.click_count(), 2);
    assert!(
        host.tx_mut().take_click_suppressed(),
        "reloaded plugin must mint a fresh usable transaction owner"
    );
    assert_eq!(host.tx().open_transaction_count(), 0);

    manager.disable_all(&mut host)?;
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Disabled)
    );
    assert!(!service.is_open(&viewer));
    assert_eq!(host.tx().open_transaction_count(), 0);
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryClickEvent>(),
        0
    );
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryCloseEvent>(),
        0
    );
    Ok(())
}

#[test]
fn plugin_falls_back_when_inventory_tx_host_is_absent() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x2233_4455_6677_8899_aabb_ccdd_eeff_0011;
    let player = PlayerId::new(raw);
    let viewer = MenuPlayerRef::new(raw, "Alex");
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = TestHost::with_tx_host(false);
    host.inner_mut()
        .server_mut()
        .add_player(MockPlayer::new(player, "Alex", spawn.clone()));
    let (mut manager, service) = enable_menus(&mut host)?;
    let actor = CommandActor::player(SdkPlayerRef::new(player, "Alex"), Some(spawn));

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert!(service.is_open(&viewer));

    let click = click_slot_zero(&mut host, player)?;
    assert!(click.cancelled);
    assert_eq!(service.click_count(), 1);
    assert!(!host.tx_mut().take_click_suppressed());
    assert_eq!(host.tx().open_transaction_count(), 0);
    assert!(
        host.inner()
            .server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "bought")
    );

    manager.disable_all(&mut host)?;
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Disabled)
    );
    assert!(!service.is_open(&viewer));
    assert_eq!(host.tx().open_transaction_count(), 0);
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryClickEvent>(),
        0
    );
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryCloseEvent>(),
        0
    );
    Ok(())
}

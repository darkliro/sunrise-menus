//! End-to-end lifecycle test for `sunrise-menus` as an SDK v3.3.0 plugin.

use std::sync::Arc;

use sunrise_menus::sdk_plugin::{MenusPlugin, MenusService};
use sunrise_menus::{MenuEngine, PermissionProvider, PlaceholderProvider, PlayerRef};
use sunrise_plugin_sdk::actor::{CommandActor, VecMessageSink};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::dispatch_event;
use sunrise_plugin_sdk::events::{InventoryClickEvent, InventoryCloseEvent};
use sunrise_plugin_sdk::identity::{InventoryId, PlayerId, PlayerRef as SdkPlayerRef, WorldId};
use sunrise_plugin_sdk::inventory::{ClickType, InventoryAction, InventoryKind, InventorySection};
use sunrise_plugin_sdk::live_host::LiveServerHost;
use sunrise_plugin_sdk::manager::{PluginManager, PluginState};
use sunrise_plugin_sdk::player::MockPlayer;
use sunrise_plugin_sdk::plugin::CommandResult;
use sunrise_plugin_sdk::spatial::Location;

const MENU: &str = r#"
menu_title = "Shop"
size = 9
open_commands = ["[message] welcome %player_name%"]

[items.button]
material = "STONE"
slot = 0
left_click_commands = ["[message] bought"]
"#;

struct ViewerNames;

impl PlaceholderProvider for ViewerNames {
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String {
        input.replace("%player_name%", &viewer.name)
    }
}

struct PermitAll;

impl PermissionProvider for PermitAll {
    fn has(&self, _player: &PlayerRef, _node: &str) -> bool {
        true
    }
}

fn dispatch(
    host: &mut LiveServerHost,
    actor: &CommandActor,
    line: &str,
) -> (SdkResult<CommandResult>, Vec<String>) {
    let dispatcher = std::mem::take(host.commands_mut());
    let mut sink = VecMessageSink::new();
    let result = dispatcher.dispatch(actor, host, line, &mut sink);
    *host.commands_mut() = dispatcher;
    (result, sink.messages().to_vec())
}

#[test]
fn menus_plugin_boots_serves_commands_events_and_tears_down() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x1234_5678_9abc_def0_1234_5678_9abc_def0;
    let player = PlayerId::new(raw);
    let viewer = PlayerRef::new(raw, "Steve");
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = LiveServerHost::new();
    host.server_mut()
        .add_player(MockPlayer::new(player, "Steve", spawn.clone()));

    let engine = MenuEngine::new(Arc::new(ViewerNames), Arc::new(PermitAll), None);
    let plugin = MenusPlugin::with_engine(engine);
    let service = plugin.service();

    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    assert_eq!(manager.enable_all(&mut host)?, vec![MenusPlugin::NAME]);
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Enabled)
    );
    assert_eq!(host.commands().command_count(), 2);
    assert!(host.services().contains::<MenusService>());
    host.services().require::<MenusService>()?;

    service
        .register_toml("shop", MENU)
        .expect("register shop menu");
    assert_eq!(service.menu_names(), vec!["shop".to_owned()]);

    let actor = CommandActor::player(SdkPlayerRef::new(player, "Steve"), Some(spawn));

    let (result, messages) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert_eq!(messages, vec!["welcome Steve".to_owned()]);
    assert_eq!(service.open_menu_name(&viewer), Some("shop".to_owned()));
    assert!(service.is_open(&viewer));
    assert_eq!(service.open_count(), 1);

    let (result, messages) = dispatch(&mut host, &actor, "/dm list");
    assert!(
        matches!(result, Ok(CommandResult::Ok(Some(_)))),
        "{result:?}"
    );
    assert_eq!(messages, vec!["shop".to_owned()]);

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
    dispatch_event(&mut host, &mut click)?;
    assert!(click.cancelled);
    assert_eq!(service.click_count(), 1);

    let mut close = InventoryCloseEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
    };
    dispatch_event(&mut host, &mut close)?;
    assert_eq!(service.close_count(), 1);
    assert!(service.open_menu_name(&viewer).is_none());

    manager.disable_all(&mut host)?;
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Disabled)
    );
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryClickEvent>(),
        0
    );
    assert_eq!(
        host.event_bus().listener_count_for::<InventoryCloseEvent>(),
        0
    );
    assert!(!host.services().contains::<MenusService>());
    assert!(host.folia().folia_handle().is_empty());
    Ok(())
}

//! End-to-end lifecycle test for `sunrise-menus` as an SDK v3.3.0 plugin.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sunrise_menus::sdk_plugin::{MenusPlugin, MenusService};
use sunrise_menus::{MenuEngine, PermissionProvider, PlaceholderProvider, PlayerRef};
use sunrise_plugin_sdk::actor::{CommandActor, VecMessageSink};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::{dispatch_event, dispatch_event_observe};
use sunrise_plugin_sdk::events::{InventoryClickEvent, InventoryCloseEvent};
use sunrise_plugin_sdk::identity::{InventoryId, PlayerId, PlayerRef as SdkPlayerRef, WorldId};
use sunrise_plugin_sdk::inventory::{ClickType, InventoryAction, InventoryKind, InventorySection};
use sunrise_plugin_sdk::lifecycle::LogLevel;
use sunrise_plugin_sdk::live_host::LiveServerHost;
use sunrise_plugin_sdk::manager::{PluginManager, PluginState};
use sunrise_plugin_sdk::player::MockPlayer;
use sunrise_plugin_sdk::plugin::CommandResult;
use sunrise_plugin_sdk::spatial::Location;

const MENU: &str = r#"
menu_title = ["Shop", "Shop Two"]
size = 9
open_commands = ["[message] welcome %player_name%"]
close_commands = ["[message] bye %player_name%"]

[items.button]
material = "STONE"
slot = 0
left_click_commands = ["[message] bought"]
middle_click_commands = ["[message] middle"]
enchantments = ["DURABILITY;2"]
hide_attributes = true
custom_model_data = 7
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
    assert!(
        host.server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "bought")
    );

    let mut middle = InventoryClickEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
        title: None,
        clicked_section: Some(InventorySection::Top),
        slot: 0,
        raw_slot: 0,
        click: ClickType::Middle,
        action: InventoryAction::PickupOne,
        current_item: None,
        cursor: None,
        hotbar_button: None,
        cancelled: false,
    };
    dispatch_event(&mut host, &mut middle)?;
    assert!(middle.cancelled);
    assert_eq!(service.click_count(), 2);
    assert!(
        host.server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "middle")
    );

    let mut close = InventoryCloseEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
    };
    dispatch_event_observe(&mut host, &mut close)?;
    assert_eq!(service.close_count(), 1);
    assert!(service.open_menu_name(&viewer).is_none());
    assert!(
        host.server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "bye Steve")
    );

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

fn temp_data_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sunrise-menus-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn write_menu(path: &Path, title: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create menu directory");
    }
    let source = format!(
        r#"
menu_title = "{title}"
size = 9

[items.button]
material = "STONE"
slot = 0
left_click_commands = ["[message] bought"]
"#
    );
    std::fs::write(path, source).expect("write menu file");
}

#[test]
fn menus_plugin_loads_data_dir_and_reloads() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x0f1e_2d3c_4b5a_6978_8796_a5b4_c3d2_e1f0;
    let player = PlayerId::new(raw);
    let viewer = PlayerRef::new(raw, "Alex");
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let root = temp_data_dir("data-dir");
    let plugin_dir = root.join(MenusPlugin::NAME);
    let shop_path = plugin_dir.join("menus").join("shop.toml");
    write_menu(&shop_path, "Shop");

    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(&root);
    host.server_mut()
        .add_player(MockPlayer::new(player, "Alex", spawn.clone()));

    let engine = MenuEngine::new(Arc::new(ViewerNames), Arc::new(PermitAll), None);
    let plugin = MenusPlugin::with_engine(engine);
    let service = plugin.service();

    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    manager.enable_all(&mut host)?;

    assert_eq!(service.menu_names(), vec!["shop".to_owned()]);
    assert_eq!(
        service.render(&viewer, "shop").expect("render shop").title,
        "Shop"
    );

    let actor = CommandActor::player(SdkPlayerRef::new(player, "Alex"), Some(spawn));
    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert_eq!(service.open_menu_name(&viewer), Some("shop".to_owned()));

    write_menu(&shop_path, "Renamed Shop");
    write_menu(&plugin_dir.join("menus").join("extra.toml"), "Extra");
    std::fs::write(plugin_dir.join("menus").join("broken.toml"), "not = [valid")
        .expect("write broken menu file");

    let (result, messages) = dispatch(&mut host, &actor, "/dm reload");
    assert!(matches!(result, Ok(CommandResult::Ok(None))), "{result:?}");
    assert_eq!(messages, vec!["Reloaded 2 menu(s) (1 failed).".to_owned()]);
    assert_eq!(
        service.menu_names(),
        vec!["extra".to_owned(), "shop".to_owned()]
    );
    assert_eq!(
        service.render(&viewer, "shop").expect("render shop").title,
        "Renamed Shop"
    );
    assert!(host.server().logger().entries().iter().any(|entry| {
        entry.level == LogLevel::Warn
            && entry.plugin == MenusPlugin::NAME
            && entry.message.contains("broken.toml")
    }));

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

    let _ = std::fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn middle_click_is_forwarded_by_the_plugin() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x0a1b_2c3d_4e5f_6071_8293_a4b5_c6d7_e8f9;
    let player = PlayerId::new(raw);
    let viewer = PlayerRef::new(raw, "Mia");
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = LiveServerHost::new();
    host.server_mut()
        .add_player(MockPlayer::new(player, "Mia", spawn.clone()));

    let engine = MenuEngine::new(Arc::new(ViewerNames), Arc::new(PermitAll), None);
    let plugin = MenusPlugin::with_engine(engine);
    let service = plugin.service();

    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    manager.enable_all(&mut host)?;
    service
        .register_toml("shop", MENU)
        .expect("register shop menu");

    let actor = CommandActor::player(SdkPlayerRef::new(player, "Mia"), Some(spawn));
    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert_eq!(service.open_menu_name(&viewer), Some("shop".to_owned()));

    let mut click = InventoryClickEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
        title: None,
        clicked_section: Some(InventorySection::Top),
        slot: 0,
        raw_slot: 0,
        click: ClickType::Middle,
        action: InventoryAction::PickupOne,
        current_item: None,
        cursor: None,
        hotbar_button: None,
        cancelled: false,
    };
    dispatch_event(&mut host, &mut click)?;
    assert!(click.cancelled);
    assert_eq!(service.click_count(), 1);
    assert!(
        host.server()
            .mock_player(player)
            .expect("mock player")
            .sent_components()
            .iter()
            .any(|component| component.to_plain_text() == "middle")
    );

    manager.disable_all(&mut host)?;
    Ok(())
}

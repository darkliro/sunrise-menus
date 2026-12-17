//! SDK v8.1.2 binding tests for live permissions and scheduled delayed actions.

use std::sync::Arc;

use sunrise_menus::sdk_plugin::{MenusPlugin, MenusService};
use sunrise_menus::{
    MenuEngine, PermissionProvider as MenuPermissionProvider,
    PlaceholderProvider as MenuPlaceholderProvider, PlayerRef,
};
use sunrise_plugin_sdk::actor::{CommandActor, VecMessageSink};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::event::dispatch_event;
use sunrise_plugin_sdk::events::InventoryClickEvent;
use sunrise_plugin_sdk::identity::{InventoryId, PlayerId, PlayerRef as SdkPlayerRef, WorldId};
use sunrise_plugin_sdk::inventory::{ClickType, InventoryAction, InventoryKind, InventorySection};
use sunrise_plugin_sdk::live_host::LiveServerHost;
use sunrise_plugin_sdk::manager::{PluginManager, PluginState};
use sunrise_plugin_sdk::permission::{MapPermissionProvider, Tristate};
use sunrise_plugin_sdk::player::MockPlayer;
use sunrise_plugin_sdk::plugin::CommandResult;
use sunrise_plugin_sdk::spatial::Location;

const SHOP: &str = r#"
menu_title = "Shop"
size = 9

[items.vip]
material = "DIAMOND"
slot = 4
left_click_commands = ["[message] vip bought"]

[items.vip.view_requirement]
[[items.vip.view_requirement.requirements]]
type = "has permission"
permission = "shop.vip"

[items.vip.left_click_requirement]
deny_commands = ["[message] no buy permission"]
[[items.vip.left_click_requirement.requirements]]
type = "has permission"
permission = "shop.buy"

[items.fallback]
material = "STONE"
slot = 0
"#;

const GATE: &str = r#"
menu_title = "VIP Gate"
size = 9

[open_requirement]
deny_commands = ["[message] open denied"]
[[open_requirement.requirements]]
type = "has permission"
permission = "shop.open"

[items.button]
material = "STONE"
slot = 0
"#;

const DELAYED: &str = r#"
menu_title = "Delayed"
size = 9

[items.button]
material = "STONE"
slot = 0
left_click_commands = ["[message] now", "[message] later %player_name% <delay=2>"]
"#;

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

fn click_slot(host: &mut LiveServerHost, player: PlayerId, slot: i32) -> SdkResult<()> {
    let mut click = InventoryClickEvent {
        player,
        inventory_id: InventoryId::default(),
        inventory_kind: InventoryKind::Chest(1),
        holder: None,
        title: None,
        clicked_section: Some(InventorySection::Top),
        slot,
        raw_slot: slot,
        click: ClickType::Left,
        action: InventoryAction::PickupOne,
        current_item: None,
        cursor: None,
        hotbar_button: None,
        cancelled: false,
    };
    dispatch_event(host, &mut click)?;
    assert!(click.cancelled);
    Ok(())
}

fn sent_texts(host: &LiveServerHost, player: PlayerId) -> Vec<String> {
    host.server()
        .mock_player(player)
        .expect("mock player")
        .sent_components()
        .iter()
        .map(|component| component.to_plain_text())
        .collect()
}

fn enable_new_plugin(host: &mut LiveServerHost) -> SdkResult<(PluginManager, MenusService)> {
    let plugin = MenusPlugin::new();
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    assert_eq!(
        manager.enable_all(host)?,
        vec![MenusPlugin::NAME.to_owned()]
    );
    Ok((manager, service))
}

#[test]
fn new_plugin_checks_server_permissions_for_commands_menus_and_clicks() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x3344_5566_7788_99aa_bbcc_ddee_ff00_1122;
    let player = PlayerId::new(raw);
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = LiveServerHost::new();
    host.server_mut()
        .add_player(MockPlayer::new(player, "Steve", spawn.clone()));
    host.server_mut()
        .set_permission_provider(Box::new(MapPermissionProvider::new()));

    let (mut manager, service) = enable_new_plugin(&mut host)?;
    service.register_toml("shop", SHOP).expect("register shop");
    service.register_toml("gate", GATE).expect("register gate");
    let actor = CommandActor::player(SdkPlayerRef::new(player, "Steve"), Some(spawn));

    let (result, messages) = dispatch(&mut host, &actor, "/dm list");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert_eq!(
        messages,
        vec!["You do not have permission to do that.".to_owned()]
    );

    let (result, _) = dispatch(&mut host, &actor, "/menu gate");
    assert!(
        matches!(result, Ok(CommandResult::Error(_))),
        "open requirement must deny without shop.open: {result:?}"
    );
    assert!(!service.is_open(&PlayerRef::new(raw, "Steve")));

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert!(service.is_open(&PlayerRef::new(raw, "Steve")));

    click_slot(&mut host, player, 4)?;
    assert_eq!(sent_texts(&host, player), Vec::<String>::new());

    let mut granted = MapPermissionProvider::new();
    granted.set(player, "shop.vip", Tristate::True);
    granted.set(player, "shop.open", Tristate::True);
    granted.set(player, "deluxemenus.list", Tristate::True);
    host.server_mut().set_permission_provider(Box::new(granted));

    let (_, messages) = dispatch(&mut host, &actor, "/dm list");
    assert_eq!(messages, vec!["gate, shop".to_owned()]);

    let (result, _) = dispatch(&mut host, &actor, "/menu gate");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    assert!(service.is_open(&PlayerRef::new(raw, "Steve")));

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    click_slot(&mut host, player, 4)?;
    assert_eq!(
        sent_texts(&host, player),
        vec!["no buy permission".to_owned()]
    );

    let mut granted = MapPermissionProvider::new();
    granted.set(player, "shop.vip", Tristate::True);
    granted.set(player, "shop.buy", Tristate::True);
    host.server_mut().set_permission_provider(Box::new(granted));

    let (result, _) = dispatch(&mut host, &actor, "/menu shop");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");
    click_slot(&mut host, player, 4)?;
    assert_eq!(
        sent_texts(&host, player),
        vec!["no buy permission".to_owned(), "vip bought".to_owned()]
    );

    manager.disable_all(&mut host)?;
    assert_eq!(
        manager.state(MenusPlugin::NAME),
        Some(&PluginState::Disabled)
    );
    Ok(())
}

struct PermitAll;

impl MenuPermissionProvider for PermitAll {
    fn has(&self, _player: &PlayerRef, _node: &str) -> bool {
        true
    }
}

struct ViewerNames;

impl MenuPlaceholderProvider for ViewerNames {
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String {
        input.replace("%player_name%", &viewer.name)
    }
}

#[test]
fn delayed_actions_run_on_the_sdk_scheduler() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x4455_6677_8899_aabb_ccdd_eeff_0011_2233;
    let player = PlayerId::new(raw);
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = LiveServerHost::new();
    host.server_mut()
        .add_player(MockPlayer::new(player, "Alex", spawn.clone()));

    let engine = MenuEngine::new(Arc::new(ViewerNames), Arc::new(PermitAll), None);
    let plugin = MenusPlugin::with_engine(engine);
    let service = plugin.service();
    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    manager.enable_all(&mut host)?;
    service
        .register_toml("delayed", DELAYED)
        .expect("register delayed");

    let actor = CommandActor::player(SdkPlayerRef::new(player, "Alex"), Some(spawn));
    let (result, _) = dispatch(&mut host, &actor, "/menu delayed");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");

    click_slot(&mut host, player, 0)?;
    assert_eq!(sent_texts(&host, player), vec!["now".to_owned()]);

    host.advance_folia(1);
    assert_eq!(sent_texts(&host, player), vec!["now".to_owned()]);

    host.advance_folia(1);
    assert_eq!(
        sent_texts(&host, player),
        vec!["now".to_owned(), "later Alex".to_owned()]
    );

    manager.disable_all(&mut host)?;
    assert!(host.folia().folia_handle().is_empty());
    Ok(())
}

#[test]
fn disabling_cancels_pending_delayed_actions() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let raw = 0x5566_7788_99aa_bbcc_ddee_ff00_1122_3344;
    let player = PlayerId::new(raw);
    let spawn = Location::at(world, 0.0, 64.0, 0.0);

    let mut host = LiveServerHost::new();
    host.server_mut()
        .add_player(MockPlayer::new(player, "Mia", spawn.clone()));

    let (mut manager, service) = enable_new_plugin(&mut host)?;
    service
        .register_toml("delayed", DELAYED)
        .expect("register delayed");
    let actor = CommandActor::player(SdkPlayerRef::new(player, "Mia"), Some(spawn));
    let (result, _) = dispatch(&mut host, &actor, "/menu delayed");
    assert!(matches!(result, Ok(CommandResult::Ok(_))), "{result:?}");

    click_slot(&mut host, player, 0)?;
    assert_eq!(sent_texts(&host, player), vec!["now".to_owned()]);

    manager.disable_all(&mut host)?;
    host.advance_folia(5);
    assert_eq!(sent_texts(&host, player), vec!["now".to_owned()]);
    Ok(())
}

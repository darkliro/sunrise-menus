mod common;

use common::{RecordingHost, engine, player};
use sunrise_menus::command::{NO_PERMISSION, PLAYERS_ONLY};
use sunrise_menus::{MenuError, Sender};

const SHOP: &str = r#"
menu_title = "Shop"
open_command = ["shop", "store"]
open_commands = ["[message] opened"]

[items.button]
material = "STONE"
"#;

fn sender() -> Sender {
    Sender::Player(player())
}

#[test]
fn dm_open_requires_permission() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    let reply = engine
        .dispatch(&sender(), "/dm open shop", &mut host)
        .expect("dispatch");

    assert!(reply.opened.is_none());
    assert_eq!(reply.messages, vec![NO_PERMISSION]);
    assert!(host.events.is_empty());
}

#[test]
fn dm_open_opens_menu_for_player() {
    let mut engine = engine(&[], &["deluxemenus.open"], None);
    engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    let reply = engine
        .dispatch(&sender(), "  /dm open shop  ", &mut host)
        .expect("dispatch");

    let opened = reply.opened.expect("opened menu");
    assert_eq!(opened.title, "Shop");
    assert_eq!(host.events.len(), 1);
}

#[test]
fn dm_list_requires_permission_and_lists_names() {
    let mut denied_engine = engine(&[], &[], None);
    denied_engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    let denied = denied_engine
        .dispatch(&sender(), "/dm list", &mut host)
        .expect("dispatch");
    assert_eq!(denied.messages, vec![NO_PERMISSION]);

    let mut allowed = engine(&[], &["deluxemenus.list"], None);
    allowed.register_toml("shop", SHOP).expect("register");
    let reply = allowed
        .dispatch(&sender(), "/dm list", &mut host)
        .expect("dispatch");
    assert_eq!(reply.messages, vec!["shop"]);
}

#[test]
fn menu_command_and_alias_open_menu() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    let by_router = engine
        .dispatch(&sender(), "/menu shop", &mut host)
        .expect("menu command");
    assert!(by_router.opened.is_some());

    let by_alias = engine
        .dispatch(&sender(), "store", &mut host)
        .expect("alias");
    assert!(by_alias.opened.is_some());
}

#[test]
fn console_cannot_open_menu() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    let reply = engine
        .dispatch(&Sender::Console, "/dm open shop", &mut host)
        .expect("dispatch");
    assert_eq!(reply.messages, vec![PLAYERS_ONLY]);
}

#[test]
fn unknown_menu_and_unknown_command_report_usage() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", SHOP).expect("register");
    let mut host = RecordingHost::default();

    assert!(matches!(
        engine.dispatch(&sender(), "/menu missing", &mut host),
        Err(MenuError::UnknownMenu(name)) if name == "missing"
    ));

    let reply = engine
        .dispatch(&sender(), "/nope", &mut host)
        .expect("unknown command");
    assert!(reply.messages[0].contains("Unknown command"));
}

#[test]
fn dm_help_is_always_available() {
    let engine = engine(&[], &[], None);
    let mut host = RecordingHost::default();
    let reply = engine
        .dispatch(&Sender::Console, "/dm help", &mut host)
        .expect("help");
    assert_eq!(reply.messages.len(), 3);
}

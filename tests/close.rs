mod common;

use common::{HostEvent, RecordingHost, engine, player};

const MENU: &str = r#"
menu_title = "Menu"
size = 9
close_commands = ["[message] bye %player_name%"]

[items.button]
material = "STONE"
slot = 0
"#;

#[test]
fn close_actions_run_with_placeholders() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", MENU).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine.close(&player(), "menu", &mut host).expect("close");

    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "bye Alice".to_string()
        }]
    );
}

#[test]
fn menus_without_close_actions_do_nothing() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.button]
material = "STONE"
slot = 0
"#;
    let mut engine = engine(&[], &[], None);
    engine.register_toml("plain", source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine.close(&player(), "plain", &mut host).expect("close");

    assert!(outcome.errors.is_empty());
    assert!(host.events.is_empty());
}

#[test]
fn closing_an_unknown_menu_is_reported() {
    let engine = engine(&[], &[], None);
    let mut host = RecordingHost::default();
    assert!(engine.close(&player(), "missing", &mut host).is_err());
    assert!(host.events.is_empty());
}

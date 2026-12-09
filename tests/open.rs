mod common;

use common::{HostEvent, RecordingHost, engine, player};
use sunrise_menus::MenuError;

#[test]
fn open_runs_open_commands_and_renders() {
    let source = r#"
menu_title = "Shop"
size = 9
open_commands = ["[message] welcome %player_name%", "[player] spawn", "[console] say hi"]

[items.button]
material = "STONE"
slot = 0
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", source).expect("register");
    let mut host = RecordingHost::default();
    let outcome = engine.open(&player(), "shop", &mut host).expect("open");

    assert_eq!(outcome.menu.title, "Shop");
    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "welcome Alice".to_string()
            },
            HostEvent::PlayerCommand {
                player: "Alice".to_string(),
                command: "spawn".to_string()
            },
            HostEvent::ConsoleCommand("say hi".to_string()),
        ]
    );
}

#[test]
fn open_requirement_denies_and_runs_deny_commands() {
    let source = r#"
menu_title = "Shop"

[open_requirement]
deny_commands = ["[message] you need vip"]
[[open_requirement.requirements]]
type = "has permission"
permission = "shop.vip"

[items.button]
material = "STONE"
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", source).expect("register");
    let mut host = RecordingHost::default();
    let error = engine
        .open(&player(), "shop", &mut host)
        .expect_err("requirements deny");

    assert!(matches!(error, MenuError::RequirementsNotMet(menu) if menu == "shop"));
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "you need vip".to_string()
        }]
    );
}

#[test]
fn open_reports_action_failures_without_losing_the_menu() {
    let source = r#"
menu_title = "Shop"
open_commands = ["[takemoney] 10"]

[items.button]
material = "STONE"
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("shop", source).expect("register");
    let mut host = RecordingHost::default();
    let outcome = engine.open(&player(), "shop", &mut host).expect("open");

    assert_eq!(outcome.menu.title, "Shop");
    assert_eq!(outcome.errors.len(), 1);
}

#[test]
fn open_unknown_menu_is_an_error() {
    let engine = engine(&[], &[], None);
    let mut host = RecordingHost::default();
    assert!(matches!(
        engine.open(&player(), "missing", &mut host),
        Err(MenuError::UnknownMenu(name)) if name == "missing"
    ));
}

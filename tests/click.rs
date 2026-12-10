mod common;

use common::{HostEvent, RecordingHost, engine, player};
use sunrise_menus::ClickKind;

const MENU: &str = r#"
menu_title = "Menu"
size = 9

[items.button]
material = "STONE"
slot = 0
"#;

#[test]
fn any_click_lane_wins_over_specific_lane() {
    let source = MENU.to_string()
        + r#"
click_commands = ["[message] any"]
left_click_commands = ["[message] left"]
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");
    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.handled);
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "any".to_string()
        }]
    );
}

#[test]
fn left_and_right_lanes_dispatch_separately() {
    let source = MENU.to_string()
        + r#"
left_click_commands = ["[message] left"]
right_click_commands = ["[message] right"]
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("left click");
    engine
        .click(&player(), "menu", 0, ClickKind::Right, &mut host)
        .expect("right click");

    assert_eq!(
        host.events,
        vec![
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "left".to_string()
            },
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "right".to_string()
            },
        ]
    );
}

#[test]
fn shift_lanes_dispatch_only_with_shift() {
    let source = MENU.to_string()
        + r#"
shift_left_click_commands = ["[message] shift left"]
shift_right_click_commands = ["[message] shift right"]
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let plain = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("plain click");
    assert!(!plain.handled);

    engine
        .click(&player(), "menu", 0, ClickKind::ShiftLeft, &mut host)
        .expect("shift left");
    engine
        .click(&player(), "menu", 0, ClickKind::ShiftRight, &mut host)
        .expect("shift right");

    assert_eq!(
        host.events,
        vec![
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "shift left".to_string()
            },
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "shift right".to_string()
            },
        ]
    );
}

#[test]
fn middle_click_dispatches_without_left_or_right() {
    let source = MENU.to_string()
        + r#"
middle_click_commands = ["[message] middle"]
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let left = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("left click");
    assert!(!left.handled);

    let middle = engine
        .click(&player(), "menu", 0, ClickKind::Middle, &mut host)
        .expect("middle click");
    assert!(middle.handled);
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "middle".to_string()
        }]
    );
}

#[test]
fn denied_click_requirements_consume_click_and_run_deny_actions() {
    let source = MENU.to_string()
        + r#"
left_click_commands = ["[message] bought"]

[items.button.left_click_requirement]
deny_commands = ["[message] not enough"]
[[items.button.left_click_requirement.requirements]]
type = "has permission"
permission = "shop.buy"
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");
    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.handled);
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "not enough".to_string()
        }]
    );
}

#[test]
fn click_without_matching_lane_is_not_handled() {
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", MENU).expect("register");
    let mut host = RecordingHost::default();

    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");
    assert!(!outcome.handled);

    let empty = engine
        .click(&player(), "menu", 5, ClickKind::Left, &mut host)
        .expect("empty slot");
    assert!(!empty.handled);
    assert!(host.events.is_empty());
}

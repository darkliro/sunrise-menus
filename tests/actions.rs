mod common;

use std::sync::Arc;

use common::{HostEvent, RecordingHost, TestEconomy, engine, player};
use sunrise_menus::{ActionError, ClickKind};

const MENU: &str = r#"
menu_title = "Menu"
size = 9

[items.button]
material = "STONE"
slot = 0
click_commands = [
"#;

fn click_menu(actions: &str) -> String {
    format!("{MENU}{actions}\n]\n")
}

#[test]
fn player_and_console_actions_dispatch_to_host() {
    let source = click_menu(r#""[player] /spawn", "[console] say hi""#);
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![
            HostEvent::PlayerCommand {
                player: "Alice".to_string(),
                command: "spawn".to_string()
            },
            HostEvent::ConsoleCommand("say hi".to_string()),
        ]
    );
}

#[test]
fn message_sound_close_and_refresh_actions() {
    let source = click_menu(
        r#""[message] hi %player_name%", "[sound] ui.click 0.5 1.5", "[close]", "[refresh]""#,
    );
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![
            HostEvent::Message {
                player: "Alice".to_string(),
                text: "hi Alice".to_string()
            },
            HostEvent::Sound {
                player: "Alice".to_string(),
                sound: "ui.click".to_string(),
                volume: 0.5,
                pitch: 1.5
            },
            HostEvent::Close {
                player: "Alice".to_string()
            },
            HostEvent::Refresh {
                player: "Alice".to_string()
            },
        ]
    );
}

#[test]
fn openmenu_action_opens_existing_menu() {
    let source = click_menu(r#""[openmenu] target""#);
    let target = r#"
menu_title = "Target"

[items.button]
material = "STONE"
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");
    engine
        .register_toml("target", target)
        .expect("register target");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![HostEvent::Open {
            player: "Alice".to_string(),
            menu: "target".to_string()
        }]
    );
}

#[test]
fn openmenu_unknown_target_is_reported() {
    let source = click_menu(r#""[openmenu] missing""#);
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert_eq!(outcome.errors.len(), 1);
    assert!(matches!(
        outcome.errors[0],
        ActionError::UnknownMenu(ref name) if name == "missing"
    ));
    assert!(host.events.is_empty());
}

#[test]
fn takemoney_and_givemoney_use_economy() {
    let source = click_menu(r#""[takemoney] 25", "[givemoney] 10""#);
    let economy = Arc::new(TestEconomy::new(100.0));
    let mut engine = engine(&[], &[], Some(economy.clone()));
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    assert_eq!(*economy.withdrawn.lock().expect("lock"), vec![25.0]);
    assert_eq!(*economy.deposited.lock().expect("lock"), vec![10.0]);
    assert_eq!(*economy.balance.lock().expect("lock"), 85.0);
}

#[test]
fn money_actions_without_economy_are_reported() {
    let source = click_menu(r#""[takemoney] 5""#);
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(matches!(
        outcome.errors.as_slice(),
        [ActionError::MissingEconomy]
    ));
}

#[test]
fn failed_withdraw_is_reported_and_balance_is_unchanged() {
    let source = click_menu(r#""[takemoney] 500""#);
    let economy = Arc::new(TestEconomy::new(100.0));
    let mut engine = engine(&[], &[], Some(economy.clone()));
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert_eq!(outcome.errors.len(), 1);
    assert_eq!(*economy.balance.lock().expect("lock"), 100.0);
    assert!(economy.withdrawn.lock().expect("lock").is_empty());
}

#[test]
fn invalid_money_and_sound_payloads_are_reported() {
    let source =
        click_menu(r#""[takemoney] nope", "[sound]", "[sound] ui.click 1 2 3", "[givemoney] -4""#);
    let economy = Arc::new(TestEconomy::new(100.0));
    let mut engine = engine(&[], &[], Some(economy));
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert_eq!(outcome.errors.len(), 4);
    assert!(matches!(outcome.errors[0], ActionError::InvalidAmount(_)));
    assert!(matches!(
        outcome.errors[1],
        ActionError::EmptyPayload { action: "[sound]" }
    ));
    assert!(matches!(outcome.errors[2], ActionError::InvalidSound(_)));
    assert!(matches!(outcome.errors[3], ActionError::InvalidAmount(_)));
}

#[test]
fn placeholders_are_resolved_in_action_payloads() {
    let source = click_menu(r#""[takemoney] %price%", "[message] %greeting%""#);
    let economy = Arc::new(TestEconomy::new(100.0));
    let mut engine = engine(
        &[("%price%", "12"), ("%greeting%", "hello")],
        &[],
        Some(economy.clone()),
    );
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert_eq!(*economy.withdrawn.lock().expect("lock"), vec![12.0]);
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "hello".to_string()
        }]
    );
}

#[test]
fn delay_and_chance_tags_are_stripped_and_resolved() {
    let source = click_menu(r#""[message] hi <delay=%ticks%> <chance=100>""#);
    let mut engine = engine(&[("%ticks%", "5")], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    let [
        HostEvent::Delayed {
            player: who,
            delay_ticks,
            action,
        },
    ] = host.events.as_slice()
    else {
        panic!("expected one delayed action, got {:?}", host.events);
    };
    assert_eq!(who, "Alice");
    assert_eq!(*delay_ticks, 5);
    assert_eq!(action.payload, "hi");
    assert_eq!(action.delay.as_deref(), Some("%ticks%"));
    assert_eq!(action.chance.as_deref(), Some("100"));

    let mut later = RecordingHost::default();
    engine
        .execute_action(action, &player(), &mut later)
        .expect("execute delayed action");
    assert_eq!(
        later.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "hi".to_string()
        }]
    );
}

#[test]
fn chance_skips_actions_it_does_not_roll() {
    let source = click_menu(
        r#""[message] ran <chance=100>", "[message] skipped <chance=-1>", "[message] invalid <chance=abc>""#,
    );
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    let outcome = engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert!(outcome.errors.is_empty());
    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "ran".to_string()
        }]
    );
}

#[test]
fn invalid_delay_runs_immediately() {
    let source = click_menu(r#""[message] now <delay=soon>""#);
    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", &source).expect("register");

    let mut host = RecordingHost::default();
    engine
        .click(&player(), "menu", 0, ClickKind::Left, &mut host)
        .expect("click");

    assert_eq!(
        host.events,
        vec![HostEvent::Message {
            player: "Alice".to_string(),
            text: "now".to_string()
        }]
    );
}

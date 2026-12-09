mod common;

use sunrise_menus::error::MenuError;
use sunrise_menus::{MenuRegistry, parse_menu};

fn minimal(size: Option<i64>) -> String {
    let size = size.map_or_else(String::new, |size| format!("size = {size}\n"));
    format!("menu_title = \"Menu\"\n{size}\n[items.button]\nmaterial = \"STONE\"\nslot = 0\n")
}

fn header(extra: &str) -> String {
    format!("menu_title = \"Menu\"\n{extra}\n[items.button]\nmaterial = \"STONE\"\nslot = 0\n")
}

#[test]
fn size_is_normalized_like_upstream() {
    let cases = [
        (None, 54),
        (Some(9), 9),
        (Some(10), 9),
        (Some(17), 18),
        (Some(19), 18),
        (Some(26), 27),
        (Some(28), 27),
        (Some(45), 45),
        (Some(53), 54),
        (Some(54), 54),
        (Some(55), 54),
        (Some(0), 9),
    ];

    for (configured, expected) in cases {
        let menu = parse_menu("sized", &minimal(configured)).expect("valid menu");
        assert_eq!(menu.size, expected, "configured size {configured:?}");
    }
}

#[test]
fn open_commands_accept_string_or_list() {
    let single = header("open_command = \" Shop \"");

    let parsed = parse_menu("shop", &single).expect("string command");
    assert_eq!(parsed.open_commands, vec!["shop"]);

    let many = header("open_command = [\"Shop\", \"store\", \"shop\", \"\"]");

    let parsed = parse_menu("shop", &many).expect("list command");
    assert_eq!(parsed.open_commands, vec!["shop", "store"]);
}

#[test]
fn slots_accept_ranges_and_numbers() {
    let source = r#"
menu_title = "Menu"
size = 27

[items.button]
material = "STONE"
slots = ["0-2", 1, "40", "8-10"]
priority = 3
amount = 2
"#;

    let menu = parse_menu("slots", source).expect("valid slots");
    let item = menu.item("button").expect("item");
    assert_eq!(item.slots, vec![0, 1, 2, 8, 9, 10]);
    assert_eq!(item.priority, 3);
    assert_eq!(item.amount.raw(), "2");
}

#[test]
fn invalid_title_and_missing_material_are_errors() {
    let title = parse_menu("bad", "[items.button]\nmaterial = \"STONE\"\n");
    assert!(title.is_err());

    let material = parse_menu("bad", "menu_title = \"Menu\"\n[items.button]\nslot = 0\n");
    assert!(material.is_err());
}

#[test]
fn unknown_requirement_type_is_rejected() {
    let source = r#"
menu_title = "Menu"

[open_requirement]
[[open_requirement.requirements]]
type = "has item"
material = "DIAMOND"

[items.button]
material = "STONE"
"#;

    let error = parse_menu("bad", source).expect_err("unsupported requirement");
    assert!(error.to_string().contains("has item"));
}

#[test]
fn unsupported_action_type_is_rejected() {
    let source = r#"
menu_title = "Menu"

[items.button]
material = "STONE"
left_click_commands = ["[teleport] spawn"]
"#;

    let error = parse_menu("bad", source).expect_err("unsupported action");
    assert!(error.to_string().contains("teleport"));
}

#[test]
fn negative_amount_and_minimum_are_rejected() {
    let amount = minimal(None) + "amount = -1";
    assert!(parse_menu("bad", &amount).is_err());

    let minimum = r#"
menu_title = "Menu"

[open_requirement]
minimum_requirements = -2
[[open_requirement.requirements]]
type = "has permission"
permission = "menu.open"

[items.button]
material = "STONE"
"#;
    assert!(parse_menu("bad", minimum).is_err());
}

#[test]
fn duplicate_and_reserved_commands_are_rejected() {
    let mut registry = MenuRegistry::new();

    let mut first = parse_menu("one", &minimal(None)).expect("menu one");
    first.open_commands = vec!["shop".to_string()];
    registry.insert(first).expect("first insert");

    let mut second = parse_menu("two", &minimal(None)).expect("menu two");
    second.open_commands = vec!["shop".to_string()];
    assert!(matches!(
        registry.insert(second),
        Err(MenuError::DuplicateCommand(command)) if command == "shop"
    ));

    let mut reserved = parse_menu("three", &minimal(None)).expect("menu three");
    reserved.open_commands = vec!["dm".to_string()];
    assert!(matches!(
        registry.insert(reserved),
        Err(MenuError::ReservedCommand(command)) if command == "dm"
    ));
}

#[test]
fn duplicate_menu_names_are_rejected() {
    let mut registry = MenuRegistry::new();
    let first = parse_menu("same", &minimal(None)).expect("first menu");
    registry.insert(first).expect("first insert");

    let second = parse_menu("same", &minimal(None)).expect("second menu");
    assert!(matches!(
        registry.insert(second),
        Err(MenuError::DuplicateMenu(name)) if name == "same"
    ));
}

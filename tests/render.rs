mod common;

use common::{engine, player};

#[test]
fn title_and_item_placeholders_are_resolved() {
    let source = r#"
menu_title = "&8%server_name% shop"
size = 9

[items.button]
material = "STONE"
slot = 4
display_name = "Hello %player_name%"
lore = ["coins: %coins%"]
"#;

    let mut engine = engine(
        &[("%server_name%", "Sunrise"), ("%coins%", "12")],
        &[],
        None,
    );
    engine.register_toml("shop", source).expect("register");

    let rendered = engine.render(&player(), "shop").expect("render");
    assert_eq!(rendered.title, "&8Sunrise shop");
    let item = rendered.items.get(&4).expect("slot 4");
    assert_eq!(item.display_name.as_deref(), Some("Hello Alice"));
    assert_eq!(item.lore, vec!["coins: 12"]);
}

#[test]
fn view_requirements_pick_lowest_priority_matching_item() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.vip]
material = "DIAMOND"
slot = 0
priority = 1

[items.vip.view_requirement]
[[items.vip.view_requirement.requirements]]
type = "has permission"
permission = "menu.vip"

[items.fallback]
material = "DIRT"
slot = 0
priority = 2
"#;

    let mut without_engine = engine(&[], &[], None);
    without_engine
        .register_toml("menu", source)
        .expect("register");

    let without = without_engine.render(&player(), "menu").expect("render");
    assert_eq!(without.items[&0].item_id, "fallback");

    let mut with_engine = engine(&[], &["menu.vip"], None);
    with_engine.register_toml("menu", source).expect("register");
    let with = with_engine.render(&player(), "menu").expect("render");
    assert_eq!(with.items[&0].item_id, "vip");
}

#[test]
fn view_requirements_fall_through_to_next_priority() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.first]
material = "STONE"
slot = 0
priority = 1

[items.first.view_requirement]
[[items.first.view_requirement.requirements]]
type = "has permission"
permission = "never"

[items.second]
material = "STONE"
slot = 0
priority = 2

[items.second.view_requirement]
[[items.second.view_requirement.requirements]]
type = "has permission"
permission = "also.never"

[items.third]
material = "STONE"
slot = 0
priority = 3
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");

    let rendered = engine.render(&player(), "menu").expect("render");
    assert_eq!(rendered.items[&0].item_id, "third");
}

#[test]
fn equal_priority_is_resolved_by_item_id() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.beta]
material = "STONE"
slot = 0
priority = 1

[items.alpha]
material = "DIRT"
slot = 0
priority = 1
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");
    let rendered = engine.render(&player(), "menu").expect("render");
    assert_eq!(rendered.items[&0].item_id, "alpha");
}

#[test]
fn item_amount_dynamic_placeholder_is_clamped() {
    let source = r#"
menu_title = "Menu"
size = 18

[items.button]
material = "STONE"
slots = [0, 1]
amount = "%count%"
"#;

    let mut high = engine(&[("%count%", "99")], &[], None);
    high.register_toml("menu", source).expect("register");
    let rendered = high.render(&player(), "menu").expect("render");
    assert_eq!(rendered.items[&0].amount, 64);

    let mut low = engine(&[("%count%", "0")], &[], None);
    low.register_toml("menu", source).expect("register");
    let rendered = low.render(&player(), "menu").expect("render");
    assert_eq!(rendered.items[&1].amount, 1);
}

#[test]
fn items_outside_inventory_size_are_not_rendered() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.inside]
material = "STONE"
slot = 8

[items.outside]
material = "DIRT"
slot = 9
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");
    let rendered = engine.render(&player(), "menu").expect("render");
    assert!(rendered.items.contains_key(&8));
    assert!(!rendered.items.contains_key(&9));
    assert_eq!(rendered.items.len(), 1);
}

#[test]
fn title_list_rotates_on_each_render() {
    let source = r#"
menu_title = ["One", "Two", "Three"]
size = 9

[items.button]
material = "STONE"
slot = 0
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");

    let titles: Vec<String> = (0..4)
        .map(|_| engine.render(&player(), "menu").expect("render").title)
        .collect();
    assert_eq!(titles, vec!["One", "Two", "Three", "One"]);
}

#[test]
fn extra_item_options_are_rendered() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.button]
material = "DIAMOND_SWORD"
slot = 0
enchantments = ["SHARPNESS;3", "unbreaking;1"]
hide_attributes = true
hide_enchantments = true
custom_model_data = 42
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");
    let rendered = engine.render(&player(), "menu").expect("render");
    let item = rendered.items.get(&0).expect("slot 0");

    assert_eq!(
        item.enchantments,
        vec![("sharpness".to_string(), 3), ("unbreaking".to_string(), 1)]
    );
    assert!(item.hide_attributes);
    assert!(item.hide_enchantments);
    assert_eq!(item.model_data, Some(42));
}

#[test]
fn glow_adds_hidden_enchantment_when_none_configured() {
    let source = r#"
menu_title = "Menu"
size = 9

[items.button]
material = "PAPER"
slot = 0
glow = true
"#;

    let mut engine = engine(&[], &[], None);
    engine.register_toml("menu", source).expect("register");
    let rendered = engine.render(&player(), "menu").expect("render");
    let item = rendered.items.get(&0).expect("slot 0");

    assert_eq!(item.enchantments, vec![("unbreaking".to_string(), 1)]);
    assert!(item.hide_enchantments);
    assert!(!item.hide_attributes);
}

#[test]
fn malformed_enchantment_is_rejected_at_load() {
    let source = r#"
menu_title = "Menu"

[items.button]
material = "PAPER"
slot = 0
enchantments = ["no-level"]
"#;

    let mut engine = engine(&[], &[], None);
    let error = engine.register_toml("bad", source).expect_err("reject");
    assert!(error.to_string().contains("no-level"));
}

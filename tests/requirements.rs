mod common;

use common::{TestEconomy, TestPermissions, TestPlaceholders, player};
use sunrise_menus::{ActionKind, EvalContext, Requirement, RequirementList, parse_menu};

fn requirement_list(source: &str) -> RequirementList {
    let menu = parse_menu("menu", source).expect("valid menu");
    menu.open_requirements.expect("requirements")
}

const ITEM: &str = r#"
[items.button]
material = "STONE"
"#;

#[test]
fn permission_requirement_honours_negation() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
[[open_requirement.requirements]]
type = "has permission"
permission = "shop.buy"
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let placeholders = TestPlaceholders::empty();
    let viewer = player();

    let allowed = TestPermissions::new(&["shop.buy"]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &allowed,
        economy: None,
    };
    assert!(requirements.evaluate(&context).passed);

    let denied = TestPermissions::none();
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &denied,
        economy: None,
    };
    assert!(!requirements.evaluate(&context).passed);
}

#[test]
fn money_requirement_compares_balance() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
[[open_requirement.requirements]]
type = "has money"
amount = 50
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let placeholders = TestPlaceholders::empty();
    let permissions = TestPermissions::none();
    let viewer = player();

    let rich = TestEconomy::new(100.0);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &permissions,
        economy: Some(&rich),
    };
    assert!(requirements.evaluate(&context).passed);

    let poor = TestEconomy::new(10.0);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &permissions,
        economy: Some(&poor),
    };
    assert!(!requirements.evaluate(&context).passed);
}

#[test]
fn numeric_comparisons_resolve_placeholders() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
[[open_requirement.requirements]]
type = ">="
input = "%level%"
output = "10"
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let permissions = TestPermissions::none();
    let viewer = player();

    let high = TestPlaceholders::new(&[("%level%", "12")]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &high,
        permissions: &permissions,
        economy: None,
    };
    assert!(requirements.evaluate(&context).passed);

    let low = TestPlaceholders::new(&[("%level%", "9")]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &low,
        permissions: &permissions,
        economy: None,
    };
    assert!(!requirements.evaluate(&context).passed);
}

#[test]
fn string_comparisons_match_upstream() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
[[open_requirement.requirements]]
type = "string contains ignorecase"
input = "%rank%"
output = "vip"
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let permissions = TestPermissions::none();
    let viewer = player();

    let vip = TestPlaceholders::new(&[("%rank%", "VIP+")]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &vip,
        permissions: &permissions,
        economy: None,
    };
    assert!(requirements.evaluate(&context).passed);

    let member = TestPlaceholders::new(&[("%rank%", "Member")]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &member,
        permissions: &permissions,
        economy: None,
    };
    assert!(!requirements.evaluate(&context).passed);
}

#[test]
fn requirement_list_optional_and_minimum() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
minimum_requirements = 1
[[open_requirement.requirements]]
type = "has permission"
permission = "never.one"
optional = true
[[open_requirement.requirements]]
type = "has permission"
permission = "never.two"
optional = true
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let placeholders = TestPlaceholders::empty();
    let permissions = TestPermissions::none();
    let viewer = player();
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &permissions,
        economy: None,
    };

    assert!(!requirements.evaluate(&context).passed);

    let mut relaxed = requirements.clone();
    relaxed.minimum = 0;
    assert!(relaxed.evaluate(&context).passed);
}

#[test]
fn requirement_success_and_deny_handlers_fire() {
    let source = r#"
menu_title = "Menu"
[open_requirement]
[[open_requirement.requirements]]
type = "has permission"
permission = "shop.buy"
success_commands = ["[message] ok"]
deny_commands = ["[message] no"]
"#;
    let requirements = requirement_list(&(source.to_string() + ITEM));
    let placeholders = TestPlaceholders::empty();
    let viewer = player();

    let allowed = TestPermissions::new(&["shop.buy"]);
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &allowed,
        economy: None,
    };
    let evaluation = requirements.evaluate(&context);
    assert!(evaluation.passed);
    assert_eq!(evaluation.actions[0].kind, ActionKind::Message);
    assert_eq!(evaluation.actions[0].payload, "ok");

    let denied = TestPermissions::none();
    let context = EvalContext {
        viewer: &viewer,
        placeholders: &placeholders,
        permissions: &denied,
        economy: None,
    };
    let evaluation = requirements.evaluate(&context);
    assert!(!evaluation.passed);
    assert_eq!(evaluation.actions[0].kind, ActionKind::Message);
    assert_eq!(evaluation.actions[0].payload, "no");
    assert!(matches!(
        &requirements.entries[0].requirement,
        Requirement::Permission { .. }
    ));
}

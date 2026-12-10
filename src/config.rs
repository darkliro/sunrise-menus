//! TOML menu loader.
//!
//! The accepted shape mirrors the DeluxeMenus keys (`menu_title`, `size`, `open_command`,
//! `open_requirement`, `items.<id>.*`, ...) with TOML arrays where upstream uses YAML lists.
//! Unknown keys are ignored so a menu can carry host-specific data; malformed values are errors.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::action::ActionSpec;
use crate::error::{ActionParseError, ConfigError};
use crate::menu::{
    AmountSpec, ClickHandlerDefinition, ClickHandlers, MenuDefinition, MenuItemDefinition,
};
use crate::requirement::{ComparisonOp, Requirement, RequirementEntry, RequirementList, StringOp};

/// Parse one standalone TOML menu document.
///
/// The `name` is the lookup key used by the command router; upstream derives it from the file
/// name. Validation never panics and never loops over unbounded slot ranges.
pub fn parse_menu(name: &str, source: &str) -> Result<MenuDefinition, ConfigError> {
    if name.trim().is_empty() {
        return Err(ConfigError::menu(name, "menu name is empty"));
    }

    let raw: RawMenu =
        toml::from_str(source).map_err(|error| ConfigError::Toml(error.to_string()))?;

    let titles: Vec<String> = raw
        .menu_title
        .map(StringOrList::into_vec)
        .unwrap_or_default()
        .into_iter()
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
        .collect();
    if titles.is_empty() {
        return Err(ConfigError::menu(
            name,
            "menu_title is required and must not be empty",
        ));
    }

    let size = normalize_size(raw.size);
    let open_commands = normalize_commands(raw.open_command);
    let open_requirements = raw
        .open_requirement
        .map(|list| build_requirement_list(list, name, None))
        .transpose()?
        .flatten();
    let open_actions = parse_actions(&raw.open_commands, name, None)?;
    let close_actions = parse_actions(&raw.close_commands, name, None)?;
    let update_interval = raw
        .update_interval
        .filter(|interval| *interval > 0)
        .map_or(10, |interval| interval as u64);

    if raw.items.is_empty() {
        return Err(ConfigError::menu(name, "menu has no items"));
    }

    let mut items = Vec::with_capacity(raw.items.len());
    for (id, item) in raw.items {
        items.push(build_item(name, &id, item, size)?);
    }

    Ok(MenuDefinition {
        name: name.to_string(),
        titles,
        size,
        open_commands,
        open_requirements,
        open_actions,
        close_actions,
        update_interval,
        items,
    })
}

fn normalize_size(configured: Option<i64>) -> usize {
    let Some(mut size) = configured else {
        return 54;
    };

    if (size + 1) % 9 == 0 {
        size += 1;
    }
    if (size - 1) % 9 == 0 {
        size -= 1;
    }

    if size < 9 {
        return 9;
    }
    if size > 54 {
        return 54;
    }
    if size % 9 != 0 {
        return 54;
    }
    size as usize
}

fn normalize_commands(commands: Option<StringOrList>) -> Vec<String> {
    let Some(commands) = commands else {
        return Vec::new();
    };
    let mut normalized = Vec::new();
    for command in commands.into_vec() {
        let command = command.trim().to_ascii_lowercase();
        if !command.is_empty() && !normalized.contains(&command) {
            normalized.push(command);
        }
    }
    normalized
}

fn build_item(
    menu: &str,
    id: &str,
    raw: RawItem,
    size: usize,
) -> Result<MenuItemDefinition, ConfigError> {
    let material = raw
        .material
        .map(|material| material.trim().to_string())
        .filter(|material| !material.is_empty())
        .ok_or_else(|| ConfigError::item(menu, id, "material is required"))?;

    let slots = match raw.slots {
        Some(slots) => parse_slots(&slots, size),
        None => {
            let slot = raw.slot.unwrap_or(0);
            parse_slot_number(slot, size).into_iter().collect()
        }
    };

    let amount = match raw.amount {
        None => AmountSpec::Fixed(1),
        Some(RawAmount::Integer(amount)) if amount >= 1 => AmountSpec::Fixed(amount as u32),
        Some(RawAmount::Integer(_)) => {
            return Err(ConfigError::item(menu, id, "amount must be at least 1"));
        }
        Some(amount) => AmountSpec::Dynamic(amount.into_text()),
    };

    let view_requirements = raw
        .view_requirement
        .map(|list| build_requirement_list(list, menu, Some(id)))
        .transpose()?
        .flatten();

    let handlers = ClickHandlers {
        any: build_handler(menu, id, raw.click_commands, raw.click_requirement)?,
        left: build_handler(
            menu,
            id,
            raw.left_click_commands,
            raw.left_click_requirement,
        )?,
        right: build_handler(
            menu,
            id,
            raw.right_click_commands,
            raw.right_click_requirement,
        )?,
        shift_left: build_handler(
            menu,
            id,
            raw.shift_left_click_commands,
            raw.shift_left_click_requirement,
        )?,
        shift_right: build_handler(
            menu,
            id,
            raw.shift_right_click_commands,
            raw.shift_right_click_requirement,
        )?,
        middle: build_handler(
            menu,
            id,
            raw.middle_click_commands,
            raw.middle_click_requirement,
        )?,
    };

    let (enchantments, glow) = build_enchantments(menu, id, raw.enchantments, raw.glow)?;
    let model_data = match raw.model_data {
        Some(data) => Some(i32::try_from(data).map_err(|_| {
            ConfigError::item(menu, id, format!("model_data {data} does not fit in i32"))
        })?),
        None => None,
    };

    Ok(MenuItemDefinition {
        id: id.to_string(),
        material,
        slots,
        priority: raw.priority.unwrap_or(1),
        amount,
        display_name: raw.display_name,
        lore: raw.lore.unwrap_or_default(),
        enchantments,
        hide_attributes: raw.hide_attributes.unwrap_or(false),
        hide_enchantments: raw.hide_enchantments.unwrap_or(false) || glow,
        model_data,
        view_requirements,
        handlers,
    })
}

fn build_handler(
    menu: &str,
    id: &str,
    commands: Option<Vec<String>>,
    requirements: Option<RawRequirementList>,
) -> Result<Option<ClickHandlerDefinition>, ConfigError> {
    let Some(commands) = commands else {
        return Ok(None);
    };
    if commands.is_empty() {
        return Ok(None);
    }

    let actions = parse_actions(&commands, menu, Some(id))?;
    let requirements = requirements
        .map(|list| build_requirement_list(list, menu, Some(id)))
        .transpose()?
        .flatten();

    Ok(Some(ClickHandlerDefinition {
        actions,
        requirements,
    }))
}

fn build_enchantments(
    menu: &str,
    id: &str,
    raw: Option<Vec<String>>,
    glow: Option<bool>,
) -> Result<(Vec<(String, u16)>, bool), ConfigError> {
    let mut enchantments = Vec::new();
    for entry in raw.unwrap_or_default() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((name, level)) = entry.split_once(';') else {
            return Err(ConfigError::item(
                menu,
                id,
                format!("enchantment '{entry}' must be '<name>;<level>'"),
            ));
        };
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(ConfigError::item(menu, id, "enchantment name is empty"));
        }
        let level = level
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|level| *level > 0)
            .unwrap_or(1);
        enchantments.push((name, level));
    }

    let glow = glow.unwrap_or(false);
    if glow && enchantments.is_empty() {
        enchantments.push(("unbreaking".to_string(), 1));
    }

    Ok((enchantments, glow))
}

fn parse_slots(raw_slots: &[RawSlot], size: usize) -> Vec<usize> {
    let mut slots = Vec::new();
    for raw in raw_slots {
        match raw {
            RawSlot::Number(slot) => {
                if let Some(slot) = parse_slot_number(*slot, size)
                    && !slots.contains(&slot)
                {
                    slots.push(slot);
                }
            }
            RawSlot::Text(text) => {
                let text = text.trim();
                if let Some((start, end)) = text.split_once('-') {
                    let (Ok(start), Ok(end)) =
                        (start.trim().parse::<i64>(), end.trim().parse::<i64>())
                    else {
                        continue;
                    };
                    if start > end || end < 0 {
                        continue;
                    }
                    let last = end.min(size as i64 - 1);
                    for slot in start.max(0)..=last {
                        let slot = slot as usize;
                        if !slots.contains(&slot) {
                            slots.push(slot);
                        }
                    }
                } else if let Ok(slot) = text.parse::<i64>()
                    && let Some(slot) = parse_slot_number(slot, size)
                    && !slots.contains(&slot)
                {
                    slots.push(slot);
                }
            }
        }
    }
    slots
}

fn parse_slot_number(slot: i64, size: usize) -> Option<usize> {
    if slot < 0 || slot >= size as i64 {
        return None;
    }
    Some(slot as usize)
}

fn build_requirement_list(
    raw: RawRequirementList,
    menu: &str,
    item: Option<&str>,
) -> Result<Option<RequirementList>, ConfigError> {
    if raw.requirements.is_empty() {
        return Ok(None);
    }

    let mut entries = Vec::with_capacity(raw.requirements.len());
    let mut default_minimum = 0;
    for requirement in raw.requirements {
        let optional = requirement.optional;
        if !optional {
            default_minimum += 1;
        }
        let success_actions = parse_actions(&requirement.success_commands, menu, item)?;
        let deny_actions = parse_actions(&requirement.deny_commands, menu, item)?;
        entries.push(RequirementEntry {
            requirement: build_requirement(requirement, menu, item)?,
            optional,
            success_actions,
            deny_actions,
        });
    }

    let minimum = match raw.minimum_requirements {
        Some(minimum) if minimum < 0 => {
            return Err(config_error(
                menu,
                item,
                "minimum_requirements must not be negative",
            ));
        }
        Some(minimum) => minimum as usize,
        None => default_minimum,
    };

    Ok(Some(RequirementList {
        entries,
        minimum,
        stop_at_success: raw.stop_at_success,
        deny_actions: parse_actions(&raw.deny_commands, menu, item)?,
    }))
}

fn build_requirement(
    raw: RawRequirement,
    menu: &str,
    item: Option<&str>,
) -> Result<Requirement, ConfigError> {
    let kind = raw
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .ok_or_else(|| config_error(menu, item, "requirement is missing its type"))?
        .to_ascii_lowercase();

    match kind.as_str() {
        "has permission" | "has perm" | "haspermission" | "hasperm" | "perm" => {
            Ok(Requirement::Permission {
                node: required(raw.permission, menu, item, "permission")?,
                negated: false,
            })
        }
        "!has permission" | "!has perm" | "!haspermission" | "!hasperm" | "!perm" => {
            Ok(Requirement::Permission {
                node: required(raw.permission, menu, item, "permission")?,
                negated: true,
            })
        }
        "has money" | "hasmoney" | "money" => Ok(Requirement::Money {
            amount: money_amount(raw, menu, item)?,
            negated: false,
        }),
        "!has money" | "!hasmoney" | "!money" => Ok(Requirement::Money {
            amount: money_amount(raw, menu, item)?,
            negated: true,
        }),
        ">" | "greater than" | "greaterthan" => numeric(raw, menu, item, ComparisonOp::Greater),
        ">=" | "greater than or equal to" | "greaterthanorequalto" => {
            numeric(raw, menu, item, ComparisonOp::GreaterOrEqual)
        }
        "==" | "equal to" | "equalto" => numeric(raw, menu, item, ComparisonOp::Equal),
        "!=" | "not equal to" | "notequalto" => numeric(raw, menu, item, ComparisonOp::NotEqual),
        "<=" | "less than or equal to" | "lessthanorequalto" => {
            numeric(raw, menu, item, ComparisonOp::LessOrEqual)
        }
        "<" | "less than" | "lessthan" => numeric(raw, menu, item, ComparisonOp::Less),
        "string equals" | "stringequals" | "equals" => string(raw, menu, item, StringOp::Equals),
        "!string equals" | "!stringequals" | "!equals" => {
            string(raw, menu, item, StringOp::NotEquals)
        }
        "string equals ignorecase" | "stringequalsignorecase" | "equalsignorecase" => {
            string(raw, menu, item, StringOp::EqualsIgnoreCase)
        }
        "!string equals ignorecase" | "!stringequalsignorecase" | "!equalsignorecase" => {
            string(raw, menu, item, StringOp::NotEqualsIgnoreCase)
        }
        "string contains" | "stringcontains" | "contains" => {
            string(raw, menu, item, StringOp::Contains)
        }
        "!string contains" | "!stringcontains" | "!contains" => {
            string(raw, menu, item, StringOp::NotContains)
        }
        "string contains ignorecase" | "stringcontainsignorecase" | "containsignorecase" => {
            string(raw, menu, item, StringOp::ContainsIgnoreCase)
        }
        "!string contains ignorecase" | "!stringcontainsignorecase" | "!containsignorecase" => {
            string(raw, menu, item, StringOp::NotContainsIgnoreCase)
        }
        other => Err(config_error(
            menu,
            item,
            format!("unsupported requirement type '{other}'"),
        )),
    }
}

fn numeric(
    raw: RawRequirement,
    menu: &str,
    item: Option<&str>,
    op: ComparisonOp,
) -> Result<Requirement, ConfigError> {
    Ok(Requirement::Numeric {
        op,
        input: required(raw.input, menu, item, "input")?,
        output: required(raw.output, menu, item, "output")?,
    })
}

fn string(
    raw: RawRequirement,
    menu: &str,
    item: Option<&str>,
    op: StringOp,
) -> Result<Requirement, ConfigError> {
    Ok(Requirement::String {
        op,
        input: required(raw.input, menu, item, "input")?,
        output: required(raw.output, menu, item, "output")?,
    })
}

fn money_amount(
    raw: RawRequirement,
    menu: &str,
    item: Option<&str>,
) -> Result<String, ConfigError> {
    if let Some(placeholder) = raw.placeholder {
        return Ok(placeholder);
    }
    raw.amount
        .map(RawAmount::into_text)
        .ok_or_else(|| config_error(menu, item, "money requirement needs amount or placeholder"))
}

fn parse_actions(
    lines: &[String],
    menu: &str,
    item: Option<&str>,
) -> Result<Vec<ActionSpec>, ConfigError> {
    let mut actions = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let action = ActionSpec::parse(line).map_err(|error| action_error(error, menu, item))?;
        actions.push(action);
    }
    Ok(actions)
}

fn action_error(error: ActionParseError, menu: &str, item: Option<&str>) -> ConfigError {
    config_error(menu, item, error.to_string())
}

fn config_error(menu: &str, item: Option<&str>, message: impl Into<String>) -> ConfigError {
    match item {
        Some(item) => ConfigError::item(menu, item, message),
        None => ConfigError::menu(menu, message),
    }
}

fn required(
    value: Option<String>,
    menu: &str,
    item: Option<&str>,
    field: &str,
) -> Result<String, ConfigError> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| config_error(menu, item, format!("requirement is missing '{field}'")))
}

#[derive(Deserialize)]
struct RawMenu {
    menu_title: Option<StringOrList>,
    size: Option<i64>,
    open_command: Option<StringOrList>,
    open_requirement: Option<RawRequirementList>,
    #[serde(default)]
    open_commands: Vec<String>,
    #[serde(default)]
    close_commands: Vec<String>,
    update_interval: Option<i64>,
    #[serde(default)]
    items: BTreeMap<String, RawItem>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StringOrList {
    One(String),
    Many(Vec<String>),
}

impl StringOrList {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(value) => vec![value],
            Self::Many(values) => values,
        }
    }
}

#[derive(Deserialize)]
struct RawItem {
    material: Option<String>,
    slot: Option<i64>,
    slots: Option<Vec<RawSlot>>,
    priority: Option<i64>,
    amount: Option<RawAmount>,
    display_name: Option<String>,
    lore: Option<Vec<String>>,
    enchantments: Option<Vec<String>>,
    hide_attributes: Option<bool>,
    hide_enchantments: Option<bool>,
    glow: Option<bool>,
    #[serde(alias = "custom_model_data")]
    model_data: Option<i64>,
    view_requirement: Option<RawRequirementList>,
    click_commands: Option<Vec<String>>,
    click_requirement: Option<RawRequirementList>,
    left_click_commands: Option<Vec<String>>,
    left_click_requirement: Option<RawRequirementList>,
    right_click_commands: Option<Vec<String>>,
    right_click_requirement: Option<RawRequirementList>,
    shift_left_click_commands: Option<Vec<String>>,
    shift_left_click_requirement: Option<RawRequirementList>,
    shift_right_click_commands: Option<Vec<String>>,
    shift_right_click_requirement: Option<RawRequirementList>,
    middle_click_commands: Option<Vec<String>>,
    middle_click_requirement: Option<RawRequirementList>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSlot {
    Number(i64),
    Text(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawAmount {
    Integer(i64),
    Float(f64),
    Text(String),
}

impl RawAmount {
    fn into_text(self) -> String {
        match self {
            Self::Integer(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Text(value) => value.trim().to_string(),
        }
    }
}

#[derive(Deserialize)]
struct RawRequirementList {
    #[serde(default)]
    requirements: Vec<RawRequirement>,
    #[serde(default)]
    deny_commands: Vec<String>,
    minimum_requirements: Option<i64>,
    #[serde(default)]
    stop_at_success: bool,
}

#[derive(Deserialize)]
struct RawRequirement {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    optional: bool,
    permission: Option<String>,
    amount: Option<RawAmount>,
    placeholder: Option<String>,
    input: Option<String>,
    output: Option<String>,
    #[serde(default)]
    success_commands: Vec<String>,
    #[serde(default)]
    deny_commands: Vec<String>,
    #[serde(flatten)]
    _extra: BTreeMap<String, toml::Value>,
}

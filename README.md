# sunrise-menus

A first-party chest-GUI menu engine for [Sunrise](https://playsunrise.net/docs/modding)
servers, compatible with [DeluxeMenus](https://github.com/HelpChat/DeluxeMenus) 2.x.

The crate is transport-agnostic. It owns TOML menu parsing, slot priority, render-time
requirements, placeholder resolution, the click-action vocabulary and the `/menu`/`/dm`
router. The host server owns the inventory, the command source and the tick loop; UI effects
go through the `MenuHost` trait.

## What it does

- DeluxeMenus-shaped TOML menus: `menu_title`, `size`, `open_command`, `open_requirement`,
  `update_interval`, `items.<id>`, priorities and slot ranges.
- Item options including material, amount, display name, lore, enchantments, glow, hide
  flags and model data.
- Open, view and click requirements: permission, money, numeric comparisons, string
  comparisons, with negation and placeholder expansion.
- Click lanes for any, left, right, shift-left, shift-right and middle click, plus close
  actions and title lists.
- Actions: `[player]`, `[console]`, `[message]`, `[openmenu]`, `[close]`, `[sound]`,
  `[takemoney]`, `[givemoney]` and `[refresh]`, with `<delay=N>` and `<chance=P>` modifiers.
- `#![forbid(unsafe_code)]`; no Bukkit inventory or scheduler types.

## Sunrise plugin SDK

| Item | Value |
| --- | --- |
| Plugin struct | `MenusPlugin` |
| Manifest name | `sunrise-menus` |
| API version | `ApiVersion::new(8, 0)` |
| Registered service | `MenusService` |
| Soft dependencies | `sunrise-papi` |
| Host hooks | `/menu` and `/dm` commands, inventory click/close listeners, click transactions |

The crate is built against [`sunrise-plugin-sdk`](https://github.com/darkliro/sunrise-plugin-sdk)
v8.1.2; `Cargo.lock` pins the SDK to `8.1.2`. A 8.x host rejects other major declarations, so
this build loads only on an SDK 8 host.

```rust
use sunrise_menus::MenusPlugin;

let plugin = MenusPlugin::new();
let service = plugin.service();
service.register_toml("shop", include_str!("menus/shop.toml"))?;
```

`MenusPlugin::new()` uses a viewer-name placeholder resolver, checks permissions against the
host `ServerContext` permission provider and has no economy. `MenusPlugin::with_engine` accepts
a caller-built `MenuEngine` so the host can plug in real PlaceholderAPI, permission and economy
providers; those providers stay in charge of that engine.

On enable the plugin adopts the host `InventoryTxHost` when present: top-inventory clicks run
inside a reserved `InventoryTx` owned by the plugin, commit only when the click succeeds, and
roll back on failure. Disable aborts/cleans the transaction owner.

## Commands

| Invocation | Aliases | Notes |
| --- | --- | --- |
| `/menu <menu>` | `/menus` | Open a loaded menu for the sender. |
| `/dm open <menu>` | `/deluxemenus open <menu>` | Open a menu through the admin router. |
| `/dm list` | `/deluxemenus list` | List loaded menu names. |
| `/dm help` | `/deluxemenus help` | Show usage. |
| `/dm reload` | `/deluxemenus reload` | Rescan the data directory and reload menu files. |

Menu files can also register their own commands through `open_command`, so a menu named
`shop` can be opened with `/shop`.

Permission nodes honoured by the SDK binding:

- `deluxemenus.open` for `/dm open`
- `deluxemenus.list` for `/dm list`
- `deluxemenus.reload` for `/dm reload`
- any node referenced by a menu, item view or click requirement

The default SDK binding resolves each operation's permission nodes against the live
`ServerContext` `PermissionProvider`, so missing nodes deny commands, opens, hidden items and
gated click actions. `/menu` and menu command aliases are not gated by the router; use the
menu's `open_requirement` to gate them. Console senders bypass permission checks, matching
upstream.

## Persistence and tick behaviour

- Menus are loaded from every `*.toml` file in `<data_dir>` and `<data_dir>/menus/`; the file
  stem is the menu name.
- `/dm reload` removes menus previously loaded from files and rescans the directory. Menus
  registered programmatically through `MenusService::register` are kept.
- There is no mutable state file: menus are the configuration, and open-menu tracking is
  in-memory.
- The plugin renders on open/refresh and reacts to `InventoryClickEvent` and
  `InventoryCloseEvent`; `update_interval` is exposed for a host that wants periodic
  re-rendering, and the host tick loop decides when to paint.
- Delayed actions (`<delay=N>` ticks) are scheduled as one-shot tasks on the SDK
  `GlobalRegionScheduler` using the plugin's stored `FoliaOwner`. Pending tasks are cancelled on
  disable and the owner is cleared.
- Nested menu opens are capped at 16 per click chain to prevent loops.

## Menu example

`menus/shop.toml`:

```toml
menu_title = "&8Server Shop"
size = 27
open_command = "shop"

[items.diamond]
material = "DIAMOND"
slot = 13
amount = 1
display_name = "&bDiamond"
lore = ["&7Click to buy"]

left_click_commands = [
  "[message] &bOne diamond, fresh from the void.",
  "[sound] ui.button.click 1 1",
]
```

## Tests

```bash
cargo test --locked
```

Covers TOML parsing, slot priority, rendering, requirement evaluation, every action type,
click lanes, close handling, the command router, the compatibility ledger, SDK lifecycle, live
permission enforcement, InventoryTxHost transactions and scheduled delayed actions.

## Clean-room provenance

Clean-room implementation: zero upstream Java code is copied, translated, linked, or
vendored. It is written from the public DeluxeMenus documentation and aims to be compatible
with DeluxeMenus 2.x behaviour. The compatibility ledger tracked in this repository is a
compatibility checklist, not derived source.

## License

[PolyForm Shield License 1.0.0](https://polyformproject.org/licenses/shield/1.0.0/), as
declared in `Cargo.toml`.

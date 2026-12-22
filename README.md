# gpui-shortcutkit

Keyboard, mouse, and scroll shortcut management for [GPUI](https://www.gpui.rs/) applications — ported from Swift [ShortcutKit](https://github.com/nielsmadan/ShortcutKit).

## Workspace Crates & Features

| Crate | Purpose |
| --- | --- |
| `shortcutkit-core` | Pure-Rust shortcut model, ASCII parser/formatter, chord matcher, continuous scroll coalescer, per-window router, conflict analyzer, JSON/lossless TOML persistence, migrations, and fuzzy-searchable headless snapshots. Zero GPUI or OS dependencies. |
| `gpui-shortcutkit` | GPUI 0.3 integration layer re-exporting `shortcutkit-core`. Pure-GPUI routing, `ShortcutHost`, `ScrollZone`, focus/text-input gating, and RAII ownership/context guards compile with `--no-default-features`. |
| `examples/shortcutkit-example` | Multi-window showcase app (Main canvas + Playground rail, Settings, Inspector, Debug, native macOS menus). |

Cargo features on `gpui-shortcutkit` (`default = ["global", "ui", "commands"]`):

- `global` — system-wide hotkeys via `global-hotkey` (`SystemGlobalActivator`, `GlobalHotKeyBackend`).
- `ui` — settings, recorder, conflict popovers, legend, and discoverability hint HUD via `gpui-component`.
- `commands` — fuzzy Command Palette sheet and floating popup panel via `gpui-component`.

## Quickstart

### 1. Define Actions & Build a Registry

```rust
use std::collections::BTreeSet;
use gpui_shortcutkit::context::ContextSpec;
use gpui_shortcutkit::core_registry::ShortcutRegistry;

gpui_shortcutkit::core::define_actions! {
    pub enum EditorAction {
        CommandPalette {
            id: "command_palette",
            display_name: "Open Command Palette",
            defaults: ["cmd+k"],
        },
        Format {
            id: "format",
            display_name: "Format Document",
            defaults: ["opt+cmd+k, cmd+f"],
            allows_key_repeat: false,
        },
    }
}

let descriptors = vec![ContextSpec::local::<EditorAction>("editor").build()];
let core = ShortcutRegistry::new(descriptors, Vec::<BTreeSet<String>>::new())?;
```

### 2. Initialize GPUI Integration & Activate Contexts

```rust
use gpui::{AppContext as _, Entity};
use gpui_shortcutkit::{GpuiShortcutRegistry, ShortcutHost, init_registry};

// During app startup:
let registry: Entity<GpuiShortcutRegistry> = cx.new(|_| GpuiShortcutRegistry::new(core));
init_registry(registry.clone(), cx);

registry.update(cx, |reg, _| {
    reg.register_action_handler("editor", EditorAction::CommandPalette, |_dispatch, _window, _cx| {
        // Open palette or run action
    });
});

// In a window view: hold the returned `ActiveContextGuard` for the context's lifetime.
let window_id = window.window_handle().window_id();
let _guard = registry.update(cx, |reg, cx| reg.activate_context(window_id, "editor", cx))?;

// Wrap the window root content in `ShortcutHost`:
let root = ShortcutHost::new(registry.clone(), content);
```

### 3. Settings UI (`ui` feature)

```rust
use gpui_shortcutkit::{
    ContextLayout, KeyBindingsPresentation, KeyBindingsStyle, ShortcutPreferencesView,
};

let prefs = cx.new(|cx| {
    ShortcutPreferencesView::new(
        registry.clone(),
        KeyBindingsPresentation::Standalone {
            search: true,
            layout: ContextLayout::Picker,
        },
        KeyBindingsStyle::Regular,
        window,
        cx,
    )
});
```

### 4. Command Palette (`commands` feature)

```rust
use gpui_shortcutkit::{
    CommandPalette, CommandPaletteAppearance, CommandPalettePanel, open_command_palette_sheet,
};

let palette = cx.new(|cx| CommandPalette::new(registry.clone(), cx));

// In-window modal sheet (with once-only `on_dismiss` for chaining follow-up dialogs):
open_command_palette_sheet(
    palette.clone(),
    CommandPaletteAppearance::default(),
    window,
    cx,
    |_window, _cx| {},
);

// Or reusable floating popup panel:
let panel = CommandPalettePanel::new(palette, CommandPaletteAppearance::default());
panel.show(cx);
```

### 5. Global Hotkeys (`global` feature)

```rust
use gpui_shortcutkit::SystemGlobalActivator;

let activator = cx.new(|_| SystemGlobalActivator::new());
activator.update(cx, |act, cx| act.start(registry.clone(), cx))?;
```

## Running the Example App

```bash
cargo run -p shortcutkit-example
# Reset persisted TOML bindings & preferences:
cargo run -p shortcutkit-example -- --reset
```

Or with [`just`](https://github.com/casey/just):

```bash
just example
just reset-example
just check
```

## Third-Party Crates

- [`gpui`](https://crates.io/crates/gpui) `0.3` — windowing, input events, and rendering
- [`gpui-component`](https://crates.io/crates/gpui-component) `1.1` — UI widgets (`Input`, `Kbd`, `Popover`, `Dialog`, `Switch`, `TabBar`, `Button`, `Tooltip`, `Theme`, `Root`)
- [`global-hotkey`](https://crates.io/crates/global-hotkey) `0.11` — cross-platform system-wide hotkeys (macOS, Windows, Linux X11)
- [`toml_edit`](https://crates.io/crates/toml_edit) `0.25` — lossless shared-file TOML editing
- [`nucleo-matcher`](https://crates.io/crates/nucleo-matcher) `0.3` — fuzzy search matching and highlight indices
- [`serde`](https://crates.io/crates/serde) / [`serde_json`](https://crates.io/crates/serde_json) — JSON persistence
- [`thiserror`](https://crates.io/crates/thiserror) `2` — typed error definitions
- [`tempfile`](https://crates.io/crates/tempfile) `3` — atomic same-directory file writes

## Differences from Swift ShortcutKit

- **Pure-data core crate**: `shortcutkit-core` contains no UI closures or windowing types; routing returns `RouteOutcome` data and `Command<E>` is generic over its executor.
- **Cross-platform scope**: Built on GPUI and `global-hotkey` (macOS, Windows, Linux; Linux global hotkeys are X11-only). macOS-only trackpad pinch/rotate gestures are out of scope.
- **Hint HUD presentations**: Supports `View` and `Window` overlay presentations via `ShortcutHintOverlay`; OS-level transparent click-through `Screen`/`Cursor` floating HUD windows are not included.
- **Widget toolkit**: Settings, recorder, legend, and command palette views are built on `gpui-component` (`Root` + `WindowExt`).

## License

MIT — see [LICENSE](LICENSE).

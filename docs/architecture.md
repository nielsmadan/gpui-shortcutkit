# Architecture

`gpui-shortcutkit` is split into two library crates and a workspace example binary so shortcut semantics remain deterministic, pure, and testable without a window server.

## Crate Boundaries & Dependency Invariants

- **`shortcutkit-core`** has zero GPUI or OS windowing dependencies and stores no UI closures.
  - Owns value types (`Shortcut`, `DiscreteShortcut`, `ContinuousShortcut`, `Sensitivity`, `KeyCode`, `Modifiers`, `MouseButton`, `ScrollDirection`), ASCII parsing/formatting, `ShortcutMatcher`, `ContinuousCoalescer`, `RegistryEventRouter`, `ShortcutRegistry`, `ConflictAnalyzer`, persistence stores (`FileStore`, `TomlFileStore`, JSON), `ShortcutMigration`, and headless snapshots (`KeyBindings`, `CommandList<E>`, `FuzzyFilter`).
  - Enforces invariants at construction time (`!steps.is_empty()`, finite `Sensitivity` in `0.0..=1.0` with `-0.0` canonicalized to `0.0`, action-kind matching on defaults and `set_shortcuts`, unique context/action IDs, `"preferences"` reserved context ID).
- **`gpui-shortcutkit`** re-exports `shortcutkit-core` (`pub use shortcutkit_core as core;`) and layers GPUI integration on top:
  - **Base crate (`--no-default-features`)**: `GpuiShortcutRegistry`, `init_registry`, `ShortcutHost`, `ScrollZone`, `install_keystroke_interceptor`, `FocusGateConfig`, `WindowKeyboardOwnership`, `ShortcutRecordingGuard`, `ActiveContextGuard`, and GPUI input conversions. Depends only on `gpui` and `shortcutkit-core`.
  - **`global` feature**: `GlobalHotKeyBackend`, `SystemGlobalHotKeyBackend`, `GlobalBindingDiff`, and `SystemGlobalActivator` over `global-hotkey`.
  - **`ui` feature**: `ScopedShortcutRecorder`, `ScopePolicy`, `ConflictStripe`, `ConflictPopover`, `ShortcutRowView`, `ShortcutBindingEditor`, `KeyBindingsView`, `ContextPickerView`, `HintPreferencesView`, `ShortcutPreferencesView`, `KeyBindingsLegendView`, `ShortcutHintPresenter`, `HintPolicyGate`, and `ShortcutHintOverlay` over `gpui-component`.
  - **`commands` feature**: `CommandPalette`, `CommandProvider`, `CommandPresentationSession`, `CommandPaletteAppearance`, `CommandPaletteView`, `open_command_palette_sheet`, and `CommandPalettePanel` over `gpui-component`.

## Event Routing & Two-Phase GPUI Dispatch

### Keystroke Interception & Host Lifecycle

1. `init_registry(registry, cx)` installs a global `install_keystroke_interceptor(&registry, cx)` listener, registers `cx.on_window_closed` cleanup (pruning per-window matchers, coalescers, ownership tokens, and host tracking), registers `cx.on_app_quit` to flush pending saves, and stores `GlobalShortcutRegistry`.
2. Each participating window wraps its root content in `ShortcutHost::new(registry, child)`, which registers its `WindowId`, tags its subtree with an internal `KeyContext`, and attaches `capture_key_down` and `capture_any_mouse_down`. Scoped scroll triggers opt in via `ScrollZone::new(registry, child)`.
3. On key events, `install_keystroke_interceptor` prevents GPUI's built-in `Keymap` from preempting active ShortcutKit bindings on registered `ShortcutHost` windows before `capture_key_down` runs, while preserving `is_held` and `prefer_character_input` (and falling back cleanly when no element is focused).
4. `FocusGateConfig` inspects `window.context_stack()` for text-input contexts (defaulting to `["Input", "Editor"]`) plus `prefer_character_input`. Bare/Shift/Alt keys and standard text-editing shortcuts (`Cmd/Ctrl+A/C/V/X/Z`) pass through to focused inputs unless bound in an active input context, while `Cmd`/`Ctrl` shortcuts, `Escape`, `F1..F20`, and mid-chord continuations still route.
5. Continuous scroll events accumulate in per-window `ContinuousCoalescer` buffers and schedule a single `window.on_next_frame` flush so handlers receive summed magnitudes once per frame.

### Re-Entrancy-Safe Two-Phase Dispatch

`GpuiShortcutRegistry` never invokes action handlers while borrowing the registry entity:

1. **Plan phase**: Borrow `GpuiShortcutRegistry` mutably to run `core.route_event(...)` (or `flush_continuous(...)`), clone matching `Rc<ActionHandler>` closures, record `ActionFiredEvent`s, and assemble a `DispatchPlan`.
2. **Execute phase**: Drop the entity borrow, invoke each cloned handler with `(ShortcutDispatch, Option<&mut Window>, &mut App)`, and then re-borrow briefly to emit `RegistryEvent::DebugEvent` and `RegistryEvent::ActionFired`.

This allows any action handler to mutate `GpuiShortcutRegistry` (e.g., activate/deactivate contexts or update bindings) without causing a double-borrow panic.

## Synchronous RAII Guards

Three RAII guards take effect synchronously on `Drop` without requiring `&mut App`:

- **`ActiveContextGuard`**: Backed by a per-activation `Arc<AtomicBool>` registered in `ShortcutRegistry`'s synchronous `ActivationLivenessFilter`. Dropping the guard flips the flag immediately so the very next keystroke stops routing to that context; calling `.deactivate(cx)` additionally removes the entry immediately and emits `RegistryEvent::ActivationChanged`.
- **`WindowKeyboardOwnership`** & **`ShortcutRecordingGuard`**: Backed by a shared `Arc<Mutex<OwnershipTable>>` keyed by `WindowId` (and global recording tokens). Dropping a guard immediately releases its token; calling `.release(cx)` also interrupts active matchers/coalescers as needed.

## Persistence & Migrations

- **`FileStore`** supports `FileFormat::Json` and `FileFormat::Toml` (delegating to `TomlFileStore`).
- **Lossless TOML**: `TomlFileStore` edits via `toml_edit::DocumentMut` and supports whole-file or namespaced table paths (`namespaced_toml`). Dotted context IDs (e.g. `"canvas.shared"`) are inserted as single quoted `toml_edit::Key::new(segment)` keys rather than nested tables. Comments, formatting, and unrelated sibling tables are preserved; `clear()` removes only the namespaced table.
- **Safety invariants**:
  - 1 MiB file size limit (`MAX_PERSISTENCE_FILE_BYTES`).
  - Raw-byte stale revision detection (`StoreError::StaleRevision`) in `TomlFileStore` (and `FileStore` with `FileFormat::Toml`) before writing so concurrent external edits are not clobbered (`FileFormat::Json` performs atomic writes without a prior-bytes revision check).
  - Atomic writes via same-directory `NamedTempFile` + `sync_all()` + persist/rename.
  - Load-failure latch (`write_blocked_by_load_error`): if loading fails on a corrupt file, auto-saves return `StoreError::BlockedByLoadFailure` until explicitly cleared so user files are never silently wiped.
  - `GpuiShortcutRegistry` debounces saves by 250ms (`SAVE_DEBOUNCE_DURATION`) and flushes synchronously on app quit (`cx.on_app_quit`).
- **Migrations**: `ShortcutMigration` (`RenameAction`, `MoveAction`, `ResetOverride`, `RenameContext`, `Custom`) runs atomically on a cloned `RawState` working copy — any step error rolls back the entire migration batch.

## Conflict Model

`ConflictAnalyzer::analyze` evaluates effective bindings across all declared contexts and reports 7 `Conflict` variants:

- `Duplicate` — `Error` when within the same context, `Warning` across non-mutually-exclusive contexts (suppressed when all participating contexts share a `mutually_exclusive_contexts` group).
- `UnreachablePrefix` — a shorter shortcut prefixes a multi-step chord (`Error` within the same context, `Warning` across contexts).
- `ShadowedByGlobal` — a `Global` binding shadows a `Local` binding (`Error`).
- `UnsupportedInScope` — multi-step chords, continuous triggers, mouse/scroll triggers, `Fn` modifier, or unmappable keys in a `Global` context (`Error`).
- `LayoutExclusiveKey` — ISO/JIS layout-specific keys (`Warning`).
- `SystemShared` — collides with an entry from `SystemShortcutsProvider` (`Warning`).
- `MenuCollision` — collides with an application menu item via `detect_menu_collisions` (`Warning`).

## Design Decisions & Constraints

- **Throttled continuous ticks (`ContinuousThrottled`)**: `MatchResult::ContinuousThrottled` and `RouteOutcome::ContinuousThrottled` consume throttled scroll events without falling through to outer/sibling contexts or corrupting chord state.
- **Chord continuation precedence**: Non-repeat inputs matching an in-progress chord step take precedence over unrelated step-0 bindings in both `ContextMatcher` and `RegistryEventRouter`.
- **Read-only matcher probes & `ScrollEvent`**: `install_keystroke_interceptor` probes live `shortcutkit-core` matcher state without duplicating prefix tables, and `ScrollZone` uses `gpui::ScrollEvent` / `on_scroll` (not deprecated `ScrollWheelEvent`).
- **Global hotkey recording pause**: `SystemGlobalActivator` observes `ShortcutRecordingGuard` changes and unregisters OS hotkeys while recording (`GlobalBindingStatus::Paused`) so existing global shortcuts can be rebound cleanly.
- **Accessibility & keyboard semantics**: `CommandPaletteView` exposes `Role::Region`, `Role::SearchInput`, `Role::ListBox`/`Role::ListBoxOption` (with `aria_selected`, position/set size, and `aria_keyshortcuts`), and `Role::Status` outside the listbox when empty; GPUI 0.3.0's `aria_active_descendant` requires the focused node to be an ancestor, so keyboard focus remains on the search input while selection updates via `aria_selected`. `KeyBindingsLegendView` exposes `Role::Region`/`Role::Group`/`Role::Heading`/`Role::List`/`Role::ListItem` with action/shortcut pairings and zero tab stops. `ScopedShortcutRecorder` tracks a tab-stoppable `FocusHandle` on its `Role::Button` trigger inside a `Role::Group` container focus handle: when idle, `Tab`/`Shift+Tab` navigate normally, `Enter`/`Space` starts single-step recording, and `Shift+Enter` starts 2-step chord recording; while actively capturing on the trigger, `tab`/`shift-tab` bind to `NoAction` so bare `Tab` and `Shift+Tab` remain recordable as shortcut steps, and `escape`/`enter` bind to `NoAction` in the recorder's key contexts so `Enter`/`Escape` operate the recorder instead of triggering enclosing overlay `Confirm`/`Cancel`. `KeyBindingsView` exposes `Role::SearchInput` ("Search shortcuts"), `Role::Status` for empty states, and `Role::Heading` (`aria_level(3)`) on visible per-context group headers (in `Stacked` layout and `Picker` search results; `Picker` intentionally hides per-context headers when not searching). `ContextPickerView` exposes `Role::TabList`/`Role::Tab` with roving focus (`Tab`/`Shift+Tab` enters and exits on a single tab stop, `Left`/`Right`/`Home`/`End` move focus, `Enter`/`Space` activate selection, and `aria_selected`/position/conflict descriptions reflect state). `ConflictPopover` exposes a contextualized `accessibility_label` and `aria_expanded` on its trigger button and `Role::List`/`Role::ListItem` conflict descriptions inside the `Popover` dialog, with `Enter`/`Space` activation and `Escape` dismissal returning focus to the trigger.
- **Example-only platform deps**: `gpui_platform` and `gpui-kit-assets` stay isolated in `examples/shortcutkit-example`; neither library crate takes them.

//! GPUI 0.3 integration for `shortcutkit-core`, providing pure-GPUI event
//! routing, focus/text-input gating, synchronous RAII guards, and optional
//! `global`, `ui`, and `commands` features.
//!
//! # Wrapping a Core Registry and Converting GPUI Keystrokes
//!
//! ```
//! use gpui::Keystroke;
//! use gpui_shortcutkit::context::ContextSpec;
//! use gpui_shortcutkit::core_registry::ShortcutRegistry;
//! use gpui_shortcutkit::shortcut::{Platform, Shortcut};
//! use gpui_shortcutkit::{GpuiShortcutRegistry, keystroke_to_shortcut};
//!
//! gpui_shortcutkit::core::define_actions! {
//!     enum AppAction {
//!         Palette {
//!             id: "palette",
//!             display_name: "Command Palette",
//!             defaults: ["cmd+k"],
//!         },
//!     }
//! }
//!
//! let core = ShortcutRegistry::new(
//!     vec![ContextSpec::local::<AppAction>("app").build()],
//!     Vec::new(),
//! )
//! .expect("valid registry");
//! let registry = GpuiShortcutRegistry::new(core);
//! assert_eq!(registry.core().contexts().len(), 1);
//!
//! let keystroke = Keystroke::parse("cmd-k").expect("valid gpui keystroke");
//! let converted = keystroke_to_shortcut(&keystroke).expect("convertible");
//! assert_eq!(
//!     converted,
//!     Shortcut::parse_ascii("cmd+k").expect("valid shortcut")
//! );
//! assert_eq!(converted.display_string(Platform::MacOs), "⌘K");
//! ```

pub use shortcutkit_core as core;
pub use shortcutkit_core::{
    action, coalescer, conflicts, context, debug, headless, matcher, persistence,
    registry as core_registry, router, shortcut,
};

#[cfg(feature = "commands")]
pub mod commands;
pub mod focus_gate;
#[cfg(feature = "global")]
pub mod global;
pub mod host;
#[cfg(any(feature = "ui", feature = "commands"))]
pub(crate) mod kbd;
pub mod keystroke;
pub mod ownership;
pub mod registry;
#[cfg(feature = "ui")]
pub mod ui;

#[cfg(feature = "commands")]
pub use commands::{
    CommandKeyAction, CommandNavigation, CommandPalette, CommandPaletteAppearance,
    CommandPaletteEvent, CommandPaletteFont, CommandPaletteFontFace, CommandPalettePanel,
    CommandPalettePanelState, CommandPaletteSize, CommandPaletteView, CommandPresentationSession,
    CommandProvider, CommandShortcutStyle, CommandSourceError, EscapeOutcome, ExecutionPlan,
    GpuiCommand, GpuiCommandAction, GpuiCommandList, GpuiScoredCommand, PaletteEvent,
    decode_command_key, open_command_palette_sheet, validate_source_commands, validate_source_id,
};
pub use focus_gate::{
    DEFAULT_TEXT_INPUT_CONTEXTS, FocusGateConfig, is_standard_text_editing_shortcut,
    is_text_input_context, is_text_input_focused,
};
#[cfg(feature = "global")]
pub use global::{
    DiffResult, GlobalActivatorError, GlobalBindingDiff, GlobalBindingStatus, GlobalFailureReason,
    GlobalHotKeyBackend, SystemGlobalActivator, SystemGlobalHotKeyBackend,
};
pub use host::{ScrollZone, ShortcutHost, install_keystroke_interceptor};
pub use keystroke::{
    DEFAULT_SCROLL_LINE_HEIGHT_PX, key_code_from_gpui, key_code_to_gpui_key,
    key_down_to_input_event, keystroke_to_discrete_shortcut, keystroke_to_input_event,
    keystroke_to_shortcut, keystroke_to_step, modifiers_from_gpui, modifiers_to_gpui,
    mouse_button_from_gpui, mouse_button_to_gpui, mouse_down_to_input_event, scroll_to_input_event,
    step_to_keystroke,
};
pub use ownership::{ShortcutRecordingGuard, WindowKeyboardOwnership};
pub use registry::{
    ActionHandler, ActiveContextGuard, GlobalShortcutRegistry, GpuiShortcutRegistry, RegistryEvent,
    SAVE_DEBOUNCE_DURATION, init_registry,
};
#[cfg(feature = "ui")]
pub use ui::{
    ActiveHintToast, ConflictPopover, ConflictStripe, ContextLayout, ContextPickerEvent,
    ContextPickerItem, ContextPickerView, HintHUDOptions, HintHUDPlacement, HintHUDPresentation,
    HintPolicyGate, HintPreferencesView, HintToastContext, HintToastRenderer,
    KeyBindingsLegendView, KeyBindingsPresentation, KeyBindingsStyle, KeyBindingsView,
    LegendAppearance, LegendColumns, LegendEntryLayout, LegendLabelWidth, LegendOptions,
    LegendShortcutStyle, LegendSize, LegendStyle, RecorderEvent, ScopePolicy,
    ScopedShortcutRecorder, ShortcutBindingEditor, ShortcutHintContainerStyle, ShortcutHintOverlay,
    ShortcutHintPresenter, ShortcutHintSize, ShortcutHintToastStyle, ShortcutPreferencesView,
    ShortcutRowView, describe_conflict, filter_legend_bindings, highest_conflict_severity,
    resolved_entry_label, shortcut_kbd_elements,
};

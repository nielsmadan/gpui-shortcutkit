//! Pure-Rust shortcut model, chord matcher, router, conflict analyzer,
//! lossless persistence, and fuzzy-searchable headless snapshots.
//!
//! # Defining Actions and Routing Input
//!
//! ```
//! use std::time::Instant;
//! use shortcutkit_core::action::{ActionRef, ShortcutDispatch};
//! use shortcutkit_core::context::ContextSpec;
//! use shortcutkit_core::matcher::InputEvent;
//! use shortcutkit_core::registry::{ShortcutRegistry, WindowKey};
//! use shortcutkit_core::router::RouteOutcome;
//! use shortcutkit_core::shortcut::{KeyCode, Modifiers};
//!
//! shortcutkit_core::define_actions! {
//!     enum EditorAction {
//!         Save {
//!             id: "save",
//!             display_name: "Save",
//!             defaults: ["cmd+s"],
//!         },
//!     }
//! }
//!
//! let mut registry = ShortcutRegistry::new(
//!     vec![ContextSpec::local::<EditorAction>("editor").build()],
//!     Vec::new(),
//! )
//! .expect("valid registry");
//!
//! let window = WindowKey(1);
//! let _activation = registry.activate_context(window, "editor").expect("activate");
//!
//! let event = InputEvent::KeyDown {
//!     key: KeyCode::Char('s'),
//!     modifiers: Modifiers {
//!         platform: true,
//!         ..Modifiers::NONE
//!     },
//!     is_repeat: false,
//!     text_input_focused: false,
//!     prefer_character_input: false,
//! };
//!
//! let result = registry.route_event(window, &event, Instant::now());
//! assert!(matches!(
//!     result.outcome,
//!     RouteOutcome::Fired {
//!         action,
//!         dispatch: ShortcutDispatch::Discrete,
//!         ..
//!     } if action == ActionRef::new("editor", "save")
//! ));
//! ```
//!
//! # Parsing Chords and Filtering Headless Snapshots
//!
//! ```
//! use shortcutkit_core::context::ContextSpec;
//! use shortcutkit_core::registry::ShortcutRegistry;
//! use shortcutkit_core::shortcut::{Platform, Shortcut};
//!
//! shortcutkit_core::define_actions! {
//!     enum ToolAction {
//!         Format {
//!             id: "format",
//!             display_name: "Format Document",
//!             defaults: ["opt+cmd+k, cmd+f"],
//!         },
//!     }
//! }
//!
//! let chord = Shortcut::parse_ascii("opt+cmd+k, cmd+f").expect("valid chord");
//! assert_eq!(chord.display_string(Platform::MacOs), "⌥⌘K ⌘F");
//!
//! let registry = ShortcutRegistry::new(
//!     vec![ContextSpec::local::<ToolAction>("tools").build()],
//!     Vec::new(),
//! )
//! .expect("valid registry");
//!
//! let filtered = registry.key_bindings().filter("fmt");
//! assert_eq!(filtered.groups.len(), 1);
//! assert_eq!(filtered.groups[0].entries[0].action_id, "format");
//! ```

pub mod action;
pub mod coalescer;
pub mod conflicts;
pub mod context;
pub mod debug;
pub mod headless;
pub mod matcher;
pub mod persistence;
pub mod registry;
pub mod router;
pub mod shortcut;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    RenderOnce, Styled as _, Window, div, hsla,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dialog::DialogId;
use gpui_component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_shortcutkit::action::{ActionRef, ShortcutAction, ShortcutDispatch};
use gpui_shortcutkit::core_registry::{RegistryError, ShortcutRegistry};
use gpui_shortcutkit::headless::{Command, CommandId};
use gpui_shortcutkit::persistence::{FileStore, ShortcutBindingsStore, ShortcutReloadResult};
use gpui_shortcutkit::shortcut::Shortcut;
use gpui_shortcutkit::{
    CommandPalette, CommandPaletteAppearance, CommandPalettePanel, CommandPaletteSize,
    CommandPaletteView, CommandProvider, CommandShortcutStyle, GpuiCommand, GpuiCommandAction,
    GpuiShortcutRegistry, HintHUDOptions, LegendOptions, ShortcutHintPresenter,
    ShortcutHintToastStyle, ShortcutHost, SystemGlobalActivator, init_registry,
    open_command_palette_sheet,
};

use crate::actions::{
    AppAction, CTX_APP, CTX_CANVAS_FILL, CTX_CANVAS_SELECT, CTX_CANVAS_SELECTION_SHAPE,
    CTX_CANVAS_SELECTION_TEXT, CTX_CANVAS_SHAPE, CTX_CANVAS_SHARED, CTX_CANVAS_STROKE,
    CTX_CANVAS_TEXT, CTX_CONFLICT_DEMO, CTX_GLOBAL, CTX_INSPECTOR, CTX_SIDEBAR, CTX_WIZARD,
    CanvasSharedAction, ConflictDemoAction, FillModeAction, GlobalAction, InspectorAction,
    SelectModeAction, ShapeModeAction, ShapeSelectedAction, SidebarAction, StrokeModeAction,
    TextModeAction, TextSelectedAction, WizardAction, build_contexts,
    build_mutually_exclusive_groups,
};

pub const WIZARD_PAGE_COUNT: usize = 3;
pub const FILL_PALETTE_HEX: [u32; 3] = [0xef4444, 0x3b82f6, 0x10b981];
pub const FILL_PALETTE_NAMES: [&str; 3] = ["Red", "Blue", "Green"];
pub const STROKE_WIDTH_NAMES: [&str; 3] = ["Thin", "Medium", "Thick"];
pub const TEXT_FONT_NAMES: [&str; 3] = ["Serif", "Sans", "Mono"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CanvasMode {
    #[default]
    Select,
    Fill,
    Stroke,
    Text,
    Shape,
}

impl CanvasMode {
    pub const ALL: [Self; 5] = [
        Self::Select,
        Self::Fill,
        Self::Stroke,
        Self::Text,
        Self::Shape,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Fill => "Fill",
            Self::Stroke => "Stroke",
            Self::Text => "Text",
            Self::Shape => "Shape",
        }
    }

    pub fn context_id(self) -> &'static str {
        match self {
            Self::Select => CTX_CANVAS_SELECT,
            Self::Fill => CTX_CANVAS_FILL,
            Self::Stroke => CTX_CANVAS_STROKE,
            Self::Text => CTX_CANVAS_TEXT,
            Self::Shape => CTX_CANVAS_SHAPE,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasObjectKind {
    Rectangle {
        size: f32,
        fill_index: usize,
    },
    Ellipse {
        size: f32,
        fill_index: usize,
    },
    Triangle {
        size: f32,
        fill_index: usize,
    },
    Text {
        content: String,
        font_size: f32,
        bold: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasObject {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub kind: CanvasObjectKind,
}

impl CanvasObject {
    pub fn is_shape(&self) -> bool {
        !matches!(self.kind, CanvasObjectKind::Text { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarItem {
    pub id: u64,
    pub title: String,
}

pub type WindowOpener = Rc<dyn Fn(&mut App)>;
type TipCallback = Rc<dyn Fn(String, &mut App)>;

#[derive(Clone, Default)]
pub struct WindowOpeners {
    pub open_settings: Option<WindowOpener>,
    pub open_inspector: Option<WindowOpener>,
    pub open_debug: Option<WindowOpener>,
}

struct TipsProviderState {
    revision: u64,
    on_tip: Option<TipCallback>,
}

#[derive(Clone)]
pub struct TipsCommandProvider {
    state: Rc<RefCell<TipsProviderState>>,
}

impl TipsCommandProvider {
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(TipsProviderState {
                revision: 1,
                on_tip: None,
            })),
        }
    }

    pub fn set_on_tip(&self, on_tip: impl Fn(String, &mut App) + 'static) {
        self.state.borrow_mut().on_tip = Some(Rc::new(on_tip));
    }

    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    pub fn bump_revision(&self) -> u64 {
        let mut inner = self.state.borrow_mut();
        inner.revision += 1;
        inner.revision
    }
}

impl Default for TipsCommandProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandProvider for TipsCommandProvider {
    fn commands(&self, query: &str, _cx: &App) -> Vec<GpuiCommand> {
        let (revision, on_tip) = {
            let inner = self.state.borrow();
            (inner.revision, inner.on_tip.clone())
        };
        let topic = if query.trim().is_empty() {
            "palette"
        } else {
            query.trim()
        };
        let message = format!("Tip about {topic}, revision {revision}");
        let mut keywords = vec!["help".to_string(), "tip".to_string()];
        if !query.trim().is_empty() {
            keywords.push(query.trim().to_string());
        }
        vec![Command {
            id: CommandId::Custom {
                source_id: "example.tips".to_string(),
                command_id: "current-topic".to_string(),
            },
            display_name: format!("Tip: {topic}"),
            subtitle: Some(format!(
                "Provider revision {revision} — uses the current search query"
            )),
            keywords,
            shortcut: None,
            execute: GpuiCommandAction::custom(move |_, cx| {
                if let Some(callback) = &on_tip {
                    callback(message.clone(), cx);
                }
            }),
        }]
    }
}

pub fn default_store_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("shortcutkit-example")
        .join("shortcuts.toml")
}

pub fn parse_reset_flag(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|arg| arg == "--reset")
}

pub fn build_core_registry(
    store: Option<Box<dyn ShortcutBindingsStore>>,
    reset: bool,
) -> Result<(ShortcutRegistry, Option<String>), RegistryError> {
    let mut core = ShortcutRegistry::new(build_contexts(), build_mutually_exclusive_groups())?;
    let mut error_message = None;

    if let Some(store) = store {
        if reset && let Err(err) = store.clear() {
            error_message = Some(format!("Failed to reset store: {err}"));
        }
        let reload = core.attach_store(store, Vec::new());
        let reload_error = match reload {
            ShortcutReloadResult::Reloaded => None,
            ShortcutReloadResult::PendingSaveFailed(err)
            | ShortcutReloadResult::LoadFailed(err)
            | ShortcutReloadResult::ReloadedWithWritebackFailure(err) => {
                Some(format!("Persistence warning: {err}"))
            }
            ShortcutReloadResult::MigrationFailed(msg) => Some(format!("Migration failed: {msg}")),
        };
        if let Some(reload_error) = reload_error {
            match &mut error_message {
                Some(existing) => {
                    existing.push_str("; ");
                    existing.push_str(&reload_error);
                }
                None => error_message = Some(reload_error),
            }
        }
    }

    Ok((core, error_message))
}

pub struct ExampleAppState {
    pub registry: Entity<GpuiShortcutRegistry>,
    pub hint_presenter: Entity<ShortcutHintPresenter>,
    pub palette: Entity<CommandPalette>,
    pub palette_panel: CommandPalettePanel,
    pub global_activator: Entity<SystemGlobalActivator>,
    pub global_activator_error: Option<String>,
    pub store_path: PathBuf,
    pub persistence_error: Option<String>,
    pub tips_provider: TipsCommandProvider,
    pub openers: WindowOpeners,

    pub legend_visible: bool,
    pub rail_visible: bool,
    pub confetti_count: u64,
    pub status_led_pulse: u64,
    pub chord_execution_count: u64,
    pub last_chord_label: Option<String>,
    pub custom_palette_count: u64,
    pub last_tip_message: Option<String>,
    pub duplicate_activation_enabled: bool,
    pub inspector_locked: bool,
    pub last_status_message: Option<String>,

    pub active_mode: CanvasMode,
    pub rotation_deg: f64,
    pub objects: Vec<CanvasObject>,
    pub selected_object_id: Option<u64>,
    next_object_id: u64,
    pub last_select_tool: SelectModeAction,
    pub current_fill_index: usize,
    pub current_stroke_index: usize,
    pub current_text_font_index: usize,
    pub last_shape_stamp: ShapeModeAction,

    pub sidebar_items: Vec<SidebarItem>,
    pub selected_sidebar_id: Option<u64>,
    next_sidebar_id: u64,

    pub wizard_visible: bool,
    pub wizard_page: usize,
    pub active_wizard_dialog: Option<DialogId>,
    pub main_window: Option<AnyWindowHandle>,
    pub palette_sheet_window: Option<AnyWindowHandle>,
    pending_wizard_from_palette: bool,

    pub palette_size: CommandPaletteSize,
    pub palette_shortcut_style: CommandShortcutStyle,
    pub palette_high_contrast: bool,
    pub palette_appearance: CommandPaletteAppearance,

    pub hint_options: HintHUDOptions,
    pub hint_style: ShortcutHintToastStyle,
    pub legend_options: LegendOptions,
    pub conflict_demo_seeded: bool,
}

impl ExampleAppState {
    pub fn bootstrap(reset: bool, cx: &mut App) -> Entity<Self> {
        let store_path = default_store_path();
        Self::bootstrap_with_path(store_path, reset, true, cx)
    }

    pub fn bootstrap_with_path(
        store_path: PathBuf,
        reset: bool,
        start_global: bool,
        cx: &mut App,
    ) -> Entity<Self> {
        if reset {
            eprintln!(
                "shortcutkit-example: reset persisted shortcuts at {}",
                store_path.display()
            );
        }
        let store = FileStore::toml(&store_path);
        let (core, persistence_error) = build_core_registry(Some(Box::new(store)), reset)
            .expect("example shortcut registry definition must be valid");
        let conflict_demo_seeded = core
            .overrides()
            .get(CTX_CONFLICT_DEMO)
            .is_some_and(|actions| actions.values().any(|shortcuts| !shortcuts.is_empty()));
        let registry = cx.new(|_| GpuiShortcutRegistry::new(core));
        init_registry(registry.clone(), cx);

        let hint_options = HintHUDOptions::default();
        let hint_presenter =
            cx.new(|cx| ShortcutHintPresenter::new(registry.clone(), hint_options, cx));
        let palette = cx.new(|cx| CommandPalette::new(registry.clone(), cx));
        let palette_appearance = CommandPaletteAppearance::default();
        let palette_panel = CommandPalettePanel::new(palette.clone(), palette_appearance.clone());
        let global_activator = cx.new(|_| SystemGlobalActivator::new());
        let tips_provider = TipsCommandProvider::new();

        let initial_objects = vec![
            CanvasObject {
                id: 1,
                x: 80.0,
                y: 72.0,
                kind: CanvasObjectKind::Rectangle {
                    size: 72.0,
                    fill_index: 1,
                },
            },
            CanvasObject {
                id: 2,
                x: 200.0,
                y: 120.0,
                kind: CanvasObjectKind::Ellipse {
                    size: 64.0,
                    fill_index: 0,
                },
            },
            CanvasObject {
                id: 3,
                x: 112.0,
                y: 210.0,
                kind: CanvasObjectKind::Text {
                    content: "ShortcutKit".to_string(),
                    font_size: 18.0,
                    bold: true,
                },
            },
        ];

        let state = cx.new(|_| Self {
            registry: registry.clone(),
            hint_presenter,
            palette: palette.clone(),
            palette_panel,
            global_activator,
            global_activator_error: None,
            store_path,
            persistence_error,
            tips_provider: tips_provider.clone(),
            openers: WindowOpeners::default(),

            legend_visible: true,
            rail_visible: true,
            confetti_count: 0,
            status_led_pulse: 0,
            chord_execution_count: 0,
            last_chord_label: None,
            custom_palette_count: 0,
            last_tip_message: None,
            duplicate_activation_enabled: false,
            inspector_locked: false,
            last_status_message: None,

            active_mode: CanvasMode::Select,
            rotation_deg: 0.0,
            objects: initial_objects,
            selected_object_id: Some(1),
            next_object_id: 4,
            last_select_tool: SelectModeAction::Lasso,
            current_fill_index: 1,
            current_stroke_index: 1,
            current_text_font_index: 0,
            last_shape_stamp: ShapeModeAction::Square,

            sidebar_items: vec![
                SidebarItem {
                    id: 1,
                    title: "Layer 1".to_string(),
                },
                SidebarItem {
                    id: 2,
                    title: "Layer 2".to_string(),
                },
            ],
            selected_sidebar_id: Some(1),
            next_sidebar_id: 3,

            wizard_visible: false,
            wizard_page: 0,
            active_wizard_dialog: None,
            main_window: None,
            palette_sheet_window: None,
            pending_wizard_from_palette: false,

            palette_size: CommandPaletteSize::Medium,
            palette_shortcut_style: CommandShortcutStyle::Compact,
            palette_high_contrast: false,
            palette_appearance,

            hint_options,
            hint_style: ShortcutHintToastStyle::default(),
            legend_options: LegendOptions::default(),
            conflict_demo_seeded,
        });

        let weak_for_tip = state.downgrade();
        tips_provider.set_on_tip(move |message, cx| {
            let _ = weak_for_tip.update(cx, |this, cx| {
                this.last_tip_message = Some(message.clone());
                this.last_status_message = Some(message);
                cx.notify();
            });
        });

        Self::register_palette_sources(&state, tips_provider, cx);
        Self::wire_handlers(&state, cx);

        if start_global {
            state.update(cx, |this, cx| {
                this.start_global_activator(cx);
            });
        }

        state
    }

    pub fn set_window_openers(&mut self, openers: WindowOpeners) {
        self.openers = openers;
    }

    pub fn set_main_window(&mut self, window: AnyWindowHandle) {
        self.main_window = Some(window);
    }

    pub fn start_global_activator(&mut self, cx: &mut Context<Self>) {
        let registry = self.registry.clone();
        let result = self
            .global_activator
            .update(cx, |activator, cx| activator.start(registry, cx));
        match result {
            Ok(()) => {
                self.global_activator_error = None;
            }
            Err(err) => {
                let message = err.to_string();
                eprintln!("shortcutkit-example: global hotkeys unavailable: {message}");
                self.global_activator_error = Some(message);
            }
        }
        cx.notify();
    }

    fn register_palette_sources(
        state: &Entity<Self>,
        tips_provider: TipsCommandProvider,
        cx: &mut App,
    ) {
        let palette = state.read(cx).palette.clone();
        let weak_counter = state.downgrade();
        let weak_wizard = state.downgrade();
        let weak_seed = state.downgrade();
        let weak_clear = state.downgrade();

        let demo_commands = vec![
            Command {
                id: CommandId::Custom {
                    source_id: "example.demo".to_string(),
                    command_id: "increment-counter".to_string(),
                },
                display_name: "Increment Custom Counter".to_string(),
                subtitle: Some("Demonstrates a static custom palette command".to_string()),
                keywords: vec!["counter".to_string(), "demo".to_string()],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |_, cx| {
                    let _ = weak_counter.update(cx, |this, cx| {
                        this.custom_palette_count += 1;
                        this.last_status_message = Some(format!(
                            "Custom palette count: {}",
                            this.custom_palette_count
                        ));
                        cx.notify();
                    });
                }),
            },
            Command {
                id: CommandId::Custom {
                    source_id: "example.demo".to_string(),
                    command_id: "new-project-wizard".to_string(),
                },
                display_name: "Open New Project Wizard…".to_string(),
                subtitle: Some("Chains a follow-up modal via palette on_dismiss".to_string()),
                keywords: vec![
                    "wizard".to_string(),
                    "project".to_string(),
                    "modal".to_string(),
                ],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |window, cx| {
                    let Some(entity) = weak_wizard.upgrade() else {
                        return;
                    };
                    Self::request_new_project_wizard(&entity, Some(window), cx);
                }),
            },
            Command {
                id: CommandId::Custom {
                    source_id: "example.demo".to_string(),
                    command_id: "seed-conflicts".to_string(),
                },
                display_name: "Seed Conflict Demo".to_string(),
                subtitle: Some("Add conflicting user overrides for demonstration".to_string()),
                keywords: vec!["conflict".to_string(), "demo".to_string()],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |_, cx| {
                    let _ = weak_seed.update(cx, |this, cx| {
                        this.seed_conflict_demo(cx);
                    });
                }),
            },
            Command {
                id: CommandId::Custom {
                    source_id: "example.demo".to_string(),
                    command_id: "clear-conflicts".to_string(),
                },
                display_name: "Clear Conflict Demo".to_string(),
                subtitle: Some("Remove seeded conflict demo overrides".to_string()),
                keywords: vec!["conflict".to_string(), "reset".to_string()],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |_, cx| {
                    let _ = weak_clear.update(cx, |this, cx| {
                        this.clear_conflict_demo(cx);
                    });
                }),
            },
        ];

        palette.update(cx, |palette, cx| {
            let _ = palette.add_commands("example.demo", demo_commands, cx);
            let _ = palette.add_command_provider("example.tips", tips_provider, cx);
        });
    }

    fn wire_handlers(state: &Entity<Self>, cx: &mut App) {
        let registry = state.read(cx).registry.clone();
        let weak = state.downgrade();

        registry.update(cx, |reg, _| {
            for &action in AppAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(CTX_APP, action, move |_dispatch, window, cx| {
                    let Some(entity) = weak.upgrade() else {
                        return;
                    };
                    match action {
                        AppAction::OpenCommandPalette => {
                            if let Some(window) = window {
                                Self::open_palette_sheet(&entity, window, cx);
                            }
                        }
                        AppAction::NewProject => {
                            Self::request_new_project_wizard(&entity, window, cx);
                        }
                        AppAction::OpenSettings => {
                            let opener = entity.read(cx).openers.open_settings.clone();
                            match opener {
                                Some(open) => open(cx),
                                None => entity.update(cx, |this, cx| {
                                    this.last_status_message = Some(
                                        "Settings window opener is not configured".to_string(),
                                    );
                                    cx.notify();
                                }),
                            }
                        }
                        AppAction::OpenInspector => {
                            let opener = entity.read(cx).openers.open_inspector.clone();
                            match opener {
                                Some(open) => open(cx),
                                None => entity.update(cx, |this, cx| {
                                    this.last_status_message = Some(
                                        "Inspector window opener is not configured".to_string(),
                                    );
                                    cx.notify();
                                }),
                            }
                        }
                        AppAction::OpenDebug => {
                            let opener = entity.read(cx).openers.open_debug.clone();
                            match opener {
                                Some(open) => open(cx),
                                None => entity.update(cx, |this, cx| {
                                    this.last_status_message =
                                        Some("Debug window opener is not configured".to_string());
                                    cx.notify();
                                }),
                            }
                        }
                        other => {
                            entity.update(cx, |this, cx| {
                                this.handle_app_action(other, cx);
                            });
                        }
                    }
                });
            }

            for &action in SidebarAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(CTX_SIDEBAR, action, move |_dispatch, _window, cx| {
                    let _ = weak.update(cx, |this, cx| this.handle_sidebar_action(action, cx));
                });
            }

            for &action in CanvasSharedAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_SHARED,
                    action,
                    move |dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.handle_canvas_shared(action, dispatch, cx);
                        });
                    },
                );
            }

            for &action in SelectModeAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_SELECT,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_select_mode(action, cx));
                    },
                );
            }

            for &action in FillModeAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_FILL,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_fill_mode(action, cx));
                    },
                );
            }

            for &action in StrokeModeAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_STROKE,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_stroke_mode(action, cx));
                    },
                );
            }

            for &action in TextModeAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_TEXT,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_text_mode(action, cx));
                    },
                );
            }

            for &action in ShapeModeAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_SHAPE,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_shape_mode(action, cx));
                    },
                );
            }

            for &action in ShapeSelectedAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_SELECTION_SHAPE,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_shape_selected(action, cx));
                    },
                );
            }

            for &action in TextSelectedAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CANVAS_SELECTION_TEXT,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| this.handle_text_selected(action, cx));
                    },
                );
            }

            for &action in InspectorAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_INSPECTOR,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ =
                            weak.update(cx, |this, cx| this.handle_inspector_action(action, cx));
                    },
                );
            }

            for &action in WizardAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(CTX_WIZARD, action, move |_dispatch, window, cx| {
                    let Some(entity) = weak.upgrade() else {
                        return;
                    };
                    let close_dialog =
                        entity.update(cx, |this, cx| this.handle_wizard_action(action, cx));
                    if let Some(dialog_id) = close_dialog
                        && let Some(window) = window
                    {
                        window.close_dialog_by_id(dialog_id, cx);
                    }
                });
            }

            for &action in GlobalAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(CTX_GLOBAL, action, move |_dispatch, _window, cx| {
                    let Some(entity) = weak.upgrade() else {
                        return;
                    };
                    match action {
                        GlobalAction::OpenCommandPanel => {
                            let panel = entity.read(cx).palette_panel.clone();
                            panel.show(cx);
                        }
                        GlobalAction::ActivateAndConfetti => {
                            cx.activate(true);
                            entity.update(cx, |this, cx| {
                                this.confetti_count += 1;
                                this.last_status_message =
                                    Some("Global hotkey fired confetti!".to_string());
                                cx.notify();
                            });
                        }
                    }
                });
            }

            for &action in ConflictDemoAction::all() {
                let weak = weak.clone();
                reg.register_action_handler(
                    CTX_CONFLICT_DEMO,
                    action,
                    move |_dispatch, _window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.last_status_message =
                                Some(format!("Conflict demo action fired: {}", action.id()));
                            cx.notify();
                        });
                    },
                );
            }
        });
    }

    pub fn open_palette_sheet(
        entity: &Entity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<CommandPaletteView>> {
        let window_handle = window.window_handle();
        let (palette, appearance, already_open) = {
            let this = entity.read(cx);
            (
                this.palette.clone(),
                this.palette_appearance.clone(),
                this.palette_sheet_window == Some(window_handle),
            )
        };
        if already_open {
            return None;
        }
        entity.update(cx, |this, _| {
            this.palette_sheet_window = Some(window_handle);
            this.pending_wizard_from_palette = false;
        });

        let weak = entity.downgrade();
        let view =
            open_command_palette_sheet(palette, appearance, window, cx, move |window, cx| {
                let Some(entity) = weak.upgrade() else {
                    return;
                };
                let should_open_wizard = entity.update(cx, |this, cx| {
                    if this.palette_sheet_window == Some(window_handle) {
                        this.palette_sheet_window = None;
                    }
                    let pending = this.pending_wizard_from_palette;
                    this.pending_wizard_from_palette = false;
                    cx.notify();
                    pending
                });
                if should_open_wizard {
                    Self::open_wizard_dialog(&entity, window, cx);
                }
            });
        Some(view)
    }

    pub fn request_new_project_wizard(
        entity: &Entity<Self>,
        window: Option<&mut Window>,
        cx: &mut App,
    ) {
        let (sheet_window, main_window) = {
            let this = entity.read(cx);
            (this.palette_sheet_window, this.main_window)
        };
        let calling_handle = window.as_deref().map(|w| w.window_handle());

        if sheet_window.is_some() && calling_handle == sheet_window {
            entity.update(cx, |this, _| {
                this.pending_wizard_from_palette = true;
            });
            return;
        }

        if let Some(window) = window
            && (main_window.is_none() || Some(window.window_handle()) == main_window)
        {
            Self::open_wizard_dialog(entity, window, cx);
            return;
        }

        if let Some(main_handle) = main_window {
            let entity = entity.clone();
            cx.defer(move |cx| {
                let _ = main_handle.update(cx, |_, main_window, cx| {
                    main_window.activate_window();
                    Self::open_wizard_dialog(&entity, main_window, cx);
                });
            });
        }
    }

    pub fn open_wizard_dialog(entity: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let already_open = entity.read(cx).active_wizard_dialog.is_some();
        if already_open {
            return;
        }
        entity.update(cx, |this, cx| {
            this.wizard_visible = true;
            this.wizard_page = 0;
            cx.notify();
        });

        let registry = entity.read(cx).registry.clone();
        let state_for_dialog = entity.clone();
        let weak_close = entity.downgrade();
        let dialog_id = window.open_dialog(cx, move |dialog, _, _| {
            let weak_on_close = weak_close.clone();
            dialog
                .keyboard(false)
                .close_button(false)
                .overlay_closable(true)
                .title("New Project Wizard")
                .on_close(move |_, _, cx| {
                    let _ = weak_on_close.update(cx, |this, cx| {
                        this.wizard_visible = false;
                        this.wizard_page = 0;
                        this.active_wizard_dialog = None;
                        cx.notify();
                    });
                })
                .child(ShortcutHost::new(
                    registry.clone(),
                    WizardDialogContent {
                        state: state_for_dialog.clone(),
                    },
                ))
        });

        entity.update(cx, |this, _| {
            this.active_wizard_dialog = Some(dialog_id);
        });
    }

    pub fn handle_app_action(&mut self, action: AppAction, cx: &mut Context<Self>) {
        match action {
            AppAction::ToggleLegend => {
                self.legend_visible = !self.legend_visible;
            }
            AppAction::FireConfetti => {
                self.confetti_count += 1;
                self.last_status_message = Some(format!("Confetti #{}!", self.confetti_count));
            }
            AppAction::OpenShortcutCheatsheet => {
                self.chord_execution_count += 1;
                self.last_chord_label = Some("Cheatsheet chord".to_string());
                self.last_status_message = Some("Chord fired: Shortcut Cheatsheet".to_string());
            }
            AppAction::ToggleDiagnosticsOverlay => {
                self.chord_execution_count += 1;
                self.last_chord_label = Some("Diagnostics chord".to_string());
                self.last_status_message = Some("Chord fired: Diagnostics Overlay".to_string());
            }
            AppAction::OpenCommandPalette
            | AppAction::NewProject
            | AppAction::OpenInspector
            | AppAction::OpenSettings
            | AppAction::OpenDebug => {}
        }
        cx.notify();
    }

    pub fn handle_sidebar_action(&mut self, action: SidebarAction, cx: &mut Context<Self>) {
        match action {
            SidebarAction::AddItem => {
                let id = self.next_sidebar_id;
                self.next_sidebar_id += 1;
                self.sidebar_items.push(SidebarItem {
                    id,
                    title: format!("Layer {id}"),
                });
                self.selected_sidebar_id = Some(id);
            }
            SidebarAction::RemoveItem => {
                if let Some(selected) = self.selected_sidebar_id
                    && let Some(idx) = self
                        .sidebar_items
                        .iter()
                        .position(|item| item.id == selected)
                {
                    self.sidebar_items.remove(idx);
                    self.selected_sidebar_id = if self.sidebar_items.is_empty() {
                        None
                    } else {
                        Some(self.sidebar_items[idx.min(self.sidebar_items.len() - 1)].id)
                    };
                }
            }
            SidebarAction::FocusItem1 => {
                self.selected_sidebar_id = self.sidebar_items.first().map(|i| i.id)
            }
            SidebarAction::FocusItem2 => {
                self.selected_sidebar_id = self.sidebar_items.get(1).map(|i| i.id)
            }
            SidebarAction::FocusItem3 => {
                self.selected_sidebar_id = self.sidebar_items.get(2).map(|i| i.id)
            }
            SidebarAction::SelectNext => self.move_sidebar_selection(1),
            SidebarAction::SelectPrevious => self.move_sidebar_selection(-1),
        }
        cx.notify();
    }

    fn move_sidebar_selection(&mut self, delta: isize) {
        if self.sidebar_items.is_empty() {
            return;
        }
        let next = match self
            .selected_sidebar_id
            .and_then(|id| self.sidebar_items.iter().position(|item| item.id == id))
        {
            Some(idx) => {
                (idx as isize + delta).clamp(0, self.sidebar_items.len() as isize - 1) as usize
            }
            None if delta > 0 => 0,
            None => self.sidebar_items.len() - 1,
        };
        self.selected_sidebar_id = Some(self.sidebar_items[next].id);
    }

    pub fn handle_canvas_shared(
        &mut self,
        action: CanvasSharedAction,
        dispatch: ShortcutDispatch,
        cx: &mut Context<Self>,
    ) {
        match action {
            CanvasSharedAction::RotateRight => {
                let mag = match dispatch {
                    ShortcutDispatch::Continuous { magnitude } => magnitude,
                    ShortcutDispatch::Discrete => 1.0,
                };
                self.rotation_deg = (self.rotation_deg + mag * 10.0).rem_euclid(360.0);
            }
            CanvasSharedAction::RotateLeft => {
                let mag = match dispatch {
                    ShortcutDispatch::Continuous { magnitude } => magnitude,
                    ShortcutDispatch::Discrete => 1.0,
                };
                self.rotation_deg = (self.rotation_deg - mag * 10.0).rem_euclid(360.0);
            }
            CanvasSharedAction::AddRectangle => {
                self.add_object(CanvasObjectKind::Rectangle {
                    size: 64.0,
                    fill_index: self.current_fill_index,
                });
            }
            CanvasSharedAction::AddEllipse => {
                self.add_object(CanvasObjectKind::Ellipse {
                    size: 64.0,
                    fill_index: self.current_fill_index,
                });
            }
            CanvasSharedAction::AddText => {
                self.add_object(CanvasObjectKind::Text {
                    content: "Text".to_string(),
                    font_size: 18.0,
                    bold: false,
                });
            }
            CanvasSharedAction::DeleteSelected => {
                if let Some(id) = self.selected_object_id
                    && let Some(idx) = self.objects.iter().position(|obj| obj.id == id)
                {
                    self.objects.remove(idx);
                    self.selected_object_id = if self.objects.is_empty() {
                        None
                    } else {
                        Some(self.objects[idx.min(self.objects.len() - 1)].id)
                    };
                    self.status_led_pulse += 1;
                }
            }
            CanvasSharedAction::SelectNextObject => self.walk_object_selection(1),
            CanvasSharedAction::SelectPreviousObject => self.walk_object_selection(-1),
        }
        cx.notify();
    }

    pub fn handle_select_mode(&mut self, action: SelectModeAction, cx: &mut Context<Self>) {
        self.last_select_tool = action;
        self.status_led_pulse += 1;
        cx.notify();
    }

    pub fn handle_fill_mode(&mut self, action: FillModeAction, cx: &mut Context<Self>) {
        self.current_fill_index = match action {
            FillModeAction::Red => 0,
            FillModeAction::Blue => 1,
            FillModeAction::Green => 2,
        };
        let fill_index = self.current_fill_index;
        if let Some(obj) = self.selected_object_mut() {
            match &mut obj.kind {
                CanvasObjectKind::Rectangle { fill_index: f, .. }
                | CanvasObjectKind::Ellipse { fill_index: f, .. }
                | CanvasObjectKind::Triangle { fill_index: f, .. } => *f = fill_index,
                CanvasObjectKind::Text { .. } => {}
            }
        }
        self.status_led_pulse += 1;
        cx.notify();
    }

    pub fn handle_stroke_mode(&mut self, action: StrokeModeAction, cx: &mut Context<Self>) {
        self.current_stroke_index = match action {
            StrokeModeAction::Thin => 0,
            StrokeModeAction::Medium => 1,
            StrokeModeAction::Thick => 2,
        };
        self.status_led_pulse += 1;
        cx.notify();
    }

    pub fn handle_text_mode(&mut self, action: TextModeAction, cx: &mut Context<Self>) {
        self.current_text_font_index = match action {
            TextModeAction::Serif => 0,
            TextModeAction::Sans => 1,
            TextModeAction::Mono => 2,
        };
        self.status_led_pulse += 1;
        cx.notify();
    }

    pub fn handle_shape_mode(&mut self, action: ShapeModeAction, cx: &mut Context<Self>) {
        self.last_shape_stamp = action;
        let kind = match action {
            ShapeModeAction::Square => CanvasObjectKind::Rectangle {
                size: 64.0,
                fill_index: self.current_fill_index,
            },
            ShapeModeAction::Circle => CanvasObjectKind::Ellipse {
                size: 64.0,
                fill_index: self.current_fill_index,
            },
            ShapeModeAction::Triangle => CanvasObjectKind::Triangle {
                size: 64.0,
                fill_index: self.current_fill_index,
            },
        };
        self.add_object(kind);
        cx.notify();
    }

    pub fn handle_shape_selected(&mut self, action: ShapeSelectedAction, cx: &mut Context<Self>) {
        if let Some(obj) = self.selected_object_mut() {
            match (&mut obj.kind, action) {
                (CanvasObjectKind::Rectangle { size, .. }, ShapeSelectedAction::SizeUp)
                | (CanvasObjectKind::Ellipse { size, .. }, ShapeSelectedAction::SizeUp)
                | (CanvasObjectKind::Triangle { size, .. }, ShapeSelectedAction::SizeUp) => {
                    *size = (*size + 10.0).min(180.0);
                }
                (CanvasObjectKind::Rectangle { size, .. }, ShapeSelectedAction::SizeDown)
                | (CanvasObjectKind::Ellipse { size, .. }, ShapeSelectedAction::SizeDown)
                | (CanvasObjectKind::Triangle { size, .. }, ShapeSelectedAction::SizeDown) => {
                    *size = (*size - 10.0).max(20.0);
                }
                (
                    CanvasObjectKind::Rectangle { fill_index, .. },
                    ShapeSelectedAction::CycleFill,
                )
                | (CanvasObjectKind::Ellipse { fill_index, .. }, ShapeSelectedAction::CycleFill)
                | (CanvasObjectKind::Triangle { fill_index, .. }, ShapeSelectedAction::CycleFill) =>
                {
                    *fill_index = (*fill_index + 1) % FILL_PALETTE_HEX.len();
                }
                (CanvasObjectKind::Text { .. }, _) => {}
            }
            self.status_led_pulse += 1;
        }
        cx.notify();
    }

    pub fn handle_text_selected(&mut self, action: TextSelectedAction, cx: &mut Context<Self>) {
        if let Some(obj) = self.selected_object_mut()
            && let CanvasObjectKind::Text {
                font_size, bold, ..
            } = &mut obj.kind
        {
            match action {
                TextSelectedAction::FontSizeUp => *font_size = (*font_size + 2.0).min(48.0),
                TextSelectedAction::FontSizeDown => *font_size = (*font_size - 2.0).max(10.0),
                TextSelectedAction::ToggleBold => *bold = !*bold,
            }
            self.status_led_pulse += 1;
        }
        cx.notify();
    }

    pub fn handle_inspector_action(&mut self, action: InspectorAction, cx: &mut Context<Self>) {
        match action {
            InspectorAction::ToggleLock => {
                self.inspector_locked = !self.inspector_locked;
            }
            InspectorAction::ResetTransform => {
                self.rotation_deg = 0.0;
            }
        }
        cx.notify();
    }

    pub fn handle_wizard_action(
        &mut self,
        action: WizardAction,
        cx: &mut Context<Self>,
    ) -> Option<DialogId> {
        let mut close_dialog = None;
        match action {
            WizardAction::Next => {
                self.wizard_page = (self.wizard_page + 1).min(WIZARD_PAGE_COUNT - 1);
            }
            WizardAction::Previous => {
                self.wizard_page = self.wizard_page.saturating_sub(1);
            }
            WizardAction::Cancel => {
                self.wizard_visible = false;
                self.wizard_page = 0;
                close_dialog = self.active_wizard_dialog.take();
            }
            WizardAction::Finish => {
                if self.wizard_page + 1 >= WIZARD_PAGE_COUNT {
                    self.wizard_visible = false;
                    self.wizard_page = 0;
                    self.last_status_message = Some("Created new project from wizard".to_string());
                    close_dialog = self.active_wizard_dialog.take();
                } else {
                    self.wizard_page += 1;
                }
            }
        }
        cx.notify();
        close_dialog
    }

    pub fn set_active_mode(&mut self, mode: CanvasMode, cx: &mut Context<Self>) {
        if self.active_mode != mode {
            self.active_mode = mode;
            self.status_led_pulse += 1;
            cx.notify();
        }
    }

    pub fn select_object(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.objects.iter().any(|obj| obj.id == id) {
            self.selected_object_id = Some(id);
            cx.notify();
        }
    }

    pub fn selected_object(&self) -> Option<&CanvasObject> {
        let id = self.selected_object_id?;
        self.objects.iter().find(|obj| obj.id == id)
    }

    pub fn nudge_selected_object(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        if let Some(obj) = self.selected_object_mut() {
            obj.x = (obj.x + dx).max(12.0);
            obj.y = (obj.y + dy).max(12.0);
            self.status_led_pulse += 1;
            cx.notify();
        }
    }

    pub fn adjust_selected_shape_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        if let Some(obj) = self.selected_object_mut() {
            match &mut obj.kind {
                CanvasObjectKind::Rectangle { size, .. }
                | CanvasObjectKind::Ellipse { size, .. }
                | CanvasObjectKind::Triangle { size, .. } => {
                    *size = (*size + delta).clamp(20.0, 180.0);
                    self.status_led_pulse += 1;
                    cx.notify();
                }
                CanvasObjectKind::Text { .. } => {}
            }
        }
    }

    pub fn set_selected_shape_fill(&mut self, fill_index: usize, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        let idx = fill_index % FILL_PALETTE_HEX.len();
        if let Some(obj) = self.selected_object_mut() {
            match &mut obj.kind {
                CanvasObjectKind::Rectangle { fill_index: f, .. }
                | CanvasObjectKind::Ellipse { fill_index: f, .. }
                | CanvasObjectKind::Triangle { fill_index: f, .. } => {
                    *f = idx;
                    self.current_fill_index = idx;
                    self.status_led_pulse += 1;
                    cx.notify();
                }
                CanvasObjectKind::Text { .. } => {}
            }
        }
    }

    pub fn adjust_selected_text_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        if let Some(obj) = self.selected_object_mut()
            && let CanvasObjectKind::Text { font_size, .. } = &mut obj.kind
        {
            *font_size = (*font_size + delta).clamp(10.0, 48.0);
            self.status_led_pulse += 1;
            cx.notify();
        }
    }

    pub fn set_selected_text_bold(&mut self, bold: bool, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        if let Some(obj) = self.selected_object_mut()
            && let CanvasObjectKind::Text { bold: b, .. } = &mut obj.kind
        {
            *b = bold;
            self.status_led_pulse += 1;
            cx.notify();
        }
    }

    pub fn set_selected_text_content(&mut self, content: String, cx: &mut Context<Self>) {
        if self.inspector_locked {
            return;
        }
        if let Some(obj) = self.selected_object_mut()
            && let CanvasObjectKind::Text { content: c, .. } = &mut obj.kind
            && *c != content
        {
            *c = content;
            self.status_led_pulse += 1;
            cx.notify();
        }
    }

    fn selected_object_mut(&mut self) -> Option<&mut CanvasObject> {
        let id = self.selected_object_id?;
        self.objects.iter_mut().find(|obj| obj.id == id)
    }

    fn add_object(&mut self, kind: CanvasObjectKind) {
        let id = self.next_object_id;
        self.next_object_id += 1;
        let slot = self.objects.len();
        let x = 56.0 + ((slot % 6) as f32) * 58.0;
        let y = 52.0 + ((slot % 4) as f32) * 54.0;
        self.objects.push(CanvasObject { id, x, y, kind });
        self.selected_object_id = Some(id);
        self.status_led_pulse += 1;
    }

    fn walk_object_selection(&mut self, delta: isize) {
        if self.objects.is_empty() {
            return;
        }
        let len = self.objects.len() as isize;
        let current = self
            .selected_object_id
            .and_then(|id| self.objects.iter().position(|obj| obj.id == id))
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        self.selected_object_id = Some(self.objects[next].id);
        self.status_led_pulse += 1;
    }

    pub fn refresh_tips_revision(&mut self, cx: &mut Context<Self>) {
        let rev = self.tips_provider.bump_revision();
        self.last_status_message = Some(format!("Tips provider updated to revision {rev}"));
        self.palette.update(cx, |palette, cx| {
            palette.invalidate_commands(cx);
        });
        cx.notify();
    }

    pub fn update_palette_appearance(&mut self, cx: &mut Context<Self>) {
        let mut appearance = CommandPaletteAppearance {
            size: self.palette_size,
            shortcut_style: Some(self.palette_shortcut_style),
            ..CommandPaletteAppearance::default()
        };
        if self.palette_high_contrast {
            appearance.background_color = Some(hsla(0.62, 0.25, 0.10, 0.98));
            appearance.text_color = Some(hsla(0.15, 0.95, 0.94, 1.0));
            appearance.secondary_text_color = Some(hsla(0.55, 0.35, 0.72, 1.0));
            appearance.selection_color = Some(hsla(0.58, 0.85, 0.38, 0.7));
        }
        self.palette_appearance = appearance.clone();
        self.palette_panel.set_appearance(appearance, cx);
        cx.notify();
    }

    pub fn seed_conflict_demo(&mut self, cx: &mut Context<Self>) {
        let seeds = [
            (ConflictDemoAction::DuplicateNewProject, "cmd+n"),
            (ConflictDemoAction::PrefixBlocker, "opt+cmd+k"),
            (ConflictDemoAction::ShadowedByGlobal, "ctrl+opt+cmd+k"),
        ];
        self.registry.update(cx, |reg, cx| {
            for (action, ascii) in seeds {
                let action_ref = ActionRef::new(CTX_CONFLICT_DEMO, action.id());
                if let Ok(shortcut) = Shortcut::parse_ascii(ascii) {
                    let _ = reg.set_shortcuts(&action_ref, vec![shortcut], cx);
                }
            }
        });
        self.conflict_demo_seeded = true;
        self.last_status_message = Some("Seeded Conflict Demo overrides".to_string());
        cx.notify();
    }

    pub fn clear_conflict_demo(&mut self, cx: &mut Context<Self>) {
        self.registry.update(cx, |reg, cx| {
            reg.reset_context(CTX_CONFLICT_DEMO, cx);
        });
        self.conflict_demo_seeded = false;
        self.last_status_message = Some("Cleared Conflict Demo overrides".to_string());
        cx.notify();
    }

    pub fn sync_conflict_demo_seeded(&mut self, cx: &mut Context<Self>) {
        let seeded = self
            .registry
            .read(cx)
            .core()
            .overrides()
            .get(CTX_CONFLICT_DEMO)
            .is_some_and(|actions| actions.values().any(|shortcuts| !shortcuts.is_empty()));
        if self.conflict_demo_seeded != seeded {
            self.conflict_demo_seeded = seeded;
            cx.notify();
        }
    }
}

#[derive(IntoElement)]
struct WizardDialogContent {
    state: Entity<ExampleAppState>,
}

impl RenderOnce for WizardDialogContent {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let page = self.state.read(cx).wizard_page;
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let (title, body) = match page {
            0 => (
                "Step 1 of 3 — Choose Template",
                "Use Left/Right arrows, Enter, or Escape via the active Wizard shortcut context.",
            ),
            1 => (
                "Step 2 of 3 — Configure Canvas",
                "Wizard contexts are mutually exclusive with Canvas, Sidebar, and Inspector.",
            ),
            _ => (
                "Step 3 of 3 — Review & Create",
                "Press Enter or click Finish to close the wizard cleanly.",
            ),
        };

        let registry_prev = self.state.read(cx).registry.clone();
        let registry_next = self.state.read(cx).registry.clone();
        let registry_cancel = self.state.read(cx).registry.clone();

        v_flex()
            .w_full()
            .gap_4()
            .py_2()
            .child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .child(div().text_sm().child(title))
                    .child(div().text_xs().text_color(muted).child(body)),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Button::new("wizard-cancel")
                            .small()
                            .ghost()
                            .label("Cancel")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &registry_cancel,
                                    &ActionRef::new(CTX_WIZARD, WizardAction::Cancel.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("wizard-prev")
                                    .small()
                                    .outline()
                                    .label("Back")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &registry_prev,
                                            &ActionRef::new(
                                                CTX_WIZARD,
                                                WizardAction::Previous.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("wizard-next")
                                    .small()
                                    .primary()
                                    .label(if page + 1 >= WIZARD_PAGE_COUNT {
                                        "Finish"
                                    } else {
                                        "Next"
                                    })
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &registry_next,
                                            &ActionRef::new(CTX_WIZARD, WizardAction::Finish.id()),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_shortcutkit::conflicts::Conflict;
    use gpui_shortcutkit::shortcut::Platform;

    #[test]
    fn registry_initializes_with_zero_default_level_conflicts() {
        let (core, err) = build_core_registry(None, false).unwrap();
        assert_eq!(err, None);
        assert!(
            core.default_level_conflicts().is_empty(),
            "unexpected default conflicts: {:?}",
            core.default_level_conflicts()
        );
        assert!(
            core.conflicts().is_empty(),
            "unexpected initial conflicts: {:?}",
            core.conflicts()
        );
    }

    #[test]
    fn mutex_groups_suppress_mode_selection_and_wizard_conflicts() {
        let (mut core, _) = build_core_registry(None, false).unwrap();

        // Fill (1, 2, 3) vs Stroke (1, 2, 3) are mutex-suppressed.
        assert_eq!(
            core.shortcuts_for(&ActionRef::new(CTX_CANVAS_FILL, "apply_red")),
            core.shortcuts_for(&ActionRef::new(CTX_CANVAS_STROKE, "thin"))
        );
        // Shape selection (=, -) vs Text selection (=, -) are mutex-suppressed.
        assert_eq!(
            core.shortcuts_for(&ActionRef::new(CTX_CANVAS_SELECTION_SHAPE, "size_up")),
            core.shortcuts_for(&ActionRef::new(CTX_CANVAS_SELECTION_TEXT, "font_size_up"))
        );

        // Temporarily override a wizard key to overlap canvas.shared; mutex must suppress it.
        let r_key = Shortcut::parse_ascii_for("r", Platform::MacOs).unwrap();
        core.set_shortcuts(&ActionRef::new(CTX_WIZARD, "next"), vec![r_key.clone()])
            .unwrap();
        assert!(
            core.conflicts().is_empty(),
            "wizard mutex should suppress conflict with canvas.shared: {:?}",
            core.conflicts()
        );

        // Non-mutexed sidebar vs canvas.shared must still report a duplicate conflict.
        core.set_shortcuts(&ActionRef::new(CTX_SIDEBAR, "select_next"), vec![r_key])
            .unwrap();
        assert!(
            core.conflicts()
                .iter()
                .any(|c| matches!(c, Conflict::Duplicate { .. })),
            "expected duplicate conflict between sidebar and canvas.shared"
        );
    }

    #[gpui::test]
    fn tips_command_provider_returns_query_aware_tips_and_bumps_revision(cx: &mut TestAppContext) {
        let provider = TipsCommandProvider::new();
        assert_eq!(provider.revision(), 1);

        let initial = cx.update(|cx| provider.commands("", cx));
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].display_name, "Tip: palette");
        assert!(
            initial[0]
                .subtitle
                .as_deref()
                .unwrap()
                .contains("revision 1")
        );

        assert_eq!(provider.bump_revision(), 2);
        let queried = cx.update(|cx| provider.commands("chords", cx));
        assert_eq!(queried.len(), 1);
        assert_eq!(queried[0].display_name, "Tip: chords");
        assert!(
            queried[0]
                .subtitle
                .as_deref()
                .unwrap()
                .contains("revision 2")
        );
    }

    #[test]
    fn reset_flag_clears_persisted_toml_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shortcuts.toml");

        let (mut core, _) =
            build_core_registry(Some(Box::new(FileStore::toml(&path))), false).unwrap();
        let custom = Shortcut::parse_ascii_for("opt+cmd+j", Platform::MacOs).unwrap();
        let action_ref = ActionRef::new(CTX_APP, "fire_confetti");
        core.set_shortcuts(&action_ref, vec![custom.clone()])
            .unwrap();
        core.save();

        let (reloaded, _) =
            build_core_registry(Some(Box::new(FileStore::toml(&path))), false).unwrap();
        assert_eq!(reloaded.shortcuts_for(&action_ref), vec![custom]);

        assert!(parse_reset_flag([
            "shortcutkit-example".to_string(),
            "--reset".to_string(),
        ]));
        assert!(!parse_reset_flag(["shortcutkit-example".to_string()]));

        let (reset_core, err) =
            build_core_registry(Some(Box::new(FileStore::toml(&path))), true).unwrap();
        assert_eq!(err, None);
        assert_eq!(
            reset_core.shortcuts_for(&action_ref),
            vec![Shortcut::parse_ascii_for("opt+cmd+f", Platform::MacOs).unwrap()]
        );
        let disk = FileStore::toml(&path).load().unwrap();
        assert!(disk.is_empty());
    }
}

use std::collections::BTreeSet;

use gpui_shortcutkit::context::{ContextDescriptor, ContextSpec};
use gpui_shortcutkit::core::define_actions;
use gpui_shortcutkit::shortcut::ShortcutKind;

pub const CTX_APP: &str = "app";
pub const CTX_SIDEBAR: &str = "sidebar";
pub const CTX_CANVAS_SHARED: &str = "canvas.shared";
pub const CTX_CANVAS_SELECT: &str = "canvas.select";
pub const CTX_CANVAS_FILL: &str = "canvas.fill";
pub const CTX_CANVAS_STROKE: &str = "canvas.stroke";
pub const CTX_CANVAS_TEXT: &str = "canvas.text";
pub const CTX_CANVAS_SHAPE: &str = "canvas.shape";
pub const CTX_CANVAS_SELECTION_SHAPE: &str = "canvas.selection.shape";
pub const CTX_CANVAS_SELECTION_TEXT: &str = "canvas.selection.text";
pub const CTX_INSPECTOR: &str = "inspector";
pub const CTX_WIZARD: &str = "wizard";
pub const CTX_GLOBAL: &str = "global";
pub const CTX_CONFLICT_DEMO: &str = "conflict_demo";

define_actions! {
    pub enum AppAction {
        OpenCommandPalette {
            id: "open_command_palette",
            display_name: "Command Palette…",
            defaults: ["cmd+k"],
            allows_key_repeat: false,
            include_in_palette: false,
        },
        ToggleLegend {
            id: "toggle_legend",
            display_name: "Toggle Legend",
            defaults: ["opt+cmd+l"],
            description: "Show or hide the legend in the playground rail",
        },
        FireConfetti {
            id: "fire_confetti",
            display_name: "Fire Confetti",
            defaults: ["opt+cmd+f"],
            description: "Celebrate with a confetti burst on the canvas",
        },
        NewProject {
            id: "new_project",
            display_name: "New Project…",
            defaults: ["cmd+n"],
            description: "Open the new project wizard modal",
        },
        OpenInspector {
            id: "open_inspector",
            display_name: "Show Inspector",
            defaults: ["opt+cmd+i"],
        },
        OpenSettings {
            id: "open_settings",
            display_name: "Settings…",
            defaults: ["cmd+,"],
        },
        OpenDebug {
            id: "open_debug",
            display_name: "Debug Console…",
            defaults: ["opt+cmd+d"],
        },
        OpenShortcutCheatsheet {
            id: "open_shortcut_cheatsheet",
            display_name: "Open Full Keyboard Shortcut Reference Cheatsheet",
            defaults: ["opt+cmd+k, cmd+r"],
            description: "Two-step chord demo action",
        },
        ToggleDiagnosticsOverlay {
            id: "toggle_diagnostics_overlay",
            display_name: "Toggle Diagnostics Overlay",
            defaults: ["opt+cmd+k, cmd+d"],
            description: "Two-step chord sharing the Option-Cmd-K prefix",
        },
    }
}

define_actions! {
    pub enum SidebarAction {
        AddItem {
            id: "add_item",
            display_name: "Add Layer",
            defaults: ["cmd+="],
        },
        RemoveItem {
            id: "remove_item",
            display_name: "Remove Layer",
            defaults: ["cmd+-"],
        },
        FocusItem1 {
            id: "focus_item_1",
            display_name: "Focus Layer #1",
            defaults: ["cmd+1"],
        },
        FocusItem2 {
            id: "focus_item_2",
            display_name: "Focus Layer #2",
            defaults: ["cmd+2"],
        },
        FocusItem3 {
            id: "focus_item_3",
            display_name: "Focus Layer #3",
            defaults: ["cmd+3"],
        },
        SelectNext {
            id: "select_next",
            display_name: "Next Layer",
            defaults: ["j"],
        },
        SelectPrevious {
            id: "select_previous",
            display_name: "Previous Layer",
            defaults: ["k"],
        },
    }
}

define_actions! {
    pub enum CanvasSharedAction {
        RotateRight {
            id: "rotate_right",
            display_name: "Rotate Right",
            kind: ShortcutKind::Continuous,
            defaults: ["opt+scroll-up @0.5"],
            description: "Option-scroll up inside the canvas scroll zone",
        },
        RotateLeft {
            id: "rotate_left",
            display_name: "Rotate Left",
            kind: ShortcutKind::Continuous,
            defaults: ["opt+scroll-down @0.5"],
            description: "Option-scroll down inside the canvas scroll zone",
        },
        AddRectangle {
            id: "add_rectangle",
            display_name: "Add Rectangle",
            defaults: ["r"],
        },
        AddEllipse {
            id: "add_ellipse",
            display_name: "Add Ellipse",
            defaults: ["e"],
        },
        AddText {
            id: "add_text",
            display_name: "Add Text",
            defaults: ["t"],
        },
        DeleteSelected {
            id: "delete_selected",
            display_name: "Delete Selected",
            defaults: ["delete"],
        },
        SelectNextObject {
            id: "select_next_object",
            display_name: "Select Next Object",
            defaults: ["]"],
        },
        SelectPreviousObject {
            id: "select_previous_object",
            display_name: "Select Previous Object",
            defaults: ["["],
        },
    }
}

define_actions! {
    pub enum SelectModeAction {
        Lasso {
            id: "lasso",
            display_name: "Lasso",
            defaults: ["l"],
        },
        Wand {
            id: "wand",
            display_name: "Wand",
            defaults: ["w"],
        },
        Move {
            id: "move",
            display_name: "Move",
            defaults: ["m"],
        },
    }
}

define_actions! {
    pub enum FillModeAction {
        Red {
            id: "apply_red",
            display_name: "Apply Red",
            defaults: ["1"],
        },
        Blue {
            id: "apply_blue",
            display_name: "Apply Blue",
            defaults: ["2"],
        },
        Green {
            id: "apply_green",
            display_name: "Apply Green",
            defaults: ["3"],
        },
    }
}

define_actions! {
    pub enum StrokeModeAction {
        Thin {
            id: "thin",
            display_name: "Thin Stroke",
            defaults: ["1"],
        },
        Medium {
            id: "medium",
            display_name: "Medium Stroke",
            defaults: ["2"],
        },
        Thick {
            id: "thick",
            display_name: "Thick Stroke",
            defaults: ["3"],
        },
    }
}

define_actions! {
    pub enum TextModeAction {
        Serif {
            id: "serif",
            display_name: "Serif",
            defaults: ["s"],
        },
        Sans {
            id: "sans",
            display_name: "Sans",
            defaults: ["a"],
        },
        Mono {
            id: "mono",
            display_name: "Mono",
            defaults: ["o"],
        },
    }
}

define_actions! {
    pub enum ShapeModeAction {
        Square {
            id: "square",
            display_name: "Square",
            defaults: ["q"],
        },
        Circle {
            id: "circle",
            display_name: "Circle",
            defaults: ["c"],
        },
        Triangle {
            id: "triangle",
            display_name: "Triangle",
            defaults: ["g"],
        },
    }
}

define_actions! {
    pub enum ShapeSelectedAction {
        SizeUp {
            id: "size_up",
            display_name: "Size Up",
            defaults: ["="],
        },
        SizeDown {
            id: "size_down",
            display_name: "Size Down",
            defaults: ["-"],
        },
        CycleFill {
            id: "cycle_fill",
            display_name: "Cycle Fill",
            defaults: ["f"],
        },
    }
}

define_actions! {
    pub enum TextSelectedAction {
        FontSizeUp {
            id: "font_size_up",
            display_name: "Font Size Up",
            defaults: ["="],
        },
        FontSizeDown {
            id: "font_size_down",
            display_name: "Font Size Down",
            defaults: ["-"],
        },
        ToggleBold {
            id: "toggle_bold",
            display_name: "Toggle Bold",
            defaults: ["b"],
        },
    }
}

define_actions! {
    pub enum InspectorAction {
        ToggleLock {
            id: "toggle_lock",
            display_name: "Toggle Lock",
            defaults: ["cmd+d"],
        },
        ResetTransform {
            id: "reset_transform",
            display_name: "Reset Transform",
            defaults: ["cmd+r"],
        },
    }
}

define_actions! {
    pub enum WizardAction {
        Next {
            id: "next",
            display_name: "Next Step",
            defaults: ["right"],
        },
        Previous {
            id: "previous",
            display_name: "Previous Step",
            defaults: ["left"],
        },
        Cancel {
            id: "cancel",
            display_name: "Cancel",
            defaults: ["escape"],
        },
        Finish {
            id: "finish",
            display_name: "Next / Finish",
            defaults: ["enter"],
        },
    }
}

define_actions! {
    pub enum GlobalAction {
        OpenCommandPanel {
            id: "open_command_panel",
            display_name: "Open Command Panel",
            defaults: ["ctrl+opt+cmd+p"],
            include_in_palette: false,
        },
        ActivateAndConfetti {
            id: "activate_and_confetti",
            display_name: "Activate + Confetti",
            defaults: ["ctrl+opt+cmd+k"],
        },
    }
}

// Defaults stay empty so initial default-level conflict analysis is clean until seeded.
define_actions! {
    pub enum ConflictDemoAction {
        DuplicateNewProject {
            id: "duplicate_new_project",
            display_name: "Duplicate New Project",
            description: "Seeded to collide with App / New Project",
        },
        PrefixBlocker {
            id: "prefix_blocker",
            display_name: "Prefix Blocker",
            description: "Seeded to block the Option-Cmd-K chord family",
        },
        ShadowedByGlobal {
            id: "shadowed_by_global",
            display_name: "Shadowed by Global",
            description: "Seeded to collide with Global / Activate + Confetti",
        },
    }
}

pub fn build_contexts() -> Vec<ContextDescriptor> {
    vec![
        ContextSpec::local::<AppAction>(CTX_APP)
            .display_name("Application")
            .build(),
        ContextSpec::local::<SidebarAction>(CTX_SIDEBAR)
            .display_name("Sidebar")
            .build(),
        ContextSpec::local::<CanvasSharedAction>(CTX_CANVAS_SHARED)
            .display_name("Canvas / Shared")
            .build(),
        ContextSpec::local::<SelectModeAction>(CTX_CANVAS_SELECT)
            .display_name("Canvas / Select")
            .build(),
        ContextSpec::local::<FillModeAction>(CTX_CANVAS_FILL)
            .display_name("Canvas / Fill")
            .build(),
        ContextSpec::local::<StrokeModeAction>(CTX_CANVAS_STROKE)
            .display_name("Canvas / Stroke")
            .build(),
        ContextSpec::local::<TextModeAction>(CTX_CANVAS_TEXT)
            .display_name("Canvas / Text")
            .build(),
        ContextSpec::local::<ShapeModeAction>(CTX_CANVAS_SHAPE)
            .display_name("Canvas / Shape")
            .build(),
        ContextSpec::local::<ShapeSelectedAction>(CTX_CANVAS_SELECTION_SHAPE)
            .display_name("Canvas / Selection / Shape")
            .build(),
        ContextSpec::local::<TextSelectedAction>(CTX_CANVAS_SELECTION_TEXT)
            .display_name("Canvas / Selection / Text")
            .build(),
        ContextSpec::local::<InspectorAction>(CTX_INSPECTOR)
            .display_name("Inspector")
            .build(),
        ContextSpec::local::<WizardAction>(CTX_WIZARD)
            .display_name("Wizard")
            .include_in_settings(false)
            .build(),
        ContextSpec::global::<GlobalAction>(CTX_GLOBAL)
            .display_name("Global")
            .build(),
        ContextSpec::local::<ConflictDemoAction>(CTX_CONFLICT_DEMO)
            .display_name("Conflict Demo")
            .build(),
    ]
}

pub fn build_mutually_exclusive_groups() -> Vec<BTreeSet<String>> {
    let modes = [
        CTX_CANVAS_SELECT,
        CTX_CANVAS_FILL,
        CTX_CANVAS_STROKE,
        CTX_CANVAS_TEXT,
        CTX_CANVAS_SHAPE,
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let selections = [CTX_CANVAS_SELECTION_SHAPE, CTX_CANVAS_SELECTION_TEXT]
        .into_iter()
        .map(String::from)
        .collect();

    let mut groups = vec![modes, selections];

    // Pairwise sets keep non-wizard contexts able to report conflicts against each other.
    for other in [
        CTX_APP,
        CTX_SIDEBAR,
        CTX_CANVAS_SHARED,
        CTX_CANVAS_SELECT,
        CTX_CANVAS_FILL,
        CTX_CANVAS_STROKE,
        CTX_CANVAS_TEXT,
        CTX_CANVAS_SHAPE,
        CTX_CANVAS_SELECTION_SHAPE,
        CTX_CANVAS_SELECTION_TEXT,
        CTX_INSPECTOR,
    ] {
        groups.push(
            [CTX_WIZARD.to_string(), other.to_string()]
                .into_iter()
                .collect(),
        );
    }

    groups
}

pub mod conflicts;
pub mod hud;
pub mod key_bindings_view;
pub mod legend;
pub mod preferences;
pub mod recorder;
pub mod row;
pub mod scope_policy;

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme;
use shortcutkit_core::shortcut::{Platform, Shortcut};

pub use crate::kbd::shortcut_kbd_elements;

pub use conflicts::{
    ConflictPopover, ConflictStripe, describe_conflict, highest_conflict_severity,
};
pub use hud::{
    ActiveHintToast, HintHUDOptions, HintHUDPlacement, HintHUDPresentation, HintPolicyGate,
    HintToastContext, HintToastRenderer, ShortcutHintContainerStyle, ShortcutHintOverlay,
    ShortcutHintPresenter, ShortcutHintSize, ShortcutHintToastStyle,
};
pub use key_bindings_view::{
    ContextLayout, ContextPickerEvent, ContextPickerItem, ContextPickerView,
    KeyBindingsPresentation, KeyBindingsView,
};
pub use legend::{
    KeyBindingsLegendView, LegendAppearance, LegendColumns, LegendEntryLayout, LegendLabelWidth,
    LegendOptions, LegendShortcutStyle, LegendSize, LegendStyle, filter_legend_bindings,
    resolved_entry_label,
};
pub use preferences::{HintPreferencesView, ShortcutPreferencesView};
pub use recorder::{RecorderEvent, ScopedShortcutRecorder};
pub use row::{KeyBindingsStyle, ShortcutBindingEditor, ShortcutRowView};
pub use scope_policy::ScopePolicy;

pub(crate) fn render_shortcut_sequence(
    shortcut: &Shortcut,
    platform: Platform,
    cx: &App,
) -> AnyElement {
    let items = shortcut_kbd_elements(shortcut, platform);
    let separator_color = cx.theme().muted_foreground;
    let mut row = div().flex().flex_row().items_center().gap_1();
    for (idx, item) in items.into_iter().enumerate() {
        if idx > 0 {
            row = row.child(div().text_xs().text_color(separator_color).child("then"));
        }
        row = row.child(item);
    }
    row.into_any_element()
}

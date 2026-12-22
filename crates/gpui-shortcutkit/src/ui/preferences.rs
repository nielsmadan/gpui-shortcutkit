use std::time::Duration;

use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    Subscription, Window, div,
};
use gpui_component::switch::Switch;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::{ActiveTheme, Sizable, h_flex, v_flex};
use shortcutkit_core::persistence::HintPolicy;

use crate::registry::GpuiShortcutRegistry;
use crate::ui::key_bindings_view::{KeyBindingsPresentation, KeyBindingsView};
use crate::ui::row::KeyBindingsStyle;

const DEFAULT_TIMEOUT_SECS: u64 = 300;

fn policy_presets(current: HintPolicy) -> [HintPolicy; 3] {
    let timeout = match current {
        HintPolicy::Timeout(dur) => dur,
        _ => Duration::from_secs(DEFAULT_TIMEOUT_SECS),
    };
    [
        HintPolicy::Always,
        HintPolicy::OncePerSession,
        HintPolicy::Timeout(timeout),
    ]
}

fn policy_label(policy: HintPolicy) -> String {
    match policy {
        HintPolicy::Always => "Always".to_string(),
        HintPolicy::OncePerSession => "Once per session".to_string(),
        HintPolicy::Timeout(dur) => {
            let secs = dur.as_secs();
            if secs > 0 && secs.is_multiple_of(60) && dur.subsec_nanos() == 0 {
                format!("Every {} min", secs / 60)
            } else {
                format!("Every {secs} s")
            }
        }
    }
}

pub struct HintPreferencesView {
    registry: Entity<GpuiShortcutRegistry>,
    _observe_sub: Subscription,
}

impl HintPreferencesView {
    pub fn new(registry: Entity<GpuiShortcutRegistry>, cx: &mut Context<Self>) -> Self {
        let observe_sub = cx.observe(&registry, |_, _, cx| cx.notify());
        Self {
            registry,
            _observe_sub: observe_sub,
        }
    }

    pub fn registry(&self) -> &Entity<GpuiShortcutRegistry> {
        &self.registry
    }
}

impl Render for HintPreferencesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (hints_enabled, hint_frequency) = {
            let reg = self.registry.read(cx);
            (reg.hints_enabled(), reg.hint_frequency())
        };
        let presets = policy_presets(hint_frequency);
        let selected_idx = match hint_frequency {
            HintPolicy::Always => 0,
            HintPolicy::OncePerSession => 1,
            HintPolicy::Timeout(_) => 2,
        };
        let registry_for_switch = self.registry.clone();
        let registry_for_tabs = self.registry.clone();
        let entity_id = cx.entity_id();
        let fg = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;

        let mut bar = TabBar::new(("shortcutkit-hint-frequency", entity_id))
            .segmented()
            .small()
            .selected_index(selected_idx)
            .on_click(move |index, _, cx| {
                if !hints_enabled {
                    return;
                }
                if let Some(&policy) = presets.get(*index) {
                    registry_for_tabs.update(cx, |reg, cx| {
                        reg.set_hint_frequency(policy, cx);
                    });
                }
            });
        for (idx, preset) in presets.into_iter().enumerate() {
            bar = bar.child(
                Tab::new()
                    .debug_selector(move || format!("shortcutkit-hint-frequency-tab-{idx}"))
                    .disabled(!hints_enabled)
                    .label(policy_label(preset)),
            );
        }

        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(div().text_sm().text_color(fg).child("Shortcut hints"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Show keyboard shortcut hints after clicking actions."),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "shortcutkit-hints-enabled-switch".to_string())
                            .child(
                                Switch::new(("shortcutkit-hints-enabled", entity_id))
                                    .checked(hints_enabled)
                                    .accessibility_label("Show shortcut hints")
                                    .on_change(move |checked, _, cx| {
                                        registry_for_switch.update(cx, |reg, cx| {
                                            reg.set_hints_enabled(*checked, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .text_sm()
                            .text_color(if hints_enabled { fg } else { muted })
                            .child("Hint frequency"),
                    )
                    .child(bar),
            )
    }
}

pub struct ShortcutPreferencesView {
    hint_preferences: Entity<HintPreferencesView>,
    key_bindings: Entity<KeyBindingsView>,
}

impl ShortcutPreferencesView {
    pub fn new(
        registry: Entity<GpuiShortcutRegistry>,
        presentation: KeyBindingsPresentation,
        style: KeyBindingsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint_preferences = cx.new(|cx| HintPreferencesView::new(registry.clone(), cx));
        let key_bindings =
            cx.new(|cx| KeyBindingsView::new(registry, None, presentation, style, window, cx));
        Self {
            hint_preferences,
            key_bindings,
        }
    }

    pub fn hint_preferences(&self) -> &Entity<HintPreferencesView> {
        &self.hint_preferences
    }

    pub fn key_bindings(&self) -> &Entity<KeyBindingsView> {
        &self.key_bindings
    }
}

impl Render for ShortcutPreferencesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .gap_4()
            .child(self.hint_preferences.clone())
            .child(div().w_full().border_b_1().border_color(cx.theme().border))
            .child(div().flex_1().min_h_0().child(self.key_bindings.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_presets_preserve_custom_timeout_and_format_labels() {
        let default_presets = policy_presets(HintPolicy::Always);
        assert_eq!(
            default_presets[2],
            HintPolicy::Timeout(Duration::from_secs(300))
        );
        assert_eq!(policy_label(default_presets[2]), "Every 5 min");

        let custom_60 = HintPolicy::Timeout(Duration::from_secs(60));
        let presets_60 = policy_presets(custom_60);
        assert_eq!(presets_60[2], custom_60);
        assert_eq!(policy_label(presets_60[2]), "Every 1 min");

        let custom_90 = HintPolicy::Timeout(Duration::from_secs(90));
        let presets_90 = policy_presets(custom_90);
        assert_eq!(presets_90[2], custom_90);
        assert_eq!(policy_label(presets_90[2]), "Every 90 s");
    }
}

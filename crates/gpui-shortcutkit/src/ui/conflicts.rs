use gpui::{
    Anchor, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::popover::Popover;
use gpui_component::{ActiveTheme, Sizable, v_flex};
use shortcutkit_core::conflicts::{Conflict, ConflictSeverity, Occurrence, UnsupportedReason};
use shortcutkit_core::shortcut::{KeyboardLayoutFamily, Platform};

pub fn highest_conflict_severity(conflicts: &[Conflict]) -> Option<ConflictSeverity> {
    conflicts.iter().map(Conflict::severity).max()
}

fn format_occurrence(occurrence: &Occurrence) -> String {
    format!("{}.{}", occurrence.context_id, occurrence.action_id)
}

pub fn describe_conflict(conflict: &Conflict, platform: Platform) -> String {
    match conflict {
        Conflict::Duplicate { occurrences } => {
            let shortcut = occurrences
                .first()
                .map(|occ| occ.shortcut.display_string(platform))
                .unwrap_or_default();
            let targets = occurrences
                .iter()
                .map(format_occurrence)
                .collect::<Vec<_>>()
                .join(", ");
            format!("Duplicate shortcut {shortcut} shared by: {targets}.")
        }
        Conflict::UnreachablePrefix { blocker, blocked } => format!(
            "Unreachable prefix: {} ({}) blocks {} ({}).",
            format_occurrence(blocker),
            blocker.shortcut.display_string(platform),
            format_occurrence(blocked),
            blocked.shortcut.display_string(platform),
        ),
        Conflict::SystemShared { action } => format!(
            "Shared with system shortcut {}.",
            action.shortcut.display_string(platform)
        ),
        Conflict::MenuCollision {
            action,
            menu_item_title,
        } => format!(
            "Collides with menu item \"{menu_item_title}\" ({}).",
            action.shortcut.display_string(platform)
        ),
        Conflict::ShadowedByGlobal { global, .. } => format!(
            "Shadowed by global shortcut {} ({}).",
            format_occurrence(global),
            global.shortcut.display_string(platform)
        ),
        Conflict::UnsupportedInScope { occurrence, reason } => {
            let display = occurrence.shortcut.display_string(platform);
            let detail = match reason {
                UnsupportedReason::MultiStepInGlobal => "multi-step chords are not supported",
                UnsupportedReason::ContinuousInGlobal => "continuous triggers are not supported",
                UnsupportedReason::NonKeyTriggerInGlobal => "only keyboard triggers are supported",
                UnsupportedReason::UnsupportedModifierInGlobal => {
                    "the Fn modifier is not supported"
                }
                UnsupportedReason::UnsupportedKeyInGlobal => "this key is not supported",
            };
            format!("{display} is unsupported in global scope: {detail}.")
        }
        Conflict::LayoutExclusiveKey { occurrence, layout } => {
            let layout_name = match layout {
                KeyboardLayoutFamily::Iso => "ISO",
                KeyboardLayoutFamily::Jis => "JIS",
            };
            format!(
                "{} uses a key exclusive to {layout_name} keyboard layouts.",
                occurrence.shortcut.display_string(platform)
            )
        }
    }
}

#[derive(IntoElement)]
pub struct ConflictStripe {
    severity: Option<ConflictSeverity>,
}

impl ConflictStripe {
    pub fn new(severity: Option<ConflictSeverity>) -> Self {
        Self { severity }
    }

    pub fn from_conflicts(conflicts: &[Conflict]) -> Self {
        Self::new(highest_conflict_severity(conflicts))
    }
}

impl RenderOnce for ConflictStripe {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = match self.severity {
            Some(ConflictSeverity::Error) => cx.theme().danger,
            Some(ConflictSeverity::Warning) => cx.theme().warning,
            None => cx.theme().transparent,
        };
        div()
            .w(px(3.))
            .min_h(px(20.))
            .self_stretch()
            .rounded_full()
            .bg(color)
    }
}

pub(crate) fn format_conflict_summary(severity: ConflictSeverity, count: usize) -> String {
    match (severity, count) {
        (ConflictSeverity::Error, 1) => "1 shortcut conflict".to_string(),
        (ConflictSeverity::Error, n) => format!("{n} shortcut conflicts"),
        (ConflictSeverity::Warning, 1) => "1 shortcut warning".to_string(),
        (ConflictSeverity::Warning, n) => format!("{n} shortcut warnings"),
    }
}

#[derive(IntoElement)]
pub struct ConflictPopover {
    id: ElementId,
    conflicts: Vec<Conflict>,
    platform: Platform,
    accessibility_label: Option<SharedString>,
}

impl ConflictPopover {
    pub fn new(id: impl Into<ElementId>, conflicts: Vec<Conflict>) -> Self {
        Self {
            id: id.into(),
            conflicts,
            platform: Platform::current(),
            accessibility_label: None,
        }
    }

    pub fn platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }
}

impl RenderOnce for ConflictPopover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(severity) = highest_conflict_severity(&self.conflicts) else {
            return div().into_any_element();
        };
        let count = self.conflicts.len();
        let label = if severity == ConflictSeverity::Error {
            format!("! {count}")
        } else {
            format!("⚠ {count}")
        };
        let trigger_a11y_label: SharedString = self
            .accessibility_label
            .unwrap_or_else(|| format_conflict_summary(severity, count).into());
        let list_label = if severity == ConflictSeverity::Error {
            "Shortcut conflicts"
        } else {
            "Shortcut warnings"
        };
        let tooltip = if severity == ConflictSeverity::Error {
            "Show shortcut conflicts"
        } else {
            "Show shortcut warnings"
        };
        let is_open_state = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| false);
        let is_open = *is_open_state.read(cx);

        let mut trigger = Button::new((self.id.clone(), "trigger"))
            .xsmall()
            .compact()
            .label(label)
            .accessibility_label(trigger_a11y_label)
            .aria_expanded(is_open)
            .tooltip(tooltip);
        trigger = match severity {
            ConflictSeverity::Error => trigger.danger(),
            ConflictSeverity::Warning => trigger.warning(),
        };

        let items: Vec<(ConflictSeverity, String)> = self
            .conflicts
            .iter()
            .map(|conflict| {
                (
                    conflict.severity(),
                    describe_conflict(conflict, self.platform),
                )
            })
            .collect();
        let error_color = cx.theme().danger;
        let warning_color = cx.theme().warning;
        let text_color = cx.theme().popover_foreground;
        let popover_id = self.id.clone();

        Popover::new(self.id)
            .anchor(Anchor::TopRight)
            .on_open_change(move |open, _, cx| {
                is_open_state.update(cx, |state, cx| {
                    if *state != *open {
                        *state = *open;
                        cx.notify();
                    }
                });
            })
            .trigger(trigger)
            .content(move |_, _, _| {
                let mut list = v_flex()
                    .id((popover_id.clone(), "list"))
                    .role(Role::List)
                    .aria_label(list_label)
                    .gap_2()
                    .max_w(px(320.));
                for (index, (item_severity, description)) in items.iter().enumerate() {
                    let dot_color = match item_severity {
                        ConflictSeverity::Error => error_color,
                        ConflictSeverity::Warning => warning_color,
                    };
                    list = list.child(
                        div()
                            .id((
                                popover_id.clone(),
                                SharedString::from(format!("item-{index}")),
                            ))
                            .role(Role::ListItem)
                            .aria_label(description.clone())
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .mt(px(5.))
                                    .w(px(6.))
                                    .h(px(6.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(dot_color),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(text_color)
                                    .child(description.clone()),
                            ),
                    );
                }
                list
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shortcutkit_core::shortcut::Shortcut;

    fn sc(raw: &str) -> Shortcut {
        Shortcut::parse_ascii_for(raw, Platform::MacOs).unwrap()
    }

    #[test]
    fn describes_all_conflict_variants_and_picks_highest_severity() {
        let duplicate = Conflict::Duplicate {
            occurrences: vec![
                Occurrence::new("app", "open", sc("cmd+k")),
                Occurrence::new("app", "search", sc("cmd+k")),
            ],
        };
        let system = Conflict::SystemShared {
            action: Occurrence::new("app", "spot", sc("cmd+space")),
        };
        let prefix = Conflict::UnreachablePrefix {
            blocker: Occurrence::new("app", "short", sc("opt+cmd+k")),
            blocked: Occurrence::new("app", "chord", sc("opt+cmd+k, cmd+r")),
        };
        let menu = Conflict::MenuCollision {
            action: Occurrence::new("app", "save", sc("cmd+s")),
            menu_item_title: "Save".to_string(),
        };
        let shadowed = Conflict::ShadowedByGlobal {
            local: Occurrence::new("canvas", "run", sc("cmd+r")),
            global: Occurrence::new("global", "run", sc("cmd+r")),
        };
        let unsupported = Conflict::UnsupportedInScope {
            occurrence: Occurrence::new("global", "chord", sc("opt+cmd+k, cmd+r")),
            reason: UnsupportedReason::MultiStepInGlobal,
        };
        let layout = Conflict::LayoutExclusiveKey {
            occurrence: Occurrence::new("app", "iso", sc("iso-section")),
            layout: KeyboardLayoutFamily::Iso,
        };

        assert_eq!(
            highest_conflict_severity(std::slice::from_ref(&system)),
            Some(ConflictSeverity::Warning)
        );
        assert_eq!(
            highest_conflict_severity(&[system.clone(), duplicate.clone()]),
            Some(ConflictSeverity::Error)
        );
        assert_eq!(highest_conflict_severity(&[]), None);

        assert!(describe_conflict(&duplicate, Platform::MacOs).contains("app.open"));
        assert!(describe_conflict(&prefix, Platform::MacOs).contains("Unreachable prefix"));
        assert!(describe_conflict(&system, Platform::MacOs).contains("system shortcut"));
        assert!(describe_conflict(&menu, Platform::MacOs).contains("\"Save\""));
        assert!(describe_conflict(&shadowed, Platform::MacOs).contains("global.run"));
        assert!(describe_conflict(&unsupported, Platform::MacOs).contains("multi-step"));
        assert!(describe_conflict(&layout, Platform::MacOs).contains("ISO"));
    }

    #[test]
    fn formats_singular_and_plural_conflict_summaries() {
        assert_eq!(
            format_conflict_summary(ConflictSeverity::Error, 1),
            "1 shortcut conflict"
        );
        assert_eq!(
            format_conflict_summary(ConflictSeverity::Error, 3),
            "3 shortcut conflicts"
        );
        assert_eq!(
            format_conflict_summary(ConflictSeverity::Warning, 1),
            "1 shortcut warning"
        );
        assert_eq!(
            format_conflict_summary(ConflictSeverity::Warning, 2),
            "2 shortcut warnings"
        );
    }
}

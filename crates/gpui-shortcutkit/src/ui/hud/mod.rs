pub mod presenter;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::Hsla;
use shortcutkit_core::action::ActionRef;
use shortcutkit_core::persistence::HintPolicy;

pub use presenter::{
    ActiveHintToast, HintToastRenderer, ShortcutHintOverlay, ShortcutHintPresenter,
};

pub struct HintPolicyGate {
    shown: HashMap<ActionRef, Instant>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Default for HintPolicyGate {
    fn default() -> Self {
        Self::new()
    }
}

impl HintPolicyGate {
    pub fn new() -> Self {
        Self::with_clock(Instant::now)
    }

    pub fn with_clock(now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            shown: HashMap::new(),
            now: Box::new(now),
        }
    }

    pub fn should_show(&self, action: &ActionRef, policy: HintPolicy) -> bool {
        match policy {
            HintPolicy::Always => true,
            HintPolicy::OncePerSession => !self.shown.contains_key(action),
            HintPolicy::Timeout(window) => match self.shown.get(action) {
                None => true,
                Some(&last) => (self.now)().saturating_duration_since(last) >= window,
            },
        }
    }

    pub fn mark_shown(&mut self, action: ActionRef) {
        self.shown.insert(action, (self.now)());
    }

    pub fn has_shown(&self, action: &ActionRef) -> bool {
        self.shown.contains_key(action)
    }

    pub fn reset(&mut self) {
        self.shown.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HintHUDPlacement {
    TopLeading,
    Top,
    #[default]
    TopTrailing,
    Leading,
    Center,
    Trailing,
    BottomLeading,
    Bottom,
    BottomTrailing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HintHUDPresentation {
    #[default]
    View,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HintHUDOptions {
    pub placement: HintHUDPlacement,
    pub presentation: HintHUDPresentation,
    pub duration: Duration,
}

impl Default for HintHUDOptions {
    fn default() -> Self {
        Self {
            placement: HintHUDPlacement::TopTrailing,
            presentation: HintHUDPresentation::View,
            duration: Duration::from_secs(2),
        }
    }
}

impl HintHUDOptions {
    pub fn with_placement(mut self, placement: HintHUDPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn with_presentation(mut self, presentation: HintHUDPresentation) -> Self {
        self.presentation = presentation;
        self
    }

    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShortcutHintSize {
    #[default]
    Automatic,
    Small,
    Medium,
    Large,
    ExtraLarge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ShortcutHintMetrics {
    pub font_size: f32,
    pub horizontal_padding: f32,
    pub vertical_padding: f32,
    pub corner_radius: f32,
}

impl ShortcutHintSize {
    pub(crate) fn metrics(self) -> ShortcutHintMetrics {
        match self {
            Self::Automatic => ShortcutHintMetrics {
                font_size: 13.0,
                horizontal_padding: 12.0,
                vertical_padding: 8.0,
                corner_radius: 8.0,
            },
            Self::Small => ShortcutHintMetrics {
                font_size: 11.0,
                horizontal_padding: 10.0,
                vertical_padding: 6.0,
                corner_radius: 6.0,
            },
            Self::Medium => ShortcutHintMetrics {
                font_size: 13.0,
                horizontal_padding: 12.0,
                vertical_padding: 8.0,
                corner_radius: 8.0,
            },
            Self::Large => ShortcutHintMetrics {
                font_size: 15.0,
                horizontal_padding: 14.0,
                vertical_padding: 10.0,
                corner_radius: 10.0,
            },
            Self::ExtraLarge => ShortcutHintMetrics {
                font_size: 17.0,
                horizontal_padding: 16.0,
                vertical_padding: 12.0,
                corner_radius: 12.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShortcutHintContainerStyle {
    #[default]
    RoundedRectangle,
    Capsule,
    Rectangle,
    None,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShortcutHintToastStyle {
    pub size: ShortcutHintSize,
    pub font_size: Option<f32>,
    pub text_color: Option<Hsla>,
    pub background_color: Option<Hsla>,
    pub container: ShortcutHintContainerStyle,
}

impl ShortcutHintToastStyle {
    pub fn with_size(mut self, size: ShortcutHintSize) -> Self {
        self.size = size;
        self
    }

    pub fn with_font_size(mut self, font_size: f32) -> Self {
        self.font_size = Some(font_size);
        self
    }

    pub fn with_text_color(mut self, text_color: Hsla) -> Self {
        self.text_color = Some(text_color);
        self
    }

    pub fn with_background_color(mut self, background_color: Hsla) -> Self {
        self.background_color = Some(background_color);
        self
    }

    pub fn with_container(mut self, container: ShortcutHintContainerStyle) -> Self {
        self.container = container;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HintToastContext {
    pub action_name: String,
    pub shortcut: String,
    pub text: String,
}

impl HintToastContext {
    pub fn new(action_name: impl Into<String>, shortcut: impl Into<String>) -> Self {
        let action_name = action_name.into();
        let shortcut = shortcut.into();
        let text = format!("Tip: {action_name} is bound to {shortcut}");
        Self {
            action_name,
            shortcut,
            text,
        }
    }

    pub fn with_text(
        action_name: impl Into<String>,
        shortcut: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            action_name: action_name.into(),
            shortcut: shortcut.into(),
            text: text.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn hint_policy_gate_enforces_always_once_per_session_and_timeout_per_action() {
        let start = Instant::now();
        let clock = Arc::new(Mutex::new(start));
        let clock_for_gate = Arc::clone(&clock);
        let mut gate = HintPolicyGate::with_clock(move || *clock_for_gate.lock().unwrap());

        let copy = ActionRef::new("editor", "copy");
        let paste = ActionRef::new("editor", "paste");

        assert!(gate.should_show(&copy, HintPolicy::Always));
        assert!(gate.should_show(&copy, HintPolicy::OncePerSession));
        assert!(gate.should_show(&copy, HintPolicy::Timeout(Duration::from_secs(60))));

        gate.mark_shown(copy.clone());

        assert!(gate.should_show(&copy, HintPolicy::Always));
        assert!(!gate.should_show(&copy, HintPolicy::OncePerSession));
        assert!(gate.should_show(&paste, HintPolicy::OncePerSession));
        assert!(!gate.should_show(&copy, HintPolicy::Timeout(Duration::from_secs(60))));

        *clock.lock().unwrap() = start + Duration::from_secs(59);
        assert!(!gate.should_show(&copy, HintPolicy::Timeout(Duration::from_secs(60))));

        *clock.lock().unwrap() = start + Duration::from_secs(60);
        assert!(gate.should_show(&copy, HintPolicy::Timeout(Duration::from_secs(60))));
        assert!(!gate.should_show(&copy, HintPolicy::OncePerSession));

        gate.reset();
        assert!(gate.should_show(&copy, HintPolicy::OncePerSession));
    }

    #[test]
    fn hint_toast_context_formats_default_tip_text() {
        let ctx = HintToastContext::new("Save", "⌘S");
        assert_eq!(ctx.action_name, "Save");
        assert_eq!(ctx.shortcut, "⌘S");
        assert_eq!(ctx.text, "Tip: Save is bound to ⌘S");
    }
}

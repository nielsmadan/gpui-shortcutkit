use gpui::{AnyElement, IntoElement};
use gpui_component::kbd::Kbd;
use shortcutkit_core::shortcut::{KeyCode, Platform, Shortcut, Step, StepKind};

use crate::keystroke::step_to_keystroke;

fn step_to_kbd(step: &Step, platform: Platform) -> Kbd {
    let use_native_kbd = platform == Platform::current()
        && matches!(
            &step.kind,
            StepKind::Key(key)
                if !matches!(
                    key,
                    KeyCode::Delete
                        | KeyCode::IsoSection
                        | KeyCode::JisYen
                        | KeyCode::JisUnderscore
                        | KeyCode::JisKeypadComma
                        | KeyCode::JisEisu
                        | KeyCode::JisKana
                        | KeyCode::Named(_)
                )
        );
    if use_native_kbd && let Some(keystroke) = step_to_keystroke(step) {
        return Kbd::new(keystroke);
    }
    Kbd::label(step.display_string(platform))
}

pub fn shortcut_kbd_elements(shortcut: &Shortcut, platform: Platform) -> Vec<AnyElement> {
    match shortcut {
        Shortcut::Discrete(discrete) => discrete
            .steps()
            .iter()
            .map(|step| step_to_kbd(step, platform).into_any_element())
            .collect(),
        Shortcut::Continuous(continuous) => {
            vec![Kbd::label(continuous.display_string(platform)).into_any_element()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_kbd_elements_emits_one_element_per_step_or_continuous() {
        let single = Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let chord = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        let continuous = Shortcut::parse_ascii_for("opt+scroll-up @0.5", Platform::MacOs).unwrap();

        assert_eq!(shortcut_kbd_elements(&single, Platform::MacOs).len(), 1);
        assert_eq!(shortcut_kbd_elements(&chord, Platform::MacOs).len(), 2);
        assert_eq!(shortcut_kbd_elements(&continuous, Platform::MacOs).len(), 1);
    }
}

use gpui::{KeyContext, Window};
use shortcutkit_core::shortcut::{KeyCode, Step, StepKind};

pub const DEFAULT_TEXT_INPUT_CONTEXTS: &[&str] = &["Input", "Editor"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusGateConfig {
    pub text_input_contexts: Vec<String>,
}

impl Default for FocusGateConfig {
    fn default() -> Self {
        Self {
            text_input_contexts: DEFAULT_TEXT_INPUT_CONTEXTS
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
        }
    }
}

impl FocusGateConfig {
    pub fn matches_context_id(&self, context_id: &str) -> bool {
        self.text_input_contexts
            .iter()
            .any(|name| name.eq_ignore_ascii_case(context_id))
    }
}

pub fn is_text_input_context(context_stack: &[KeyContext], config: &FocusGateConfig) -> bool {
    context_stack.iter().any(|context| {
        config
            .text_input_contexts
            .iter()
            .any(|key| context.contains(key))
    })
}

pub fn is_text_input_focused(window: &Window, config: &FocusGateConfig) -> bool {
    is_text_input_context(&window.context_stack(), config)
}

pub fn is_standard_text_editing_shortcut(step: &Step) -> bool {
    let StepKind::Key(KeyCode::Char(ch)) = &step.kind else {
        return false;
    };
    let mods = step.modifiers;
    if !mods.has_command_or_control() || mods.alt || mods.function {
        return false;
    }
    match ch.to_ascii_lowercase() {
        'a' | 'c' | 'v' | 'x' => !mods.shift,
        'z' => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shortcutkit_core::shortcut::Platform;

    #[test]
    fn detects_default_and_custom_text_input_contexts() {
        let config = FocusGateConfig::default();
        let input = KeyContext::parse("Input").unwrap();
        let editor = KeyContext::parse("Editor mode=insert").unwrap();
        let canvas = KeyContext::parse("Canvas").unwrap();

        assert!(is_text_input_context(&[canvas.clone(), input], &config));
        assert!(is_text_input_context(&[editor], &config));
        assert!(!is_text_input_context(&[canvas], &config));

        let custom = FocusGateConfig {
            text_input_contexts: vec!["SearchField".to_string()],
        };
        let search = KeyContext::parse("SearchField").unwrap();
        assert!(is_text_input_context(&[search], &custom));
        assert!(!is_text_input_context(
            &[KeyContext::parse("Input").unwrap()],
            &custom
        ));
    }

    #[test]
    fn identifies_standard_text_editing_shortcuts() {
        for raw in [
            "cmd+a",
            "cmd+c",
            "cmd+v",
            "cmd+x",
            "cmd+z",
            "shift+cmd+z",
            "ctrl+c",
            "ctrl+shift+z",
        ] {
            let step = Step::parse_ascii_for(raw, Platform::MacOs).unwrap();
            assert!(
                is_standard_text_editing_shortcut(&step),
                "expected standard editing shortcut for {raw}"
            );
        }

        for raw in ["cmd+k", "shift+cmd+c", "opt+cmd+c", "a", "escape"] {
            let step = Step::parse_ascii_for(raw, Platform::MacOs).unwrap();
            assert!(
                !is_standard_text_editing_shortcut(&step),
                "did not expect standard editing shortcut for {raw}"
            );
        }
    }
}

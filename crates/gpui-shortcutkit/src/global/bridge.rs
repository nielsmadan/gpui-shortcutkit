use global_hotkey::hotkey::{Code, HotKey, Modifiers as GlobalModifiers};
use shortcutkit_core::shortcut::{KeyCode, Modifiers, Shortcut, StepKind};

pub fn modifiers_to_global(modifiers: Modifiers) -> Option<GlobalModifiers> {
    if modifiers.function {
        return None;
    }

    let mut out = GlobalModifiers::empty();
    if modifiers.control {
        out |= GlobalModifiers::CONTROL;
    }
    if modifiers.alt {
        out |= GlobalModifiers::ALT;
    }
    if modifiers.shift {
        out |= GlobalModifiers::SHIFT;
    }
    if modifiers.platform {
        out |= GlobalModifiers::META;
    }
    Some(out)
}

pub fn key_code_to_global(key: &KeyCode) -> Option<Code> {
    let code = match key {
        KeyCode::Char(c) => match c {
            'a' => Code::KeyA,
            'b' => Code::KeyB,
            'c' => Code::KeyC,
            'd' => Code::KeyD,
            'e' => Code::KeyE,
            'f' => Code::KeyF,
            'g' => Code::KeyG,
            'h' => Code::KeyH,
            'i' => Code::KeyI,
            'j' => Code::KeyJ,
            'k' => Code::KeyK,
            'l' => Code::KeyL,
            'm' => Code::KeyM,
            'n' => Code::KeyN,
            'o' => Code::KeyO,
            'p' => Code::KeyP,
            'q' => Code::KeyQ,
            'r' => Code::KeyR,
            's' => Code::KeyS,
            't' => Code::KeyT,
            'u' => Code::KeyU,
            'v' => Code::KeyV,
            'w' => Code::KeyW,
            'x' => Code::KeyX,
            'y' => Code::KeyY,
            'z' => Code::KeyZ,
            '0' => Code::Digit0,
            '1' => Code::Digit1,
            '2' => Code::Digit2,
            '3' => Code::Digit3,
            '4' => Code::Digit4,
            '5' => Code::Digit5,
            '6' => Code::Digit6,
            '7' => Code::Digit7,
            '8' => Code::Digit8,
            '9' => Code::Digit9,
            '`' => Code::Backquote,
            '-' => Code::Minus,
            '=' => Code::Equal,
            '[' => Code::BracketLeft,
            ']' => Code::BracketRight,
            '\\' => Code::Backslash,
            ';' => Code::Semicolon,
            '\'' => Code::Quote,
            ',' => Code::Comma,
            '.' => Code::Period,
            '/' => Code::Slash,
            _ => return None,
        },
        KeyCode::Enter => Code::Enter,
        KeyCode::Tab => Code::Tab,
        KeyCode::Space => Code::Space,
        KeyCode::Backspace => Code::Backspace,
        KeyCode::Delete => Code::Delete,
        KeyCode::Escape => Code::Escape,
        KeyCode::Up => Code::ArrowUp,
        KeyCode::Down => Code::ArrowDown,
        KeyCode::Left => Code::ArrowLeft,
        KeyCode::Right => Code::ArrowRight,
        KeyCode::Home => Code::Home,
        KeyCode::End => Code::End,
        KeyCode::PageUp => Code::PageUp,
        KeyCode::PageDown => Code::PageDown,
        KeyCode::Function(1) => Code::F1,
        KeyCode::Function(2) => Code::F2,
        KeyCode::Function(3) => Code::F3,
        KeyCode::Function(4) => Code::F4,
        KeyCode::Function(5) => Code::F5,
        KeyCode::Function(6) => Code::F6,
        KeyCode::Function(7) => Code::F7,
        KeyCode::Function(8) => Code::F8,
        KeyCode::Function(9) => Code::F9,
        KeyCode::Function(10) => Code::F10,
        KeyCode::Function(11) => Code::F11,
        KeyCode::Function(12) => Code::F12,
        KeyCode::Function(13) => Code::F13,
        KeyCode::Function(14) => Code::F14,
        KeyCode::Function(15) => Code::F15,
        KeyCode::Function(16) => Code::F16,
        KeyCode::Function(17) => Code::F17,
        KeyCode::Function(18) => Code::F18,
        KeyCode::Function(19) => Code::F19,
        KeyCode::Function(20) => Code::F20,
        KeyCode::Function(_)
        | KeyCode::IsoSection
        | KeyCode::JisYen
        | KeyCode::JisUnderscore
        | KeyCode::JisKeypadComma
        | KeyCode::JisEisu
        | KeyCode::JisKana
        | KeyCode::Named(_) => return None,
    };
    Some(code)
}

pub fn shortcut_to_hotkey(shortcut: &Shortcut) -> Option<HotKey> {
    let Shortcut::Discrete(discrete) = shortcut else {
        return None;
    };
    if discrete.len() != 1 {
        return None;
    }
    let step = &discrete.steps()[0];
    let StepKind::Key(key) = &step.kind else {
        return None;
    };
    let mods = modifiers_to_global(step.modifiers)?;
    let code = key_code_to_global(key)?;
    let mods = (!mods.is_empty()).then_some(mods);
    Some(HotKey::new(mods, code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shortcutkit_core::shortcut::Platform;

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn maps_letters_digits_punctuation_arrows_and_function_keys() {
        let hk_a = shortcut_to_hotkey(&sc("cmd+a")).unwrap();
        assert_eq!(hk_a, HotKey::new(Some(GlobalModifiers::META), Code::KeyA));

        let hk_5 = shortcut_to_hotkey(&sc("ctrl+shift+5")).unwrap();
        assert_eq!(
            hk_5,
            HotKey::new(
                Some(GlobalModifiers::CONTROL | GlobalModifiers::SHIFT),
                Code::Digit5
            )
        );

        let hk_comma = shortcut_to_hotkey(&sc("opt+cmd+,")).unwrap();
        assert_eq!(
            hk_comma,
            HotKey::new(
                Some(GlobalModifiers::ALT | GlobalModifiers::META),
                Code::Comma
            )
        );

        let hk_arrow = shortcut_to_hotkey(&sc("ctrl+opt+up")).unwrap();
        assert_eq!(
            hk_arrow,
            HotKey::new(
                Some(GlobalModifiers::CONTROL | GlobalModifiers::ALT),
                Code::ArrowUp
            )
        );

        let hk_f12 = shortcut_to_hotkey(&sc("f12")).unwrap();
        assert_eq!(hk_f12, HotKey::new(None, Code::F12));

        let hk_f20 = shortcut_to_hotkey(&sc("shift+f20")).unwrap();
        assert_eq!(hk_f20, HotKey::new(Some(GlobalModifiers::SHIFT), Code::F20));
    }

    #[test]
    fn maps_all_supported_modifiers_combined() {
        let hk = shortcut_to_hotkey(&sc("ctrl+opt+shift+cmd+k")).unwrap();
        assert_eq!(
            hk,
            HotKey::new(
                Some(
                    GlobalModifiers::CONTROL
                        | GlobalModifiers::ALT
                        | GlobalModifiers::SHIFT
                        | GlobalModifiers::META
                ),
                Code::KeyK
            )
        );
    }

    #[test]
    fn rejects_chords_mouse_scroll_fn_modifier_and_unmappable_keys() {
        assert_eq!(shortcut_to_hotkey(&sc("opt+cmd+k, cmd+r")), None);
        assert_eq!(shortcut_to_hotkey(&sc("cmd+mouse-middle")), None);
        assert_eq!(shortcut_to_hotkey(&sc("opt+scroll-up")), None);
        assert_eq!(shortcut_to_hotkey(&sc("opt+scroll-up @0.5")), None);
        assert_eq!(shortcut_to_hotkey(&sc("fn+k")), None);
        assert_eq!(shortcut_to_hotkey(&sc("ctrl+opt+iso-section")), None);
        assert_eq!(shortcut_to_hotkey(&sc("cmd+jis-yen")), None);
        assert_eq!(key_code_to_global(&KeyCode::Function(21)), None);
        assert_eq!(key_code_to_global(&KeyCode::Named("unknown".into())), None);
    }
}

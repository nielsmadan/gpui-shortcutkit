use shortcutkit_core::matcher::InputEvent;
use shortcutkit_core::shortcut::{
    DiscreteShortcut, KeyCode, Modifiers, MouseButton, ScrollDirection, Shortcut, Step, StepKind,
};

pub const DEFAULT_SCROLL_LINE_HEIGHT_PX: f32 = 16.0;

pub fn modifiers_from_gpui(modifiers: gpui::Modifiers) -> Modifiers {
    Modifiers {
        control: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
        platform: modifiers.platform,
        function: modifiers.function,
    }
}

pub fn modifiers_to_gpui(modifiers: Modifiers) -> gpui::Modifiers {
    gpui::Modifiers {
        control: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
        platform: modifiers.platform,
        function: modifiers.function,
    }
}

pub fn mouse_button_from_gpui(button: gpui::MouseButton) -> MouseButton {
    match button {
        gpui::MouseButton::Left => MouseButton::Left,
        gpui::MouseButton::Right => MouseButton::Right,
        gpui::MouseButton::Middle => MouseButton::Middle,
        gpui::MouseButton::Navigate(gpui::NavigationDirection::Back) => MouseButton::NavigateBack,
        gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward) => {
            MouseButton::NavigateForward
        }
    }
}

pub fn mouse_button_to_gpui(button: MouseButton) -> gpui::MouseButton {
    match button {
        MouseButton::Left => gpui::MouseButton::Left,
        MouseButton::Right => gpui::MouseButton::Right,
        MouseButton::Middle => gpui::MouseButton::Middle,
        MouseButton::NavigateBack => gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
        MouseButton::NavigateForward => {
            gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward)
        }
    }
}

fn unshift_us_symbol(ch: char) -> char {
    match ch {
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '~' => '`',
        other => other,
    }
}

pub fn key_code_from_gpui(key: &str, shift: bool) -> Option<KeyCode> {
    if key.is_empty() {
        return None;
    }
    if key == " " {
        return Some(KeyCode::Space);
    }

    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "shift" | "control" | "ctrl" | "alt" | "opt" | "option" | "platform" | "command"
        | "cmd" | "super" | "win" | "meta" | "function" | "fn" | "capslock" => return None,
        "enter" | "return" => return Some(KeyCode::Enter),
        "tab" => return Some(KeyCode::Tab),
        "space" => return Some(KeyCode::Space),
        "backspace" => return Some(KeyCode::Backspace),
        "delete" | "forward-delete" => return Some(KeyCode::Delete),
        "escape" | "esc" => return Some(KeyCode::Escape),
        "up" => return Some(KeyCode::Up),
        "down" => return Some(KeyCode::Down),
        "left" => return Some(KeyCode::Left),
        "right" => return Some(KeyCode::Right),
        "home" => return Some(KeyCode::Home),
        "end" => return Some(KeyCode::End),
        "pageup" | "page-up" => return Some(KeyCode::PageUp),
        "pagedown" | "page-down" => return Some(KeyCode::PageDown),
        "iso-section" | "section" => return Some(KeyCode::IsoSection),
        "jis-yen" | "yen" => return Some(KeyCode::JisYen),
        "jis-underscore" => return Some(KeyCode::JisUnderscore),
        "jis-keypad-comma" => return Some(KeyCode::JisKeypadComma),
        "jis-eisu" | "eisu" => return Some(KeyCode::JisEisu),
        "jis-kana" | "kana" => return Some(KeyCode::JisKana),
        _ => {}
    }

    if let Some(digits) = lower.strip_prefix('f')
        && !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n @ 1..=20) = digits.parse::<u8>()
    {
        return Some(KeyCode::Function(n));
    }

    let mut chars = lower.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        let canonical = if shift { unshift_us_symbol(ch) } else { ch };
        return Some(KeyCode::Char(canonical));
    }

    Some(KeyCode::Named(lower))
}

pub fn key_code_to_gpui_key(key: &KeyCode) -> String {
    match key {
        KeyCode::Char(ch) => ch.to_ascii_lowercase().to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::Space => "space".to_string(),
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Escape => "escape".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::Function(n) => format!("f{n}"),
        KeyCode::IsoSection => "iso-section".to_string(),
        KeyCode::JisYen => "jis-yen".to_string(),
        KeyCode::JisUnderscore => "jis-underscore".to_string(),
        KeyCode::JisKeypadComma => "jis-keypad-comma".to_string(),
        KeyCode::JisEisu => "jis-eisu".to_string(),
        KeyCode::JisKana => "jis-kana".to_string(),
        KeyCode::Named(name) => name.clone(),
    }
}

pub fn keystroke_to_step(keystroke: &gpui::Keystroke) -> Option<Step> {
    let key = key_code_from_gpui(&keystroke.key, keystroke.modifiers.shift)?;
    Some(Step {
        kind: StepKind::Key(key),
        modifiers: modifiers_from_gpui(keystroke.modifiers),
    })
}

pub fn step_to_keystroke(step: &Step) -> Option<gpui::Keystroke> {
    let StepKind::Key(key) = &step.kind else {
        return None;
    };
    Some(gpui::Keystroke {
        modifiers: modifiers_to_gpui(step.modifiers),
        key: key_code_to_gpui_key(key),
        key_char: None,
    })
}

pub fn keystroke_to_discrete_shortcut(keystroke: &gpui::Keystroke) -> Option<DiscreteShortcut> {
    keystroke_to_step(keystroke).map(DiscreteShortcut::single)
}

pub fn keystroke_to_shortcut(keystroke: &gpui::Keystroke) -> Option<Shortcut> {
    keystroke_to_discrete_shortcut(keystroke).map(Shortcut::Discrete)
}

pub fn keystroke_to_input_event(
    keystroke: &gpui::Keystroke,
    is_repeat: bool,
    text_input_focused: bool,
    prefer_character_input: bool,
) -> Option<InputEvent> {
    let step = keystroke_to_step(keystroke)?;
    let StepKind::Key(key) = step.kind else {
        return None;
    };
    Some(InputEvent::KeyDown {
        key,
        modifiers: step.modifiers,
        is_repeat,
        text_input_focused,
        prefer_character_input,
    })
}

pub fn key_down_to_input_event(
    event: &gpui::KeyDownEvent,
    text_input_focused: bool,
) -> Option<InputEvent> {
    keystroke_to_input_event(
        &event.keystroke,
        event.is_held,
        text_input_focused,
        event.prefer_character_input,
    )
}

pub fn mouse_down_to_input_event(event: &gpui::MouseDownEvent) -> InputEvent {
    InputEvent::MouseDown {
        button: mouse_button_from_gpui(event.button),
        modifiers: modifiers_from_gpui(event.modifiers),
    }
}

pub fn scroll_to_input_event(event: &gpui::ScrollEvent, line_height_px: f32) -> Option<InputEvent> {
    let scale = if line_height_px.is_finite() && line_height_px > 0.0 {
        f64::from(line_height_px)
    } else {
        f64::from(DEFAULT_SCROLL_LINE_HEIGHT_PX)
    };
    let (dx, dy) = match event.delta {
        gpui::ScrollDelta::Lines(delta) => (f64::from(delta.x), f64::from(delta.y)),
        gpui::ScrollDelta::Pixels(delta) => {
            (f64::from(delta.x) / scale, f64::from(delta.y) / scale)
        }
    };
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }

    let abs_x = dx.abs();
    let abs_y = dy.abs();
    if abs_x == 0.0 && abs_y == 0.0 {
        return None;
    }

    let (direction, magnitude) = if abs_y >= abs_x {
        let direction = if dy > 0.0 {
            ScrollDirection::Up
        } else {
            ScrollDirection::Down
        };
        (direction, abs_y)
    } else {
        let direction = if dx > 0.0 {
            ScrollDirection::Left
        } else {
            ScrollDirection::Right
        };
        (direction, abs_x)
    };

    Some(InputEvent::Scroll {
        direction,
        modifiers: modifiers_from_gpui(event.modifiers),
        delta: magnitude,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn converts_modifiers_round_trip() {
        let gpui_mods = gpui::Modifiers {
            control: true,
            alt: true,
            shift: false,
            platform: true,
            function: true,
        };
        let core_mods = modifiers_from_gpui(gpui_mods);
        assert_eq!(
            core_mods,
            Modifiers {
                control: true,
                alt: true,
                shift: false,
                platform: true,
                function: true,
            }
        );
        assert_eq!(modifiers_to_gpui(core_mods), gpui_mods);
    }

    #[test]
    fn converts_all_mouse_buttons_round_trip() {
        for button in gpui::MouseButton::all() {
            let core_button = mouse_button_from_gpui(button);
            assert_eq!(mouse_button_to_gpui(core_button), button);
        }
    }

    #[test]
    fn converts_special_function_shifted_and_named_keys() {
        let cases = [
            ("enter", false, KeyCode::Enter),
            ("return", false, KeyCode::Enter),
            ("tab", false, KeyCode::Tab),
            ("space", false, KeyCode::Space),
            (" ", false, KeyCode::Space),
            ("backspace", false, KeyCode::Backspace),
            ("delete", false, KeyCode::Delete),
            ("forward-delete", false, KeyCode::Delete),
            ("escape", false, KeyCode::Escape),
            ("up", false, KeyCode::Up),
            ("down", false, KeyCode::Down),
            ("left", false, KeyCode::Left),
            ("right", false, KeyCode::Right),
            ("home", false, KeyCode::Home),
            ("end", false, KeyCode::End),
            ("pageup", false, KeyCode::PageUp),
            ("pagedown", false, KeyCode::PageDown),
            ("f1", false, KeyCode::Function(1)),
            ("f12", false, KeyCode::Function(12)),
            ("f20", false, KeyCode::Function(20)),
            ("f01", false, KeyCode::Named("f01".to_string())),
            ("f21", false, KeyCode::Named("f21".to_string())),
            ("K", true, KeyCode::Char('k')),
            ("+", false, KeyCode::Char('+')),
            ("+", true, KeyCode::Char('=')),
            ("?", true, KeyCode::Char('/')),
            ("<", true, KeyCode::Char(',')),
            ("!", true, KeyCode::Char('1')),
            ("insert", false, KeyCode::Named("insert".to_string())),
        ];

        for (raw, shift, expected) in cases {
            assert_eq!(
                key_code_from_gpui(raw, shift),
                Some(expected),
                "raw={raw:?} shift={shift}"
            );
        }

        for ignored in ["", "shift", "control", "alt", "platform", "function", "cmd"] {
            assert_eq!(key_code_from_gpui(ignored, false), None);
        }
    }

    #[test]
    fn converts_keystroke_and_step_round_trip() {
        let ks = gpui::Keystroke::parse("cmd-shift-K").unwrap();
        let step = keystroke_to_step(&ks).unwrap();
        assert_eq!(
            step,
            Step {
                kind: StepKind::Key(KeyCode::Char('k')),
                modifiers: Modifiers {
                    platform: true,
                    shift: true,
                    ..Modifiers::NONE
                },
            }
        );
        let back = step_to_keystroke(&step).unwrap();
        assert_eq!(back.key, "k");
        assert!(back.modifiers.platform && back.modifiers.shift);

        let mouse_step = Step {
            kind: StepKind::Mouse(MouseButton::Middle),
            modifiers: Modifiers::NONE,
        };
        assert_eq!(step_to_keystroke(&mouse_step), None);

        let key_down = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("alt-r").unwrap(),
            is_held: true,
            prefer_character_input: true,
        };
        assert_eq!(
            key_down_to_input_event(&key_down, false),
            Some(InputEvent::KeyDown {
                key: KeyCode::Char('r'),
                modifiers: Modifiers {
                    alt: true,
                    ..Modifiers::NONE
                },
                is_repeat: true,
                text_input_focused: false,
                prefer_character_input: true,
            })
        );
    }

    #[test]
    fn converts_scroll_deltas_in_lines_and_pixels() {
        let lines_down = gpui::ScrollEvent {
            delta: gpui::ScrollDelta::Lines(point(0.0, -2.5)),
            modifiers: gpui::Modifiers::alt(),
            ..Default::default()
        };
        assert_eq!(
            scroll_to_input_event(&lines_down, 16.0),
            Some(InputEvent::Scroll {
                direction: ScrollDirection::Down,
                modifiers: Modifiers {
                    alt: true,
                    ..Modifiers::NONE
                },
                delta: 2.5,
            })
        );

        let pixels_up = gpui::ScrollEvent {
            delta: gpui::ScrollDelta::Pixels(point(px(4.0), px(32.0))),
            ..Default::default()
        };
        assert_eq!(
            scroll_to_input_event(&pixels_up, 16.0),
            Some(InputEvent::Scroll {
                direction: ScrollDirection::Up,
                modifiers: Modifiers::NONE,
                delta: 2.0,
            })
        );

        let horizontal = gpui::ScrollEvent {
            delta: gpui::ScrollDelta::Lines(point(-3.0, 0.5)),
            ..Default::default()
        };
        assert_eq!(
            scroll_to_input_event(&horizontal, 16.0),
            Some(InputEvent::Scroll {
                direction: ScrollDirection::Right,
                modifiers: Modifiers::NONE,
                delta: 3.0,
            })
        );

        let zero = gpui::ScrollEvent {
            delta: gpui::ScrollDelta::Lines(point(0.0, 0.0)),
            ..Default::default()
        };
        assert_eq!(scroll_to_input_event(&zero, 16.0), None);
    }
}

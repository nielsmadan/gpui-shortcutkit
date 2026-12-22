use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use thiserror::Error;

pub use crate::matcher::{InputEvent, MatchResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
    pub function: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        control: false,
        alt: false,
        shift: false,
        platform: false,
        function: false,
    };

    pub const fn is_empty(&self) -> bool {
        !(self.control || self.alt || self.shift || self.platform || self.function)
    }

    pub const fn has_command_or_control(&self) -> bool {
        self.platform || self.control
    }

    fn push_ascii_prefix(&self, out: &mut String) {
        if self.function {
            out.push_str("fn+");
        }
        if self.control {
            out.push_str("ctrl+");
        }
        if self.alt {
            out.push_str("opt+");
        }
        if self.shift {
            out.push_str("shift+");
        }
        if self.platform {
            out.push_str("cmd+");
        }
    }

    fn push_display_prefix(&self, platform: Platform, out: &mut String) {
        match platform {
            Platform::MacOs => {
                if self.function {
                    out.push_str("Fn");
                }
                if self.control {
                    out.push('⌃');
                }
                if self.alt {
                    out.push('⌥');
                }
                if self.shift {
                    out.push('⇧');
                }
                if self.platform {
                    out.push('⌘');
                }
            }
            Platform::Windows => {
                if self.control {
                    out.push_str("Ctrl+");
                }
                if self.alt {
                    out.push_str("Alt+");
                }
                if self.shift {
                    out.push_str("Shift+");
                }
                if self.platform {
                    out.push_str("Win+");
                }
                if self.function {
                    out.push_str("Fn+");
                }
            }
            Platform::Linux => {
                if self.control {
                    out.push_str("Ctrl+");
                }
                if self.alt {
                    out.push_str("Alt+");
                }
                if self.shift {
                    out.push_str("Shift+");
                }
                if self.platform {
                    out.push_str("Super+");
                }
                if self.function {
                    out.push_str("Fn+");
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyboardLayoutFamily {
    Iso,
    Jis,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Enter,
    Tab,
    Space,
    Backspace,
    Delete,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
    IsoSection,
    JisYen,
    JisUnderscore,
    JisKeypadComma,
    JisEisu,
    JisKana,
    Named(String),
}

impl KeyCode {
    pub fn layout_exclusive_family(&self) -> Option<KeyboardLayoutFamily> {
        match self {
            Self::IsoSection => Some(KeyboardLayoutFamily::Iso),
            Self::JisYen
            | Self::JisUnderscore
            | Self::JisKeypadComma
            | Self::JisEisu
            | Self::JisKana => Some(KeyboardLayoutFamily::Jis),
            _ => None,
        }
    }

    pub fn produces_no_text(&self) -> bool {
        matches!(self, Self::Escape | Self::Function(1..=20))
    }

    pub fn to_ascii(&self) -> String {
        match self {
            Self::Char(c) => c.to_ascii_lowercase().to_string(),
            Self::Enter => "enter".to_string(),
            Self::Tab => "tab".to_string(),
            Self::Space => "space".to_string(),
            Self::Backspace => "backspace".to_string(),
            Self::Delete => "delete".to_string(),
            Self::Escape => "escape".to_string(),
            Self::Up => "up".to_string(),
            Self::Down => "down".to_string(),
            Self::Left => "left".to_string(),
            Self::Right => "right".to_string(),
            Self::Home => "home".to_string(),
            Self::End => "end".to_string(),
            Self::PageUp => "pageup".to_string(),
            Self::PageDown => "pagedown".to_string(),
            Self::Function(n) => format!("f{n}"),
            Self::IsoSection => "iso-section".to_string(),
            Self::JisYen => "jis-yen".to_string(),
            Self::JisUnderscore => "jis-underscore".to_string(),
            Self::JisKeypadComma => "jis-keypad-comma".to_string(),
            Self::JisEisu => "jis-eisu".to_string(),
            Self::JisKana => "jis-kana".to_string(),
            Self::Named(name) => name.clone(),
        }
    }

    pub fn display_string(&self, platform: Platform) -> String {
        match (self, platform) {
            (Self::Char(c), _) => c.to_ascii_uppercase().to_string(),
            (Self::Enter, Platform::MacOs) => "↩".to_string(),
            (Self::Enter, _) => "Enter".to_string(),
            (Self::Tab, Platform::MacOs) => "⇥".to_string(),
            (Self::Tab, _) => "Tab".to_string(),
            (Self::Space, _) => "Space".to_string(),
            (Self::Backspace, Platform::MacOs) => "⌫".to_string(),
            (Self::Backspace, _) => "Backspace".to_string(),
            (Self::Delete, Platform::MacOs) => "⌦".to_string(),
            (Self::Delete, _) => "Delete".to_string(),
            (Self::Escape, Platform::MacOs) => "⎋".to_string(),
            (Self::Escape, _) => "Esc".to_string(),
            (Self::Up, _) => "↑".to_string(),
            (Self::Down, _) => "↓".to_string(),
            (Self::Left, _) => "←".to_string(),
            (Self::Right, _) => "→".to_string(),
            (Self::Home, Platform::MacOs) => "↖".to_string(),
            (Self::Home, _) => "Home".to_string(),
            (Self::End, Platform::MacOs) => "↘".to_string(),
            (Self::End, _) => "End".to_string(),
            (Self::PageUp, Platform::MacOs) => "⇞".to_string(),
            (Self::PageUp, _) => "PgUp".to_string(),
            (Self::PageDown, Platform::MacOs) => "⇟".to_string(),
            (Self::PageDown, _) => "PgDn".to_string(),
            (Self::Function(n), _) => format!("F{n}"),
            (Self::IsoSection, _) => "§".to_string(),
            (Self::JisYen, _) => "¥".to_string(),
            (Self::JisUnderscore, _) => "_".to_string(),
            (Self::JisKeypadComma, _) => ",".to_string(),
            (Self::JisEisu, _) => "Eisu".to_string(),
            (Self::JisKana, _) => "Kana".to_string(),
            (Self::Named(name), _) => name.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    NavigateBack,
    NavigateForward,
}

impl MouseButton {
    pub fn to_ascii(self) -> &'static str {
        match self {
            Self::Left => "mouse-left",
            Self::Right => "mouse-right",
            Self::Middle => "mouse-middle",
            Self::NavigateBack => "mouse-back",
            Self::NavigateForward => "mouse-forward",
        }
    }

    pub fn display_string(self) -> &'static str {
        match self {
            Self::Left => "Left Click",
            Self::Right => "Right Click",
            Self::Middle => "Middle Click",
            Self::NavigateBack => "Mouse Back",
            Self::NavigateForward => "Mouse Forward",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

impl ScrollDirection {
    pub fn to_ascii(self) -> &'static str {
        match self {
            Self::Up => "scroll-up",
            Self::Down => "scroll-down",
            Self::Left => "scroll-left",
            Self::Right => "scroll-right",
        }
    }

    pub fn display_string(self) -> &'static str {
        match self {
            Self::Up => "Scroll Up",
            Self::Down => "Scroll Down",
            Self::Left => "Scroll Left",
            Self::Right => "Scroll Right",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StepKind {
    Key(KeyCode),
    Mouse(MouseButton),
    Scroll(ScrollDirection),
}

impl StepKind {
    pub fn layout_exclusive_family(&self) -> Option<KeyboardLayoutFamily> {
        match self {
            Self::Key(key) => key.layout_exclusive_family(),
            Self::Mouse(_) | Self::Scroll(_) => None,
        }
    }

    pub fn to_ascii(&self) -> String {
        match self {
            Self::Key(key) => key.to_ascii(),
            Self::Mouse(button) => button.to_ascii().to_string(),
            Self::Scroll(direction) => direction.to_ascii().to_string(),
        }
    }

    pub fn display_string(&self, platform: Platform) -> String {
        match self {
            Self::Key(key) => key.display_string(platform),
            Self::Mouse(button) => button.display_string().to_string(),
            Self::Scroll(direction) => direction.display_string().to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Step {
    pub kind: StepKind,
    pub modifiers: Modifiers,
}

impl Step {
    pub fn parse_ascii_for(input: &str, platform: Platform) -> Result<Self, ShortcutParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ShortcutParseError::Empty);
        }
        let (mod_parts, trigger_part) = split_step_parts(trimmed)?;
        let modifiers = parse_modifiers(&mod_parts, platform)?;
        let kind = parse_step_kind(trigger_part)?;
        Ok(Self { kind, modifiers })
    }

    pub fn parse_ascii(input: &str) -> Result<Self, ShortcutParseError> {
        Self::parse_ascii_for(input, Platform::current())
    }

    pub fn to_ascii(&self) -> String {
        let mut out = String::new();
        self.modifiers.push_ascii_prefix(&mut out);
        out.push_str(&self.kind.to_ascii());
        out
    }

    pub fn display_string(&self, platform: Platform) -> String {
        let mut out = String::new();
        self.modifiers.push_display_prefix(platform, &mut out);
        out.push_str(&self.kind.display_string(platform));
        out
    }

    pub fn layout_exclusive_family(&self) -> Option<KeyboardLayoutFamily> {
        self.kind.layout_exclusive_family()
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_ascii())
    }
}

impl FromStr for Step {
    type Err = ShortcutParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_ascii(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("discrete shortcut must contain at least one step")]
pub struct EmptyShortcutError;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DiscreteShortcut {
    steps: Vec<Step>,
}

impl DiscreteShortcut {
    pub fn try_new(steps: Vec<Step>) -> Result<Self, EmptyShortcutError> {
        if steps.is_empty() {
            return Err(EmptyShortcutError);
        }
        Ok(Self { steps })
    }

    pub fn single(step: Step) -> Self {
        Self { steps: vec![step] }
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn is_multi_step(&self) -> bool {
        self.steps.len() > 1
    }

    pub fn parse_ascii_for(input: &str, platform: Platform) -> Result<Self, ShortcutParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ShortcutParseError::Empty);
        }
        let step_tokens = split_steps(trimmed);
        if step_tokens.iter().any(|part| part.contains(" @")) {
            return Err(ShortcutParseError::SensitivityOnDiscrete);
        }
        let steps = step_tokens
            .into_iter()
            .map(|part| {
                if part.is_empty() {
                    Err(ShortcutParseError::EmptyStep)
                } else {
                    Step::parse_ascii_for(part, platform)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::try_new(steps).map_err(|_| ShortcutParseError::Empty)
    }

    pub fn parse_ascii(input: &str) -> Result<Self, ShortcutParseError> {
        Self::parse_ascii_for(input, Platform::current())
    }

    pub fn to_ascii(&self) -> String {
        self.steps
            .iter()
            .map(Step::to_ascii)
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn display_string(&self, platform: Platform) -> String {
        self.steps
            .iter()
            .map(|step| step.display_string(platform))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn layout_exclusive_family(&self) -> Option<KeyboardLayoutFamily> {
        self.steps.iter().find_map(Step::layout_exclusive_family)
    }
}

impl fmt::Display for DiscreteShortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_ascii())
    }
}

impl FromStr for DiscreteShortcut {
    type Err = ShortcutParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_ascii(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContinuousKind {
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
}

impl ContinuousKind {
    pub const fn from_scroll_direction(direction: ScrollDirection) -> Self {
        match direction {
            ScrollDirection::Up => Self::ScrollUp,
            ScrollDirection::Down => Self::ScrollDown,
            ScrollDirection::Left => Self::ScrollLeft,
            ScrollDirection::Right => Self::ScrollRight,
        }
    }

    pub const fn from_step_kind(kind: &StepKind) -> Option<Self> {
        match kind {
            StepKind::Scroll(direction) => Some(Self::from_scroll_direction(*direction)),
            StepKind::Key(_) | StepKind::Mouse(_) => None,
        }
    }

    pub const fn scroll_direction(self) -> ScrollDirection {
        match self {
            Self::ScrollUp => ScrollDirection::Up,
            Self::ScrollDown => ScrollDirection::Down,
            Self::ScrollLeft => ScrollDirection::Left,
            Self::ScrollRight => ScrollDirection::Right,
        }
    }

    pub const fn as_step_kind(self) -> StepKind {
        StepKind::Scroll(self.scroll_direction())
    }
}

#[derive(Debug, Clone, Copy, Error)]
#[error("sensitivity must be finite and within 0.0..=1.0, got {value}")]
pub struct InvalidSensitivityError {
    pub value: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Sensitivity(f64);

impl Sensitivity {
    pub const MIN: Self = Self(0.0);
    pub const MAX: Self = Self(1.0);

    pub fn try_new(value: f64) -> Result<Self, InvalidSensitivityError> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(InvalidSensitivityError { value });
        }
        // Canonicalize -0.0 so Eq/Hash via to_bits() treat signed zeros identically.
        let canonical = if value == 0.0 { 0.0 } else { value };
        Ok(Self(canonical))
    }

    pub const fn get(self) -> f64 {
        self.0
    }
}

impl Default for Sensitivity {
    fn default() -> Self {
        Self::MIN
    }
}

impl PartialEq for Sensitivity {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for Sensitivity {}

impl Hash for Sensitivity {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContinuousShortcut {
    kind: ContinuousKind,
    modifiers: Modifiers,
    sensitivity: Sensitivity,
}

impl ContinuousShortcut {
    pub fn new(kind: ContinuousKind, modifiers: Modifiers, sensitivity: Sensitivity) -> Self {
        Self {
            kind,
            modifiers,
            sensitivity,
        }
    }

    pub fn kind(&self) -> ContinuousKind {
        self.kind
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub fn sensitivity(&self) -> Sensitivity {
        self.sensitivity
    }

    pub fn as_step(&self) -> Step {
        Step {
            kind: self.kind.as_step_kind(),
            modifiers: self.modifiers,
        }
    }

    pub fn to_ascii(&self) -> String {
        format!("{} @{}", self.as_step().to_ascii(), self.sensitivity.get())
    }

    pub fn display_string(&self, platform: Platform) -> String {
        self.as_step().display_string(platform)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutKind {
    Discrete,
    Continuous,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Shortcut {
    Discrete(DiscreteShortcut),
    Continuous(ContinuousShortcut),
}

impl Shortcut {
    pub const fn kind(&self) -> ShortcutKind {
        match self {
            Self::Discrete(_) => ShortcutKind::Discrete,
            Self::Continuous(_) => ShortcutKind::Continuous,
        }
    }

    pub fn parse_ascii_for(input: &str, platform: Platform) -> Result<Self, ShortcutParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ShortcutParseError::Empty);
        }

        let step_tokens = split_steps(trimmed);
        if step_tokens.len() > 1 {
            if step_tokens.iter().any(|part| part.contains(" @")) {
                return Err(ShortcutParseError::SensitivityOnDiscrete);
            }
            return DiscreteShortcut::parse_ascii_for(trimmed, platform).map(Self::Discrete);
        }

        let (raw_step, sensitivity_suffix) = match step_tokens[0].find(" @") {
            Some(idx) => (&step_tokens[0][..idx], Some(&step_tokens[0][idx + 2..])),
            None => (step_tokens[0], None),
        };

        if raw_step.is_empty() {
            return Err(ShortcutParseError::EmptyStep);
        }
        let step = Step::parse_ascii_for(raw_step, platform)?;
        let Some(suffix) = sensitivity_suffix else {
            return Ok(Self::Discrete(DiscreteShortcut::single(step)));
        };

        let Some(continuous_kind) = ContinuousKind::from_step_kind(&step.kind) else {
            return Err(ShortcutParseError::SensitivityOnDiscrete);
        };

        let value = suffix
            .parse::<f64>()
            .map_err(|_| ShortcutParseError::MalformedSensitivity(suffix.to_string()))?;
        let sensitivity = Sensitivity::try_new(value)
            .map_err(|_| ShortcutParseError::MalformedSensitivity(suffix.to_string()))?;

        Ok(Self::Continuous(ContinuousShortcut::new(
            continuous_kind,
            step.modifiers,
            sensitivity,
        )))
    }

    pub fn parse_ascii(input: &str) -> Result<Self, ShortcutParseError> {
        Self::parse_ascii_for(input, Platform::current())
    }

    pub fn to_ascii(&self) -> String {
        match self {
            Self::Discrete(shortcut) => shortcut.to_ascii(),
            Self::Continuous(shortcut) => shortcut.to_ascii(),
        }
    }

    pub fn display_string(&self, platform: Platform) -> String {
        match self {
            Self::Discrete(shortcut) => shortcut.display_string(platform),
            Self::Continuous(shortcut) => shortcut.display_string(platform),
        }
    }

    pub fn layout_exclusive_family(&self) -> Option<KeyboardLayoutFamily> {
        match self {
            Self::Discrete(shortcut) => shortcut.layout_exclusive_family(),
            Self::Continuous(_) => None,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_ascii())
    }
}

impl FromStr for Shortcut {
    type Err = ShortcutParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_ascii(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ShortcutParseError {
    #[error("shortcut string is empty")]
    Empty,
    #[error("shortcut contains an empty step")]
    EmptyStep,
    #[error("unknown modifier `{0}`")]
    UnknownModifier(String),
    #[error("unknown key `{0}`")]
    UnknownKey(String),
    #[error("unknown gesture `{0}`")]
    UnknownGesture(String),
    #[error("malformed sensitivity `{0}`")]
    MalformedSensitivity(String),
    #[error("sensitivity suffix is only valid for continuous shortcuts")]
    SensitivityOnDiscrete,
}

fn split_steps(input: &str) -> Vec<&str> {
    let mut steps = Vec::new();
    let mut start = 0;
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b',' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_whitespace() {
            steps.push(&input[start..i]);
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            start = i;
            continue;
        }
        i += 1;
    }
    steps.push(&input[start..]);
    steps
}

fn split_step_parts(token: &str) -> Result<(Vec<&str>, &str), ShortcutParseError> {
    if token.is_empty() {
        return Err(ShortcutParseError::EmptyStep);
    }
    let mut modifiers = Vec::new();
    let mut rest = token;
    while let Some(pos) = rest.find('+') {
        if pos == 0 {
            if rest == "+" {
                return Ok((modifiers, "+"));
            }
            return Err(ShortcutParseError::EmptyStep);
        }
        let mod_part = &rest[..pos];
        let after = &rest[pos + 1..];
        if after.is_empty() {
            return Err(ShortcutParseError::EmptyStep);
        }
        modifiers.push(mod_part);
        rest = after;
        // Preserve a trailing '+' key such as "cmd++" or "ctrl+opt++".
        if rest == "+" {
            return Ok((modifiers, "+"));
        }
    }
    Ok((modifiers, rest))
}

fn parse_modifiers(parts: &[&str], platform: Platform) -> Result<Modifiers, ShortcutParseError> {
    let mut modifiers = Modifiers::NONE;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers.control = true,
            "alt" | "opt" | "option" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "cmd" | "command" | "meta" | "super" | "win" => modifiers.platform = true,
            "fn" | "function" => modifiers.function = true,
            "secondary" => match platform {
                Platform::MacOs => modifiers.platform = true,
                Platform::Windows | Platform::Linux => modifiers.control = true,
            },
            _ => return Err(ShortcutParseError::UnknownModifier((*part).to_string())),
        }
    }
    Ok(modifiers)
}

fn parse_step_kind(token: &str) -> Result<StepKind, ShortcutParseError> {
    let lower = token.to_ascii_lowercase();
    match lower.as_str() {
        "enter" | "return" => return Ok(StepKind::Key(KeyCode::Enter)),
        "tab" => return Ok(StepKind::Key(KeyCode::Tab)),
        "space" => return Ok(StepKind::Key(KeyCode::Space)),
        "backspace" => return Ok(StepKind::Key(KeyCode::Backspace)),
        "delete" | "forward-delete" => return Ok(StepKind::Key(KeyCode::Delete)),
        "escape" | "esc" => return Ok(StepKind::Key(KeyCode::Escape)),
        "up" => return Ok(StepKind::Key(KeyCode::Up)),
        "down" => return Ok(StepKind::Key(KeyCode::Down)),
        "left" => return Ok(StepKind::Key(KeyCode::Left)),
        "right" => return Ok(StepKind::Key(KeyCode::Right)),
        "home" => return Ok(StepKind::Key(KeyCode::Home)),
        "end" => return Ok(StepKind::Key(KeyCode::End)),
        "pageup" | "page-up" => return Ok(StepKind::Key(KeyCode::PageUp)),
        "pagedown" | "page-down" => return Ok(StepKind::Key(KeyCode::PageDown)),
        "iso-section" => return Ok(StepKind::Key(KeyCode::IsoSection)),
        "jis-yen" => return Ok(StepKind::Key(KeyCode::JisYen)),
        "jis-underscore" => return Ok(StepKind::Key(KeyCode::JisUnderscore)),
        "jis-keypad-comma" => return Ok(StepKind::Key(KeyCode::JisKeypadComma)),
        "jis-eisu" => return Ok(StepKind::Key(KeyCode::JisEisu)),
        "jis-kana" => return Ok(StepKind::Key(KeyCode::JisKana)),
        "comma" => return Ok(StepKind::Key(KeyCode::Char(','))),
        "period" | "dot" => return Ok(StepKind::Key(KeyCode::Char('.'))),
        "plus" => return Ok(StepKind::Key(KeyCode::Char('+'))),
        "minus" => return Ok(StepKind::Key(KeyCode::Char('-'))),
        "equal" | "equals" => return Ok(StepKind::Key(KeyCode::Char('='))),
        "slash" => return Ok(StepKind::Key(KeyCode::Char('/'))),
        "backslash" => return Ok(StepKind::Key(KeyCode::Char('\\'))),
        "semicolon" => return Ok(StepKind::Key(KeyCode::Char(';'))),
        "quote" | "apostrophe" => return Ok(StepKind::Key(KeyCode::Char('\''))),
        "grave" | "backtick" => return Ok(StepKind::Key(KeyCode::Char('`'))),
        "left-bracket" => return Ok(StepKind::Key(KeyCode::Char('['))),
        "right-bracket" => return Ok(StepKind::Key(KeyCode::Char(']'))),
        "mouse-left" | "left-click" => return Ok(StepKind::Mouse(MouseButton::Left)),
        "mouse-right" | "right-click" => return Ok(StepKind::Mouse(MouseButton::Right)),
        "mouse-middle" | "middle-click" => return Ok(StepKind::Mouse(MouseButton::Middle)),
        "mouse-back" | "navigate-back" | "button4" => {
            return Ok(StepKind::Mouse(MouseButton::NavigateBack));
        }
        "mouse-forward" | "navigate-forward" | "button5" => {
            return Ok(StepKind::Mouse(MouseButton::NavigateForward));
        }
        "scroll-up" => return Ok(StepKind::Scroll(ScrollDirection::Up)),
        "scroll-down" => return Ok(StepKind::Scroll(ScrollDirection::Down)),
        "scroll-left" => return Ok(StepKind::Scroll(ScrollDirection::Left)),
        "scroll-right" => return Ok(StepKind::Scroll(ScrollDirection::Right)),
        _ => {}
    }

    if let Some(digits) = lower.strip_prefix('f')
        && !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n @ 1..=20) = digits.parse::<u8>()
    {
        return Ok(StepKind::Key(KeyCode::Function(n)));
    }

    let mut chars = lower.chars();
    if let (Some(ch), None) = (chars.next(), chars.next())
        && ch.is_ascii_graphic()
    {
        return Ok(StepKind::Key(KeyCode::Char(ch)));
    }

    if lower.starts_with("scroll-") {
        return Err(ShortcutParseError::UnknownGesture(token.to_string()));
    }
    Err(ShortcutParseError::UnknownKey(token.to_string()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn ascii_round_trip_for_letters_digits_and_punctuation() {
        for input in [
            "a",
            "cmd+k",
            "ctrl+opt+shift+cmd+9",
            "cmd+,",
            "cmd++",
            "cmd+-",
            "cmd+/",
            "cmd+@",
            "+",
            ",",
            "fn+ctrl+a",
        ] {
            let parsed = Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap();
            let emitted = parsed.to_ascii();
            assert_eq!(emitted, input);
            assert_eq!(
                Shortcut::parse_ascii_for(&emitted, Platform::MacOs).unwrap(),
                parsed
            );
        }

        assert_eq!(
            Shortcut::parse_ascii("cmd+comma").unwrap().to_ascii(),
            "cmd+,"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+period").unwrap().to_ascii(),
            "cmd+."
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+dot").unwrap().to_ascii(),
            "cmd+."
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+plus").unwrap().to_ascii(),
            "cmd++"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+minus").unwrap().to_ascii(),
            "cmd+-"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+equal").unwrap().to_ascii(),
            "cmd+="
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+equals").unwrap().to_ascii(),
            "cmd+="
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+slash").unwrap().to_ascii(),
            "cmd+/"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+backslash").unwrap().to_ascii(),
            "cmd+\\"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+semicolon").unwrap().to_ascii(),
            "cmd+;"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+quote").unwrap().to_ascii(),
            "cmd+'"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+apostrophe").unwrap().to_ascii(),
            "cmd+'"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+grave").unwrap().to_ascii(),
            "cmd+`"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+backtick").unwrap().to_ascii(),
            "cmd+`"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+left-bracket")
                .unwrap()
                .to_ascii(),
            "cmd+["
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+right-bracket")
                .unwrap()
                .to_ascii(),
            "cmd+]"
        );
        assert_eq!(Shortcut::parse_ascii("cmd+K").unwrap().to_ascii(), "cmd+k");
        assert_eq!(Shortcut::parse_ascii("Cmd+k").unwrap().to_ascii(), "cmd+k");
        assert_eq!(
            Shortcut::parse_ascii("cmd+F5").unwrap().to_ascii(),
            "cmd+f5"
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+Escape").unwrap().to_ascii(),
            "cmd+escape"
        );
    }

    #[test]
    fn ascii_round_trip_for_chords_including_comma_and_at_steps() {
        for input in [
            "opt+cmd+k, cmd+r",
            "cmd+,, cmd+r",
            "cmd+k, ,, r",
            ",, cmd+r",
            "cmd+k, @",
            "@, @",
            "cmd+k, @, r",
            "scroll-up, scroll-down",
        ] {
            let parsed = Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap();
            assert_eq!(parsed.to_ascii(), input);
            assert_eq!(
                Shortcut::parse_ascii_for(&parsed.to_ascii(), Platform::MacOs).unwrap(),
                parsed
            );
            let discrete = DiscreteShortcut::parse_ascii_for(input, Platform::MacOs).unwrap();
            assert_eq!(discrete.to_ascii(), input);
        }
    }

    #[test]
    fn ascii_round_trip_for_function_keys_mouse_and_scroll() {
        for n in 1..=20 {
            let token = format!("f{n}");
            let parsed = Shortcut::parse_ascii(&token).unwrap();
            assert_eq!(parsed.to_ascii(), token);
            assert!(matches!(
                parsed,
                Shortcut::Discrete(ref d) if d.steps() == [Step {
                    kind: StepKind::Key(KeyCode::Function(n)),
                    modifiers: Modifiers::NONE,
                }]
            ));
        }

        for mouse in [
            "mouse-left",
            "mouse-right",
            "mouse-middle",
            "mouse-back",
            "mouse-forward",
        ] {
            let parsed = Shortcut::parse_ascii(mouse).unwrap();
            assert_eq!(parsed.to_ascii(), mouse);
            assert_eq!(parsed.kind(), ShortcutKind::Discrete);
        }

        for scroll in [
            "scroll-up @0",
            "opt+scroll-down @0.5",
            "shift+scroll-left @1",
            "ctrl+scroll-right @0.25",
        ] {
            let parsed = Shortcut::parse_ascii(scroll).unwrap();
            assert_eq!(parsed.to_ascii(), scroll);
            assert_eq!(parsed.kind(), ShortcutKind::Continuous);
        }

        let bare_scroll = Shortcut::parse_ascii("opt+scroll-up").unwrap();
        assert_eq!(bare_scroll.kind(), ShortcutKind::Discrete);
        assert_eq!(bare_scroll.to_ascii(), "opt+scroll-up");

        let discrete_scroll = Shortcut::Discrete(DiscreteShortcut::single(Step {
            kind: StepKind::Scroll(ScrollDirection::Up),
            modifiers: Modifiers::NONE,
        }));
        assert_eq!(
            Shortcut::parse_ascii(&discrete_scroll.to_ascii()).unwrap(),
            discrete_scroll
        );
    }

    #[test]
    fn secondary_expands_per_platform() {
        let mac = Shortcut::parse_ascii_for("secondary+k", Platform::MacOs).unwrap();
        let win = Shortcut::parse_ascii_for("secondary+k", Platform::Windows).unwrap();
        let linux = Shortcut::parse_ascii_for("secondary+k", Platform::Linux).unwrap();

        assert_eq!(mac.to_ascii(), "cmd+k");
        assert_eq!(win.to_ascii(), "ctrl+k");
        assert_eq!(linux.to_ascii(), "ctrl+k");
    }

    #[test]
    fn display_strings_match_platform_conventions() {
        let chord = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        assert_eq!(chord.display_string(Platform::MacOs), "⌥⌘K ⌘R");
        assert_eq!(chord.display_string(Platform::Windows), "Alt+Win+K Win+R");
        assert_eq!(chord.display_string(Platform::Linux), "Alt+Super+K Super+R");

        let comma = Shortcut::parse_ascii_for("cmd+,", Platform::MacOs).unwrap();
        assert_eq!(comma.display_string(Platform::MacOs), "⌘,");
        assert_eq!(
            Shortcut::parse_ascii("escape")
                .unwrap()
                .display_string(Platform::MacOs),
            "⎋"
        );
        assert_eq!(
            Shortcut::parse_ascii("escape")
                .unwrap()
                .display_string(Platform::Linux),
            "Esc"
        );
    }

    #[test]
    fn rejects_invalid_syntax_and_invariants() {
        assert_eq!(Shortcut::parse_ascii(""), Err(ShortcutParseError::Empty));
        assert_eq!(Shortcut::parse_ascii("   "), Err(ShortcutParseError::Empty));
        assert_eq!(
            Shortcut::parse_ascii("cmd+"),
            Err(ShortcutParseError::EmptyStep)
        );
        assert_eq!(
            Shortcut::parse_ascii("+k"),
            Err(ShortcutParseError::EmptyStep)
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd++k"),
            Err(ShortcutParseError::EmptyStep)
        );
        assert_eq!(
            Shortcut::parse_ascii(", cmd+r"),
            Err(ShortcutParseError::EmptyStep)
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+, cmd+r"),
            Err(ShortcutParseError::EmptyStep)
        );
        assert_eq!(
            Shortcut::parse_ascii("hyper+k"),
            Err(ShortcutParseError::UnknownModifier("hyper".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("f0"),
            Err(ShortcutParseError::UnknownKey("f0".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("f21"),
            Err(ShortcutParseError::UnknownKey("f21".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+k,cmd+r"),
            Err(ShortcutParseError::UnknownModifier("k,cmd".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+k, "),
            Err(ShortcutParseError::UnknownKey("k,".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("f01"),
            Err(ShortcutParseError::UnknownKey("f01".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up @"),
            Err(ShortcutParseError::MalformedSensitivity(String::new()))
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-diagonal"),
            Err(ShortcutParseError::UnknownGesture(
                "scroll-diagonal".to_string()
            ))
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+k @0.5"),
            Err(ShortcutParseError::SensitivityOnDiscrete)
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up, scroll-down @bad"),
            Err(ShortcutParseError::SensitivityOnDiscrete)
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up @1.5"),
            Err(ShortcutParseError::MalformedSensitivity("1.5".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up @-0.1"),
            Err(ShortcutParseError::MalformedSensitivity("-0.1".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up @NaN"),
            Err(ShortcutParseError::MalformedSensitivity("NaN".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("scroll-up @inf"),
            Err(ShortcutParseError::MalformedSensitivity("inf".to_string()))
        );
        assert_eq!(
            Shortcut::parse_ascii("cmd+k @0.5, cmd+r"),
            Err(ShortcutParseError::SensitivityOnDiscrete)
        );
        assert_eq!(DiscreteShortcut::try_new(vec![]), Err(EmptyShortcutError));
    }

    #[test]
    fn sensitivity_validates_bounds_and_canonicalizes_negative_zero() {
        assert!(Sensitivity::try_new(f64::NAN).is_err());
        assert!(Sensitivity::try_new(f64::INFINITY).is_err());
        assert!(Sensitivity::try_new(f64::NEG_INFINITY).is_err());
        assert!(Sensitivity::try_new(-0.01).is_err());
        assert!(Sensitivity::try_new(1.01).is_err());

        let pos_zero = Sensitivity::try_new(0.0).unwrap();
        let neg_zero = Sensitivity::try_new(-0.0).unwrap();
        assert_eq!(pos_zero, neg_zero);
        assert_eq!(neg_zero.get().to_bits(), 0.0_f64.to_bits());

        let mut set = HashSet::new();
        set.insert(pos_zero);
        assert!(set.contains(&neg_zero));
    }

    #[test]
    fn layout_exclusive_family_identifies_iso_and_jis_keys() {
        assert_eq!(
            KeyCode::IsoSection.layout_exclusive_family(),
            Some(KeyboardLayoutFamily::Iso)
        );
        for key in [
            KeyCode::JisYen,
            KeyCode::JisUnderscore,
            KeyCode::JisKeypadComma,
            KeyCode::JisEisu,
            KeyCode::JisKana,
        ] {
            assert_eq!(
                key.layout_exclusive_family(),
                Some(KeyboardLayoutFamily::Jis)
            );
        }
        assert_eq!(KeyCode::Char('k').layout_exclusive_family(), None);
    }
}

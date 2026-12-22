use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::context::ContextScope;
use crate::shortcut::{
    KeyCode, KeyboardLayoutFamily, Modifiers, MouseButton, ScrollDirection, Shortcut, StepKind,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Occurrence {
    pub context_id: String,
    pub action_id: String,
    pub shortcut: Shortcut,
}

impl Occurrence {
    pub fn new(
        context_id: impl Into<String>,
        action_id: impl Into<String>,
        shortcut: Shortcut,
    ) -> Self {
        Self {
            context_id: context_id.into(),
            action_id: action_id.into(),
            shortcut,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TriggerSignature {
    Key {
        key: KeyCode,
        modifiers: Modifiers,
    },
    Mouse {
        button: MouseButton,
        modifiers: Modifiers,
    },
    Scroll {
        direction: ScrollDirection,
        modifiers: Modifiers,
    },
}

impl TriggerSignature {
    pub fn from_shortcut(shortcut: &Shortcut) -> Option<Self> {
        match shortcut {
            Shortcut::Discrete(discrete) => {
                if discrete.len() != 1 {
                    return None;
                }
                let step = &discrete.steps()[0];
                Some(match &step.kind {
                    StepKind::Key(key) => Self::Key {
                        key: key.clone(),
                        modifiers: step.modifiers,
                    },
                    StepKind::Mouse(button) => Self::Mouse {
                        button: *button,
                        modifiers: step.modifiers,
                    },
                    StepKind::Scroll(direction) => Self::Scroll {
                        direction: *direction,
                        modifiers: step.modifiers,
                    },
                })
            }
            Shortcut::Continuous(continuous) => Some(Self::Scroll {
                direction: continuous.kind().scroll_direction(),
                modifiers: continuous.modifiers(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnsupportedReason {
    MultiStepInGlobal,
    ContinuousInGlobal,
    NonKeyTriggerInGlobal,
    UnsupportedModifierInGlobal,
    UnsupportedKeyInGlobal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConflictSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Conflict {
    Duplicate {
        occurrences: Vec<Occurrence>,
    },
    UnreachablePrefix {
        blocker: Occurrence,
        blocked: Occurrence,
    },
    SystemShared {
        action: Occurrence,
    },
    MenuCollision {
        action: Occurrence,
        menu_item_title: String,
    },
    ShadowedByGlobal {
        local: Occurrence,
        global: Occurrence,
    },
    UnsupportedInScope {
        occurrence: Occurrence,
        reason: UnsupportedReason,
    },
    LayoutExclusiveKey {
        occurrence: Occurrence,
        layout: KeyboardLayoutFamily,
    },
}

impl Conflict {
    pub fn severity(&self) -> ConflictSeverity {
        match self {
            Self::Duplicate { occurrences } => {
                let mut seen_contexts = HashSet::new();
                let has_same_context_pair = occurrences
                    .iter()
                    .any(|occurrence| !seen_contexts.insert(occurrence.context_id.as_str()));
                if has_same_context_pair {
                    ConflictSeverity::Error
                } else {
                    ConflictSeverity::Warning
                }
            }
            Self::UnreachablePrefix { blocker, blocked } => {
                if blocker.context_id == blocked.context_id {
                    ConflictSeverity::Error
                } else {
                    ConflictSeverity::Warning
                }
            }
            Self::ShadowedByGlobal { .. } | Self::UnsupportedInScope { .. } => {
                ConflictSeverity::Error
            }
            Self::SystemShared { .. }
            | Self::MenuCollision { .. }
            | Self::LayoutExclusiveKey { .. } => ConflictSeverity::Warning,
        }
    }

    pub fn occurrences(&self) -> Vec<&Occurrence> {
        match self {
            Self::Duplicate { occurrences } => occurrences.iter().collect(),
            Self::UnreachablePrefix { blocker, blocked } => vec![blocker, blocked],
            Self::SystemShared { action } | Self::MenuCollision { action, .. } => vec![action],
            Self::ShadowedByGlobal { local, global } => vec![local, global],
            Self::UnsupportedInScope { occurrence, .. }
            | Self::LayoutExclusiveKey { occurrence, .. } => vec![occurrence],
        }
    }

    pub fn involves(&self, context_id: &str, action_id: &str) -> bool {
        self.occurrences().into_iter().any(|occurrence| {
            occurrence.context_id == context_id && occurrence.action_id == action_id
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SystemHotKey {
    pub key: KeyCode,
    pub modifiers: Modifiers,
}

impl SystemHotKey {
    pub fn new(key: KeyCode, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    pub fn from_shortcut(shortcut: &Shortcut) -> Option<Self> {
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
        Some(Self {
            key: key.clone(),
            modifiers: step.modifiers,
        })
    }
}

pub trait SystemShortcutsProvider: Send + Sync {
    fn current_system_shortcuts(&self) -> HashSet<SystemHotKey>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultSystemShortcuts;

impl DefaultSystemShortcuts {
    pub fn new() -> Self {
        Self
    }
}

impl SystemShortcutsProvider for DefaultSystemShortcuts {
    fn current_system_shortcuts(&self) -> HashSet<SystemHotKey> {
        let mut keys = HashSet::new();
        let mut insert = |key: KeyCode, modifiers: Modifiers| {
            keys.insert(SystemHotKey::new(key, modifiers));
        };

        #[cfg(target_os = "macos")]
        {
            let cmd = Modifiers {
                platform: true,
                ..Modifiers::NONE
            };
            let ctrl = Modifiers {
                control: true,
                ..Modifiers::NONE
            };
            let cmd_shift = Modifiers {
                platform: true,
                shift: true,
                ..Modifiers::NONE
            };
            let opt_cmd = Modifiers {
                alt: true,
                platform: true,
                ..Modifiers::NONE
            };
            let ctrl_cmd = Modifiers {
                control: true,
                platform: true,
                ..Modifiers::NONE
            };
            insert(KeyCode::Space, cmd);
            insert(KeyCode::Space, ctrl);
            insert(KeyCode::Tab, cmd);
            insert(KeyCode::Tab, cmd_shift);
            insert(KeyCode::Char('3'), cmd_shift);
            insert(KeyCode::Char('4'), cmd_shift);
            insert(KeyCode::Char('5'), cmd_shift);
            insert(KeyCode::Up, ctrl);
            insert(KeyCode::Down, ctrl);
            insert(KeyCode::Left, ctrl);
            insert(KeyCode::Right, ctrl);
            insert(KeyCode::Escape, opt_cmd);
            insert(KeyCode::Char('q'), ctrl_cmd);
        }

        #[cfg(not(target_os = "macos"))]
        {
            let alt = Modifiers {
                alt: true,
                ..Modifiers::NONE
            };
            insert(KeyCode::Tab, alt);
            insert(KeyCode::Function(4), alt);
        }

        keys
    }
}

pub fn is_supported_global_key(key: &KeyCode) -> bool {
    match key {
        KeyCode::Char(c) => {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(
                    c,
                    '`' | '-' | '=' | '[' | ']' | '\\' | ';' | '\'' | ',' | '.' | '/'
                )
        }
        KeyCode::Enter
        | KeyCode::Tab
        | KeyCode::Space
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Escape
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Home
        | KeyCode::End
        | KeyCode::PageUp
        | KeyCode::PageDown => true,
        KeyCode::Function(1..=20) => true,
        KeyCode::Function(_)
        | KeyCode::IsoSection
        | KeyCode::JisYen
        | KeyCode::JisUnderscore
        | KeyCode::JisKeypadComma
        | KeyCode::JisEisu
        | KeyCode::JisKana
        | KeyCode::Named(_) => false,
    }
}

pub struct ConflictAnalyzer;

impl ConflictAnalyzer {
    pub fn analyze(
        bindings: &[Occurrence],
        mutually_exclusive_contexts: &[BTreeSet<String>],
        system_shortcuts: &HashSet<SystemHotKey>,
        context_scopes: &BTreeMap<String, ContextScope>,
    ) -> Vec<Conflict> {
        let mut conflicts = Vec::new();
        conflicts.extend(detect_duplicates(bindings, mutually_exclusive_contexts));
        conflicts.extend(detect_unreachable_prefixes(
            bindings,
            mutually_exclusive_contexts,
        ));
        conflicts.extend(detect_system_shared(bindings, system_shortcuts));
        conflicts.extend(detect_shadowed_by_global(bindings, context_scopes));
        conflicts.extend(detect_unsupported_in_scope(bindings, context_scopes));
        conflicts.extend(detect_layout_exclusive_keys(bindings));
        conflicts
    }
}

pub fn detect_menu_collisions(
    bindings: &[Occurrence],
    menu_shortcuts: &HashMap<SystemHotKey, String>,
) -> Vec<Conflict> {
    let mut conflicts = Vec::new();
    for occurrence in bindings {
        let Some(hotkey) = SystemHotKey::from_shortcut(&occurrence.shortcut) else {
            continue;
        };
        if let Some(title) = menu_shortcuts.get(&hotkey) {
            conflicts.push(Conflict::MenuCollision {
                action: occurrence.clone(),
                menu_item_title: title.clone(),
            });
        }
    }
    conflicts
}

fn detect_duplicates(bindings: &[Occurrence], mutex: &[BTreeSet<String>]) -> Vec<Conflict> {
    let mut groups: Vec<Vec<Occurrence>> = Vec::new();
    let mut index_by_sig: HashMap<TriggerSignature, usize> = HashMap::new();

    for occurrence in bindings {
        let Some(signature) = TriggerSignature::from_shortcut(&occurrence.shortcut) else {
            continue;
        };
        if let Some(&idx) = index_by_sig.get(&signature) {
            groups[idx].push(occurrence.clone());
        } else {
            index_by_sig.insert(signature, groups.len());
            groups.push(vec![occurrence.clone()]);
        }
    }

    groups
        .into_iter()
        .filter(|occurrences| occurrences.len() > 1 && any_pair_can_coactivate(occurrences, mutex))
        .map(|occurrences| Conflict::Duplicate { occurrences })
        .collect()
}

fn detect_unreachable_prefixes(
    bindings: &[Occurrence],
    mutex: &[BTreeSet<String>],
) -> Vec<Conflict> {
    let mut conflicts = Vec::new();
    for (i, blocker) in bindings.iter().enumerate() {
        let Shortcut::Discrete(blocker_discrete) = &blocker.shortcut else {
            continue;
        };
        let blocker_steps = blocker_discrete.steps();
        for (j, blocked) in bindings.iter().enumerate() {
            if i == j {
                continue;
            }
            let Shortcut::Discrete(blocked_discrete) = &blocked.shortcut else {
                continue;
            };
            let blocked_steps = blocked_discrete.steps();
            if blocker_steps.len() < blocked_steps.len()
                && blocked_steps.starts_with(blocker_steps)
                && can_coactivate(&blocker.context_id, &blocked.context_id, mutex)
            {
                conflicts.push(Conflict::UnreachablePrefix {
                    blocker: blocker.clone(),
                    blocked: blocked.clone(),
                });
            }
        }
    }
    conflicts
}

fn detect_system_shared(
    bindings: &[Occurrence],
    system_shortcuts: &HashSet<SystemHotKey>,
) -> Vec<Conflict> {
    if system_shortcuts.is_empty() {
        return Vec::new();
    }
    let mut conflicts = Vec::new();
    for occurrence in bindings {
        let Some(hotkey) = SystemHotKey::from_shortcut(&occurrence.shortcut) else {
            continue;
        };
        if system_shortcuts.contains(&hotkey) {
            conflicts.push(Conflict::SystemShared {
                action: occurrence.clone(),
            });
        }
    }
    conflicts
}

fn detect_shadowed_by_global(
    bindings: &[Occurrence],
    scopes: &BTreeMap<String, ContextScope>,
) -> Vec<Conflict> {
    let locals: Vec<(&Occurrence, TriggerSignature)> = bindings
        .iter()
        .filter(|occ| scopes.get(&occ.context_id) == Some(&ContextScope::Local))
        .filter_map(|occ| TriggerSignature::from_shortcut(&occ.shortcut).map(|sig| (occ, sig)))
        .collect();
    let globals: Vec<(&Occurrence, TriggerSignature)> = bindings
        .iter()
        .filter(|occ| scopes.get(&occ.context_id) == Some(&ContextScope::Global))
        .filter_map(|occ| TriggerSignature::from_shortcut(&occ.shortcut).map(|sig| (occ, sig)))
        .collect();

    let mut conflicts = Vec::new();
    for (global, global_sig) in &globals {
        for (local, local_sig) in &locals {
            if global_sig == local_sig {
                conflicts.push(Conflict::ShadowedByGlobal {
                    local: (*local).clone(),
                    global: (*global).clone(),
                });
            }
        }
    }
    conflicts
}

fn detect_unsupported_in_scope(
    bindings: &[Occurrence],
    scopes: &BTreeMap<String, ContextScope>,
) -> Vec<Conflict> {
    let mut conflicts = Vec::new();
    for occurrence in bindings {
        if scopes.get(&occurrence.context_id) != Some(&ContextScope::Global) {
            continue;
        }
        let reason = match &occurrence.shortcut {
            Shortcut::Continuous(_) => Some(UnsupportedReason::ContinuousInGlobal),
            Shortcut::Discrete(discrete) if discrete.is_multi_step() => {
                Some(UnsupportedReason::MultiStepInGlobal)
            }
            Shortcut::Discrete(discrete) => {
                let step = &discrete.steps()[0];
                match &step.kind {
                    StepKind::Mouse(_) | StepKind::Scroll(_) => {
                        Some(UnsupportedReason::NonKeyTriggerInGlobal)
                    }
                    StepKind::Key(_) if step.modifiers.function => {
                        Some(UnsupportedReason::UnsupportedModifierInGlobal)
                    }
                    StepKind::Key(key) if !is_supported_global_key(key) => {
                        Some(UnsupportedReason::UnsupportedKeyInGlobal)
                    }
                    StepKind::Key(_) => None,
                }
            }
        };
        if let Some(reason) = reason {
            conflicts.push(Conflict::UnsupportedInScope {
                occurrence: occurrence.clone(),
                reason,
            });
        }
    }
    conflicts
}

fn detect_layout_exclusive_keys(bindings: &[Occurrence]) -> Vec<Conflict> {
    bindings
        .iter()
        .filter_map(|occurrence| {
            let layout = occurrence.shortcut.layout_exclusive_family()?;
            Some(Conflict::LayoutExclusiveKey {
                occurrence: occurrence.clone(),
                layout,
            })
        })
        .collect()
}

fn can_coactivate(a: &str, b: &str, mutex: &[BTreeSet<String>]) -> bool {
    if a == b {
        return true;
    }
    !mutex
        .iter()
        .any(|group| group.contains(a) && group.contains(b))
}

fn any_pair_can_coactivate(occurrences: &[Occurrence], mutex: &[BTreeSet<String>]) -> bool {
    let ids: Vec<&str> = occurrences
        .iter()
        .map(|occurrence| occurrence.context_id.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.len() == 1 {
        return true;
    }
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            if can_coactivate(ids[i], ids[j], mutex) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Platform;

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn duplicate_severity_and_mutex_suppression() {
        let same_ctx = vec![
            Occurrence::new("app", "a", sc("cmd+k")),
            Occurrence::new("app", "b", sc("cmd+k")),
        ];
        let conflicts =
            ConflictAnalyzer::analyze(&same_ctx, &[], &HashSet::new(), &BTreeMap::new());
        assert_eq!(conflicts.len(), 1);
        assert!(matches!(conflicts[0], Conflict::Duplicate { .. }));
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Error);
        assert!(conflicts[0].involves("app", "a"));
        assert!(conflicts[0].involves("app", "b"));

        let cross_ctx = vec![
            Occurrence::new("mode.a", "act", sc("r")),
            Occurrence::new("mode.b", "act", sc("r")),
        ];
        let conflicts =
            ConflictAnalyzer::analyze(&cross_ctx, &[], &HashSet::new(), &BTreeMap::new());
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Warning);

        let mutex = vec![BTreeSet::from(["mode.a".to_string(), "mode.b".to_string()])];
        assert!(
            ConflictAnalyzer::analyze(&cross_ctx, &mutex, &HashSet::new(), &BTreeMap::new())
                .is_empty()
        );

        let mixed_with_same_ctx_pair = vec![
            Occurrence::new("app", "open", sc("cmd+k")),
            Occurrence::new("app", "save", sc("cmd+k")),
            Occurrence::new("editor", "find", sc("cmd+k")),
        ];
        let conflicts = ConflictAnalyzer::analyze(
            &mixed_with_same_ctx_pair,
            &[],
            &HashSet::new(),
            &BTreeMap::new(),
        );
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Error);
    }

    #[test]
    fn continuous_and_discrete_scroll_collide_on_trigger_signature() {
        let bindings = vec![
            Occurrence::new("canvas", "scroll_once", sc("opt+scroll-up")),
            Occurrence::new("canvas", "rotate", sc("opt+scroll-up @0.5")),
        ];
        let conflicts =
            ConflictAnalyzer::analyze(&bindings, &[], &HashSet::new(), &BTreeMap::new());
        assert_eq!(conflicts.len(), 1);
        assert!(matches!(conflicts[0], Conflict::Duplicate { .. }));
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Error);
    }

    #[test]
    fn detects_unreachable_prefix_within_and_across_contexts() {
        let within = vec![
            Occurrence::new("app", "short", sc("opt+cmd+k")),
            Occurrence::new("app", "chord", sc("opt+cmd+k, cmd+r")),
        ];
        let conflicts = ConflictAnalyzer::analyze(&within, &[], &HashSet::new(), &BTreeMap::new());
        assert_eq!(conflicts.len(), 1);
        assert!(matches!(
            &conflicts[0],
            Conflict::UnreachablePrefix { blocker, blocked }
                if blocker.action_id == "short" && blocked.action_id == "chord"
        ));
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Error);

        let cross = vec![
            Occurrence::new("app", "short", sc("opt+cmd+k")),
            Occurrence::new("editor", "chord", sc("opt+cmd+k, cmd+r")),
        ];
        let conflicts = ConflictAnalyzer::analyze(&cross, &[], &HashSet::new(), &BTreeMap::new());
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].severity(), ConflictSeverity::Warning);

        let mutex = vec![BTreeSet::from(["app".to_string(), "editor".to_string()])];
        assert!(
            ConflictAnalyzer::analyze(&cross, &mutex, &HashSet::new(), &BTreeMap::new()).is_empty()
        );
    }

    #[test]
    fn detects_shadowed_by_global_and_all_unsupported_global_reasons() {
        let scopes = BTreeMap::from([
            ("local".to_string(), ContextScope::Local),
            ("global".to_string(), ContextScope::Global),
        ]);
        let bindings = vec![
            Occurrence::new("local", "palette", sc("cmd+k")),
            Occurrence::new("global", "hotkey", sc("cmd+k")),
            Occurrence::new("global", "chord", sc("opt+cmd+k, cmd+r")),
            Occurrence::new("global", "cont", sc("opt+scroll-up @0.5")),
            Occurrence::new("global", "mouse", sc("cmd+mouse-middle")),
            Occurrence::new("global", "fn_mod", sc("fn+k")),
            Occurrence::new("global", "iso_key", sc("ctrl+opt+iso-section")),
        ];
        let conflicts = ConflictAnalyzer::analyze(&bindings, &[], &HashSet::new(), &scopes);

        assert!(conflicts.iter().any(|c| {
            matches!(c, Conflict::ShadowedByGlobal { local, global }
                if local.context_id == "local" && global.context_id == "global")
                && c.severity() == ConflictSeverity::Error
        }));
        for (action_id, expected_reason) in [
            ("chord", UnsupportedReason::MultiStepInGlobal),
            ("cont", UnsupportedReason::ContinuousInGlobal),
            ("mouse", UnsupportedReason::NonKeyTriggerInGlobal),
            ("fn_mod", UnsupportedReason::UnsupportedModifierInGlobal),
            ("iso_key", UnsupportedReason::UnsupportedKeyInGlobal),
        ] {
            assert!(
                conflicts.iter().any(|c| {
                    matches!(c, Conflict::UnsupportedInScope { occurrence, reason }
                        if occurrence.action_id == action_id && *reason == expected_reason)
                        && c.severity() == ConflictSeverity::Error
                }),
                "missing unsupported conflict for {action_id}"
            );
        }
    }

    #[test]
    fn detects_layout_exclusive_system_shared_and_menu_collision() {
        let iso = Occurrence::new("app", "iso", sc("iso-section"));
        let jis = Occurrence::new("app", "jis", sc("jis-yen"));
        let spotlight = Occurrence::new("app", "spot", sc("cmd+space"));

        let mut system = HashSet::new();
        system.insert(SystemHotKey::from_shortcut(&spotlight.shortcut).unwrap());

        let conflicts = ConflictAnalyzer::analyze(
            &[iso.clone(), jis.clone(), spotlight.clone()],
            &[],
            &system,
            &BTreeMap::new(),
        );
        assert!(conflicts.iter().any(|c| {
            matches!(c, Conflict::LayoutExclusiveKey { occurrence, layout: KeyboardLayoutFamily::Iso }
                if occurrence == &iso)
                && c.severity() == ConflictSeverity::Warning
        }));
        assert!(conflicts.iter().any(|c| {
            matches!(c, Conflict::LayoutExclusiveKey { occurrence, layout: KeyboardLayoutFamily::Jis }
                if occurrence == &jis)
                && c.severity() == ConflictSeverity::Warning
        }));
        assert!(conflicts.iter().any(|c| {
            matches!(c, Conflict::SystemShared { action } if action == &spotlight)
                && c.severity() == ConflictSeverity::Warning
        }));

        let mut menu = HashMap::new();
        let save = Occurrence::new("app", "save", sc("cmd+s"));
        menu.insert(
            SystemHotKey::from_shortcut(&save.shortcut).unwrap(),
            "Save Document".to_string(),
        );
        let menu_conflicts = detect_menu_collisions(&[save, iso], &menu);
        assert_eq!(menu_conflicts.len(), 1);
        assert!(matches!(
            &menu_conflicts[0],
            Conflict::MenuCollision { action, menu_item_title }
                if action.action_id == "save" && menu_item_title == "Save Document"
        ));
        assert_eq!(menu_conflicts[0].severity(), ConflictSeverity::Warning);
    }

    #[test]
    fn default_system_shortcuts_is_non_empty() {
        let shortcuts = DefaultSystemShortcuts::new().current_system_shortcuts();
        assert!(!shortcuts.is_empty());
        #[cfg(target_os = "macos")]
        assert!(shortcuts.contains(&SystemHotKey::from_shortcut(&sc("cmd+space")).unwrap()));
    }
}

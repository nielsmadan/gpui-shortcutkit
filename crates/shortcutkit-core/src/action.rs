use thiserror::Error;

use crate::shortcut::{Shortcut, ShortcutKind};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionRef {
    pub context_id: String,
    pub action_id: String,
}

impl ActionRef {
    pub fn new(context_id: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            context_id: context_id.into(),
            action_id: action_id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BindingId {
    pub action_ref: ActionRef,
    pub slot_index: usize,
}

impl BindingId {
    pub fn new(action_ref: ActionRef, slot_index: usize) -> Self {
        Self {
            action_ref,
            slot_index,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ActionDefinitionError {
    #[error("action `{action_id}` expects {expected:?} shortcuts, got {actual:?} (`{shortcut}`)")]
    ShortcutKindMismatch {
        action_id: String,
        expected: ShortcutKind,
        actual: ShortcutKind,
        shortcut: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortcutActionDefinition {
    pub id: &'static str,
    pub display_name: String,
    pub description: Option<String>,
    pub kind: ShortcutKind,
    pub default_shortcuts: Vec<Shortcut>,
    pub allows_key_repeat: bool,
    pub include_in_palette: bool,
    pub search_keywords: Vec<String>,
}

impl ShortcutActionDefinition {
    pub fn try_new(
        id: &'static str,
        display_name: impl Into<String>,
        kind: ShortcutKind,
        default_shortcuts: Vec<Shortcut>,
    ) -> Result<Self, ActionDefinitionError> {
        let definition = Self {
            id,
            display_name: display_name.into(),
            description: None,
            kind,
            default_shortcuts,
            allows_key_repeat: true,
            include_in_palette: true,
            search_keywords: Vec::new(),
        };
        definition.validate()?;
        Ok(definition)
    }

    pub fn try_from_defaults(
        id: &'static str,
        display_name: impl Into<String>,
        default_shortcuts: Vec<Shortcut>,
    ) -> Result<Self, ActionDefinitionError> {
        let kind = default_shortcuts
            .first()
            .map(Shortcut::kind)
            .unwrap_or(ShortcutKind::Discrete);
        Self::try_new(id, display_name, kind, default_shortcuts)
    }

    pub fn validate(&self) -> Result<(), ActionDefinitionError> {
        if let Some(mismatch) = self
            .default_shortcuts
            .iter()
            .find(|shortcut| shortcut.kind() != self.kind)
        {
            return Err(ActionDefinitionError::ShortcutKindMismatch {
                action_id: self.id.to_string(),
                expected: self.kind,
                actual: mismatch.kind(),
                shortcut: mismatch.to_ascii(),
            });
        }
        Ok(())
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_allows_key_repeat(mut self, allows_key_repeat: bool) -> Self {
        self.allows_key_repeat = allows_key_repeat;
        self
    }

    pub fn with_include_in_palette(mut self, include_in_palette: bool) -> Self {
        self.include_in_palette = include_in_palette;
        self
    }

    pub fn with_search_keywords(
        mut self,
        keywords: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.search_keywords = keywords.into_iter().map(Into::into).collect();
        self
    }
}

pub trait ShortcutAction: Copy + Eq + std::hash::Hash + Send + Sync + 'static {
    fn all() -> &'static [Self];
    fn id(self) -> &'static str;
    fn from_id(id: &str) -> Option<Self>;
    fn definition(self) -> ShortcutActionDefinition;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShortcutDispatch {
    Discrete,
    Continuous { magnitude: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionFiredSource {
    Shortcut,
    Programmatic,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ActionFiredEvent {
    pub context_id: String,
    pub action_id: String,
    pub source: ActionFiredSource,
}

impl ActionFiredEvent {
    pub fn new(
        context_id: impl Into<String>,
        action_id: impl Into<String>,
        source: ActionFiredSource,
    ) -> Self {
        Self {
            context_id: context_id.into(),
            action_id: action_id.into(),
            source,
        }
    }
}

#[macro_export]
macro_rules! define_actions {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident {
                    $($fields:tt)*
                }
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                $variant,
            )*
        }

        impl $crate::action::ShortcutAction for $name {
            fn all() -> &'static [Self] {
                &[$(Self::$variant,)*]
            }

            fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $crate::__define_actions_id!($($fields)*),)*
                }
            }

            fn from_id(id: &str) -> Option<Self> {
                match id {
                    $($crate::__define_actions_id!($($fields)*) => Some(Self::$variant),)*
                    _ => None,
                }
            }

            fn definition(self) -> $crate::action::ShortcutActionDefinition {
                match self {
                    $(Self::$variant => $crate::__define_actions_def!($($fields)*),)*
                }
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __define_actions_id {
    (id: $id:literal $(, $($rest:tt)*)?) => {
        $id
    };
    ($key:ident : $val:expr $(, $($rest:tt)*)?) => {
        $crate::__define_actions_id!($($($rest)*)?)
    };
    () => {
        compile_error!("define_actions! variant missing required `id` field")
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __define_actions_display_name {
    (display_name: $val:expr $(, $($rest:tt)*)?) => {
        ::std::string::ToString::to_string(&$val)
    };
    ($key:ident : $val:expr $(, $($rest:tt)*)?) => {
        $crate::__define_actions_display_name!($($($rest)*)?)
    };
    () => {
        compile_error!("define_actions! variant missing required `display_name` field")
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __define_actions_apply {
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident;) => {};
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; id: $val:literal $(, $($rest:tt)*)?) => {
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; display_name: $val:expr $(, $($rest:tt)*)?) => {
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; description: $val:expr $(, $($rest:tt)*)?) => {
        $desc = Some(::std::string::ToString::to_string(&$val));
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; kind: $val:expr $(, $($rest:tt)*)?) => {
        $kind = Some($val);
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; defaults: [$($s:literal),* $(,)?] $(, $($rest:tt)*)?) => {
        $defaults = vec![$($crate::shortcut::Shortcut::parse_ascii($s).expect("invalid default shortcut"),)*];
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; allows_key_repeat: $val:expr $(, $($rest:tt)*)?) => {
        $repeat = $val;
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; include_in_palette: $val:expr $(, $($rest:tt)*)?) => {
        $palette = $val;
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
    ($desc:ident, $kind:ident, $defaults:ident, $repeat:ident, $palette:ident, $keywords:ident; search_keywords: [$($kw:expr),* $(,)?] $(, $($rest:tt)*)?) => {
        $keywords = vec![$(::std::string::ToString::to_string(&$kw),)*];
        $crate::__define_actions_apply!($desc, $kind, $defaults, $repeat, $palette, $keywords; $($($rest)*)?);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __define_actions_def {
    ($($fields:tt)*) => {{
        #[allow(unused_assignments, unused_mut)]
        {
            let id: &'static str = $crate::__define_actions_id!($($fields)*);
            let display_name: String = $crate::__define_actions_display_name!($($fields)*);
            let mut description: Option<String> = None;
            let mut kind: Option<$crate::shortcut::ShortcutKind> = None;
            let mut defaults: Vec<$crate::shortcut::Shortcut> = Vec::new();
            let mut allows_key_repeat = true;
            let mut include_in_palette = true;
            let mut search_keywords: Vec<String> = Vec::new();
            $crate::__define_actions_apply!(
                description, kind, defaults, allows_key_repeat, include_in_palette, search_keywords;
                $($fields)*
            );
            let mut def = match kind {
                Some(kind) => {
                    $crate::action::ShortcutActionDefinition::try_new(id, display_name, kind, defaults)
                }
                None => {
                    $crate::action::ShortcutActionDefinition::try_from_defaults(id, display_name, defaults)
                }
            }
            .expect("invalid shortcut action definition");
            def.description = description;
            def.allows_key_repeat = allows_key_repeat;
            def.include_in_palette = include_in_palette;
            def.search_keywords = search_keywords;
            def
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Platform;

    define_actions! {
        enum SampleAction {
            Palette {
                id: "palette",
                display_name: "Command Palette",
                defaults: ["cmd+k"],
                description: "Open the command palette",
                allows_key_repeat: false,
                search_keywords: ["find", "commands"],
            },
            Rotate {
                id: "rotate",
                display_name: "Rotate",
                kind: ShortcutKind::Continuous,
                defaults: ["opt+scroll-up @0.5"],
                include_in_palette: false,
            },
            Unbound {
                id: "unbound",
                display_name: "Unbound Action",
            },
        }
    }

    #[test]
    fn define_actions_implements_trait_and_metadata() {
        assert_eq!(
            SampleAction::all(),
            &[
                SampleAction::Palette,
                SampleAction::Rotate,
                SampleAction::Unbound
            ]
        );
        assert_eq!(
            SampleAction::from_id("palette"),
            Some(SampleAction::Palette)
        );
        assert_eq!(SampleAction::from_id("rotate"), Some(SampleAction::Rotate));
        assert_eq!(SampleAction::from_id("missing"), None);
        assert_eq!(SampleAction::Palette.id(), "palette");

        let palette = SampleAction::Palette.definition();
        assert_eq!(palette.id, "palette");
        assert_eq!(palette.display_name, "Command Palette");
        assert_eq!(
            palette.description.as_deref(),
            Some("Open the command palette")
        );
        assert_eq!(palette.kind, ShortcutKind::Discrete);
        assert!(!palette.allows_key_repeat);
        assert!(palette.include_in_palette);
        assert_eq!(palette.search_keywords, vec!["find", "commands"]);
        assert_eq!(
            palette.default_shortcuts,
            vec![Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap()]
        );

        let rotate = SampleAction::Rotate.definition();
        assert_eq!(rotate.kind, ShortcutKind::Continuous);
        assert!(!rotate.include_in_palette);
        assert!(rotate.allows_key_repeat);

        let unbound = SampleAction::Unbound.definition();
        assert_eq!(unbound.kind, ShortcutKind::Discrete);
        assert!(unbound.default_shortcuts.is_empty());
        assert!(unbound.allows_key_repeat);
        assert!(unbound.include_in_palette);
    }

    #[test]
    fn rejects_mixed_and_mismatched_default_shortcuts() {
        let discrete = Shortcut::parse_ascii("cmd+k").unwrap();
        let continuous = Shortcut::parse_ascii("opt+scroll-up @0.5").unwrap();

        let err = ShortcutActionDefinition::try_from_defaults(
            "mixed",
            "Mixed",
            vec![discrete.clone(), continuous.clone()],
        )
        .unwrap_err();
        assert_eq!(
            err,
            ActionDefinitionError::ShortcutKindMismatch {
                action_id: "mixed".to_string(),
                expected: ShortcutKind::Discrete,
                actual: ShortcutKind::Continuous,
                shortcut: continuous.to_ascii(),
            }
        );

        let err = ShortcutActionDefinition::try_new(
            "wrong",
            "Wrong",
            ShortcutKind::Continuous,
            vec![discrete.clone()],
        )
        .unwrap_err();
        assert_eq!(
            err,
            ActionDefinitionError::ShortcutKindMismatch {
                action_id: "wrong".to_string(),
                expected: ShortcutKind::Continuous,
                actual: ShortcutKind::Discrete,
                shortcut: discrete.to_ascii(),
            }
        );
    }

    #[test]
    fn binding_id_and_action_fired_event_preserve_fields() {
        let action_ref = ActionRef::new("app", "palette");
        let binding = BindingId::new(action_ref.clone(), 1);
        assert_eq!(binding.action_ref, action_ref);
        assert_eq!(binding.slot_index, 1);

        let event = ActionFiredEvent::new("app", "palette", ActionFiredSource::Shortcut);
        assert_eq!(event.context_id, "app");
        assert_eq!(event.action_id, "palette");
        assert_eq!(event.source, ActionFiredSource::Shortcut);
    }
}

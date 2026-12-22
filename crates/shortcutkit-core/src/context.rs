use crate::action::{ShortcutAction, ShortcutActionDefinition};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextScope {
    Local,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivationId(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct ContextDescriptor {
    pub id: String,
    pub display_name: String,
    pub scope: ContextScope,
    pub include_in_settings: bool,
    pub actions: Vec<ShortcutActionDefinition>,
}

pub fn derive_context_display_name(id: &str) -> String {
    id.split('.')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let mut chars = segment.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

#[derive(Debug, Clone)]
pub struct ContextSpec {
    id: String,
    display_name: Option<String>,
    scope: ContextScope,
    include_in_settings: bool,
    actions: Vec<ShortcutActionDefinition>,
}

impl ContextSpec {
    pub fn local<A: ShortcutAction>(id: impl Into<String>) -> Self {
        let actions = A::all()
            .iter()
            .copied()
            .map(ShortcutAction::definition)
            .collect();
        Self::local_with_actions(id, actions)
    }

    pub fn global<A: ShortcutAction>(id: impl Into<String>) -> Self {
        let actions = A::all()
            .iter()
            .copied()
            .map(ShortcutAction::definition)
            .collect();
        Self::global_with_actions(id, actions)
    }

    pub fn local_with_actions(
        id: impl Into<String>,
        actions: Vec<ShortcutActionDefinition>,
    ) -> Self {
        Self {
            id: id.into(),
            display_name: None,
            scope: ContextScope::Local,
            include_in_settings: true,
            actions,
        }
    }

    pub fn global_with_actions(
        id: impl Into<String>,
        actions: Vec<ShortcutActionDefinition>,
    ) -> Self {
        Self {
            id: id.into(),
            display_name: None,
            scope: ContextScope::Global,
            include_in_settings: true,
            actions,
        }
    }

    pub fn display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = Some(display_name.into());
        self
    }

    pub fn include_in_settings(mut self, include_in_settings: bool) -> Self {
        self.include_in_settings = include_in_settings;
        self
    }

    pub fn build(self) -> ContextDescriptor {
        let display_name = self
            .display_name
            .unwrap_or_else(|| derive_context_display_name(&self.id));
        ContextDescriptor {
            id: self.id,
            display_name,
            scope: self.scope,
            include_in_settings: self.include_in_settings,
            actions: self.actions,
        }
    }
}

impl From<ContextSpec> for ContextDescriptor {
    fn from(spec: ContextSpec) -> Self {
        spec.build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::define_actions;

    define_actions! {
        enum DemoAction {
            Ping {
                id: "ping",
                display_name: "Ping",
                defaults: ["p"],
            },
        }
    }

    #[test]
    fn derives_display_name_from_dotted_id() {
        assert_eq!(
            derive_context_display_name("canvas.shared"),
            "Canvas / Shared"
        );
        assert_eq!(derive_context_display_name("app"), "App");
        assert_eq!(derive_context_display_name("a..b.c"), "A / B / C");
        assert_eq!(derive_context_display_name(""), "");
    }

    #[test]
    fn context_spec_builds_local_and_global_descriptors() {
        let local = ContextSpec::local::<DemoAction>("canvas.shared").build();
        assert_eq!(local.id, "canvas.shared");
        assert_eq!(local.display_name, "Canvas / Shared");
        assert_eq!(local.scope, ContextScope::Local);
        assert!(local.include_in_settings);
        assert_eq!(local.actions.len(), 1);

        let global = ContextSpec::global::<DemoAction>("global.hotkeys")
            .display_name("System Hotkeys")
            .include_in_settings(false)
            .build();
        assert_eq!(global.id, "global.hotkeys");
        assert_eq!(global.display_name, "System Hotkeys");
        assert_eq!(global.scope, ContextScope::Global);
        assert!(!global.include_in_settings);
        assert_eq!(global.actions.len(), 1);
    }
}

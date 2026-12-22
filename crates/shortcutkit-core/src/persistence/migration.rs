use thiserror::Error;

use crate::action::ActionRef;
use crate::persistence::RawState;

pub type CustomMigrationFn = Box<dyn Fn(&mut RawState) -> Result<(), String> + Send + Sync>;

pub enum ShortcutMigration {
    RenameAction {
        context: String,
        from: String,
        to: String,
    },
    MoveAction {
        from: ActionRef,
        to: ActionRef,
    },
    ResetOverride {
        context: String,
        action: String,
    },
    RenameContext {
        from: String,
        to: String,
    },
    Custom(CustomMigrationFn),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("migration step {step_index} failed: {message}")]
pub struct MigrationError {
    pub step_index: usize,
    pub message: String,
}

// Applies all migrations to a working copy so any failure leaves `state` untouched.
pub fn apply_migrations(
    migrations: &[ShortcutMigration],
    state: &mut RawState,
) -> Result<Vec<String>, MigrationError> {
    let mut working = state.clone();
    let mut warnings = Vec::new();
    for (step_index, migration) in migrations.iter().enumerate() {
        apply_one(migration, &mut working, &mut warnings).map_err(|message| MigrationError {
            step_index,
            message,
        })?;
    }
    *state = working;
    Ok(warnings)
}

fn apply_one(
    migration: &ShortcutMigration,
    state: &mut RawState,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    match migration {
        ShortcutMigration::RenameAction { context, from, to } => {
            if from == to {
                return Ok(());
            }
            let Some(per_action) = state.overrides.get_mut(context) else {
                return Ok(());
            };
            let Some(value) = per_action.remove(from) else {
                return Ok(());
            };
            if per_action.contains_key(to) {
                warnings.push(format!(
                    "renameAction: target {context}.{to} exists; source wins"
                ));
            }
            per_action.insert(to.clone(), value);
            if per_action.is_empty() {
                state.overrides.remove(context);
            }
            Ok(())
        }
        ShortcutMigration::MoveAction { from, to } => {
            if from == to {
                return Ok(());
            }
            let Some(value) = state.remove(&from.context_id, &from.action_id) else {
                return Ok(());
            };
            if state
                .overrides
                .get(&to.context_id)
                .is_some_and(|actions| actions.contains_key(&to.action_id))
            {
                warnings.push(format!(
                    "moveAction: target {}.{} exists; source wins",
                    to.context_id, to.action_id
                ));
            }
            state
                .overrides
                .entry(to.context_id.clone())
                .or_default()
                .insert(to.action_id.clone(), value);
            Ok(())
        }
        ShortcutMigration::ResetOverride { context, action } => {
            state.remove(context, action);
            Ok(())
        }
        ShortcutMigration::RenameContext { from, to } => {
            if from == to {
                return Ok(());
            }
            let Some(from_actions) = state.overrides.remove(from) else {
                return Ok(());
            };
            if from_actions.is_empty() {
                return Ok(());
            }
            let target = state.overrides.entry(to.clone()).or_default();
            for (action, value) in from_actions {
                if target.contains_key(&action) {
                    warnings.push(format!(
                        "renameContext: target {to}.{action} exists; source wins"
                    ));
                }
                target.insert(action, value);
            }
            Ok(())
        }
        ShortcutMigration::Custom(apply_fn) => apply_fn(state),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::{Platform, Shortcut};

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn renames_moves_resets_and_is_idempotent() {
        let mut state = RawState::default();
        state.set("app", "old_open", vec![sc("cmd+o")]);
        state.set("app", "new_open", vec![sc("cmd+shift+o")]);
        state.set("app", "drop_me", vec![sc("cmd+d")]);
        state.set("legacy", "run", vec![sc("cmd+r")]);

        let migrations = vec![
            ShortcutMigration::RenameAction {
                context: "app".to_string(),
                from: "old_open".to_string(),
                to: "new_open".to_string(),
            },
            ShortcutMigration::MoveAction {
                from: ActionRef::new("app", "new_open"),
                to: ActionRef::new("file", "open"),
            },
            ShortcutMigration::ResetOverride {
                context: "app".to_string(),
                action: "drop_me".to_string(),
            },
            ShortcutMigration::RenameContext {
                from: "legacy".to_string(),
                to: "modern".to_string(),
            },
        ];

        let warnings = apply_migrations(&migrations, &mut state).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("source wins"));
        assert_eq!(state.get("file", "open"), Some(&[sc("cmd+o")][..]));
        assert_eq!(state.get("modern", "run"), Some(&[sc("cmd+r")][..]));
        assert_eq!(state.get("app", "drop_me"), None);
        assert!(!state.overrides.contains_key("app"));
        assert!(!state.overrides.contains_key("legacy"));

        let snapshot = state.clone();
        let second_warnings = apply_migrations(&migrations, &mut state).unwrap();
        assert!(second_warnings.is_empty());
        assert_eq!(state, snapshot);
    }

    #[test]
    fn rolls_back_all_steps_when_a_later_migration_fails() {
        let mut state = RawState::default();
        state.set("app", "old", vec![sc("cmd+o")]);
        let original = state.clone();

        let migrations = vec![
            ShortcutMigration::RenameAction {
                context: "app".to_string(),
                from: "old".to_string(),
                to: "new".to_string(),
            },
            ShortcutMigration::Custom(Box::new(|_| Err("boom".to_string()))),
        ];

        let err = apply_migrations(&migrations, &mut state).unwrap_err();
        assert_eq!(err.step_index, 1);
        assert_eq!(err.message, "boom");
        assert_eq!(state, original);
    }

    #[test]
    fn rename_context_drops_empty_source_context() {
        let mut state = RawState::default();
        state
            .overrides
            .insert("empty_old".to_string(), std::collections::BTreeMap::new());

        let warnings = apply_migrations(
            &[ShortcutMigration::RenameContext {
                from: "empty_old".to_string(),
                to: "empty_new".to_string(),
            }],
            &mut state,
        )
        .unwrap();
        assert!(warnings.is_empty());
        assert!(!state.overrides.contains_key("empty_old"));
        assert!(!state.overrides.contains_key("empty_new"));
    }
}

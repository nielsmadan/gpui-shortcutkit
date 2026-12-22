use std::collections::HashSet;
use std::fmt;

use gpui::App;
use shortcutkit_core::headless::CommandId;

use crate::commands::GpuiCommand;

pub trait CommandProvider {
    fn commands(&self, query: &str, cx: &App) -> Vec<GpuiCommand>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandSourceError {
    EmptySourceId,
    DuplicateSourceId(String),
    ExpectedCustomCommandId {
        source_id: String,
    },
    NamespaceMismatch {
        source_id: String,
        found: String,
    },
    EmptyCommandId {
        source_id: String,
    },
    DuplicateCommandId {
        source_id: String,
        command_id: String,
    },
}

impl fmt::Display for CommandSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySourceId => f.write_str("command source ID must not be empty"),
            Self::DuplicateSourceId(id) => write!(f, "duplicate command source ID: {id}"),
            Self::ExpectedCustomCommandId { source_id } => {
                write!(
                    f,
                    "commands in source '{source_id}' must use CommandId::Custom"
                )
            }
            Self::NamespaceMismatch { source_id, found } => write!(
                f,
                "command namespace '{found}' does not match source '{source_id}'"
            ),
            Self::EmptyCommandId { source_id } => {
                write!(f, "command ID in source '{source_id}' must not be empty")
            }
            Self::DuplicateCommandId {
                source_id,
                command_id,
            } => write!(
                f,
                "duplicate command ID '{command_id}' in source '{source_id}'"
            ),
        }
    }
}

impl std::error::Error for CommandSourceError {}

pub fn validate_source_id(
    source_id: &str,
    existing_ids: &[&str],
) -> Result<(), CommandSourceError> {
    if source_id.is_empty() {
        return Err(CommandSourceError::EmptySourceId);
    }
    if existing_ids.contains(&source_id) {
        return Err(CommandSourceError::DuplicateSourceId(source_id.to_string()));
    }
    Ok(())
}

pub fn validate_source_commands(
    source_id: &str,
    commands: &[GpuiCommand],
) -> Result<(), CommandSourceError> {
    let mut seen = HashSet::with_capacity(commands.len());
    for command in commands {
        let (namespace, command_id) = match &command.id {
            CommandId::Custom {
                source_id: namespace,
                command_id,
            } => (namespace, command_id),
            CommandId::Action(_) => {
                return Err(CommandSourceError::ExpectedCustomCommandId {
                    source_id: source_id.to_string(),
                });
            }
        };
        if namespace != source_id {
            return Err(CommandSourceError::NamespaceMismatch {
                source_id: source_id.to_string(),
                found: namespace.clone(),
            });
        }
        if command_id.is_empty() {
            return Err(CommandSourceError::EmptyCommandId {
                source_id: source_id.to_string(),
            });
        }
        if !seen.insert(command_id.as_str()) {
            return Err(CommandSourceError::DuplicateCommandId {
                source_id: source_id.to_string(),
                command_id: command_id.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use shortcutkit_core::action::ActionRef;
    use shortcutkit_core::headless::Command;

    use super::*;
    use crate::commands::GpuiCommandAction;

    fn custom_cmd(source_id: &str, command_id: &str) -> GpuiCommand {
        Command {
            id: CommandId::Custom {
                source_id: source_id.to_string(),
                command_id: command_id.to_string(),
            },
            display_name: "Test".to_string(),
            subtitle: None,
            keywords: Vec::new(),
            shortcut: None,
            execute: GpuiCommandAction::custom(|_, _| {}),
        }
    }

    #[test]
    fn validates_source_ids_against_empty_and_duplicates() {
        assert_eq!(
            validate_source_id("", &[]),
            Err(CommandSourceError::EmptySourceId)
        );
        assert_eq!(
            validate_source_id("tips", &["tips", "recent"]),
            Err(CommandSourceError::DuplicateSourceId("tips".to_string()))
        );
        assert!(validate_source_id("docs", &["tips", "recent"]).is_ok());
    }

    #[test]
    fn validates_command_ids_for_custom_namespace_non_empty_and_uniqueness() {
        assert!(
            validate_source_commands("tips", &[custom_cmd("tips", "a"), custom_cmd("tips", "b")])
                .is_ok()
        );

        let action_cmd = Command {
            id: CommandId::Action(ActionRef::new("app", "open")),
            display_name: "Open".to_string(),
            subtitle: None,
            keywords: Vec::new(),
            shortcut: None,
            execute: GpuiCommandAction::RegistryAction(ActionRef::new("app", "open")),
        };
        assert_eq!(
            validate_source_commands("tips", &[action_cmd]),
            Err(CommandSourceError::ExpectedCustomCommandId {
                source_id: "tips".to_string(),
            })
        );
        assert_eq!(
            validate_source_commands("tips", &[custom_cmd("other", "a")]),
            Err(CommandSourceError::NamespaceMismatch {
                source_id: "tips".to_string(),
                found: "other".to_string(),
            })
        );
        assert_eq!(
            validate_source_commands("tips", &[custom_cmd("tips", "")]),
            Err(CommandSourceError::EmptyCommandId {
                source_id: "tips".to_string(),
            })
        );
        assert_eq!(
            validate_source_commands(
                "tips",
                &[custom_cmd("tips", "dup"), custom_cmd("tips", "dup")]
            ),
            Err(CommandSourceError::DuplicateCommandId {
                source_id: "tips".to_string(),
                command_id: "dup".to_string(),
            })
        );
    }
}

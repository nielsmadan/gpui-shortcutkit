use gpui::{App, Context, Entity, EventEmitter, Subscription, WindowId};
use shortcutkit_core::headless::{Command, CommandId, CommandList, ScoredCommand};

use crate::commands::provider::{
    CommandProvider, CommandSourceError, validate_source_commands, validate_source_id,
};
use crate::commands::{GpuiCommand, GpuiCommandAction, GpuiCommandList, GpuiScoredCommand};
use crate::registry::{GpuiShortcutRegistry, RegistryEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteEvent {
    CommandsChanged,
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

enum CommandSourceContent {
    Static(Vec<GpuiCommand>),
    Provider(Box<dyn CommandProvider>),
}

struct CommandSource {
    id: String,
    content: CommandSourceContent,
}

impl CommandSource {
    fn gather(&self, query: &str, cx: &App) -> (Vec<GpuiCommand>, Option<CommandSourceError>) {
        match &self.content {
            CommandSourceContent::Static(commands) => (commands.clone(), None),
            CommandSourceContent::Provider(provider) => {
                let commands = provider.commands(query, cx);
                match validate_source_commands(&self.id, &commands) {
                    Ok(()) => (commands, None),
                    Err(error) => (Vec::new(), Some(error)),
                }
            }
        }
    }
}

pub struct CommandPalette {
    registry: Entity<GpuiShortcutRegistry>,
    sources: Vec<CommandSource>,
    _registry_subscription: Subscription,
}

impl CommandPalette {
    pub fn new(registry: Entity<GpuiShortcutRegistry>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&registry, |this, _, event: &RegistryEvent, cx| {
            if matches!(
                event,
                RegistryEvent::BindingsChanged | RegistryEvent::ActivationChanged { .. }
            ) {
                this.invalidate_commands(cx);
            }
        });
        Self {
            registry,
            sources: Vec::new(),
            _registry_subscription: subscription,
        }
    }

    pub fn registry(&self) -> &Entity<GpuiShortcutRegistry> {
        &self.registry
    }

    pub fn add_commands(
        &mut self,
        source_id: impl Into<String>,
        commands: Vec<GpuiCommand>,
        cx: &mut Context<Self>,
    ) -> Result<(), CommandSourceError> {
        let source_id = source_id.into();
        let existing: Vec<&str> = self.sources.iter().map(|s| s.id.as_str()).collect();
        validate_source_id(&source_id, &existing)?;
        validate_source_commands(&source_id, &commands)?;
        self.sources.push(CommandSource {
            id: source_id,
            content: CommandSourceContent::Static(commands),
        });
        self.invalidate_commands(cx);
        Ok(())
    }

    pub fn add_command_provider(
        &mut self,
        source_id: impl Into<String>,
        provider: impl CommandProvider + 'static,
        cx: &mut Context<Self>,
    ) -> Result<(), CommandSourceError> {
        let source_id = source_id.into();
        let existing: Vec<&str> = self.sources.iter().map(|s| s.id.as_str()).collect();
        validate_source_id(&source_id, &existing)?;
        self.sources.push(CommandSource {
            id: source_id,
            content: CommandSourceContent::Provider(Box::new(provider)),
        });
        self.invalidate_commands(cx);
        Ok(())
    }

    pub fn source_diagnostics(&self, query: &str, cx: &App) -> Vec<CommandSourceError> {
        let trimmed = query.trim();
        self.sources
            .iter()
            .filter_map(|source| match &source.content {
                CommandSourceContent::Static(_) => None,
                CommandSourceContent::Provider(provider) => {
                    let commands = provider.commands(trimmed, cx);
                    validate_source_commands(&source.id, &commands).err()
                }
            })
            .collect()
    }

    pub fn command_list(&self, query: &str, window_id: WindowId, cx: &App) -> GpuiCommandList {
        let commands = self
            .scored_commands(query, window_id, cx)
            .into_iter()
            .map(|item: ScoredCommand<GpuiCommandAction>| item.command)
            .collect();
        CommandList::new(commands)
    }

    pub fn scored_commands(
        &self,
        query: &str,
        window_id: WindowId,
        cx: &App,
    ) -> Vec<GpuiScoredCommand> {
        let trimmed = query.trim();
        let mut commands: Vec<GpuiCommand> = self
            .registry
            .read(cx)
            .registry_commands(window_id)
            .commands
            .into_iter()
            .filter_map(lift_registry_command)
            .collect();

        for source in &self.sources {
            let (source_commands, _) = source.gather(trimmed, cx);
            commands.extend(source_commands);
        }

        CommandList::new(commands).filter_scored(trimmed)
    }

    pub fn invalidate_commands(&mut self, cx: &mut Context<Self>) {
        cx.emit(PaletteEvent::CommandsChanged);
        cx.notify();
    }
}

fn lift_registry_command(cmd: Command<()>) -> Option<GpuiCommand> {
    let action_ref = match &cmd.id {
        CommandId::Action(action_ref) => action_ref.clone(),
        CommandId::Custom { .. } => return None,
    };
    Some(Command {
        id: cmd.id,
        display_name: cmd.display_name,
        subtitle: cmd.subtitle,
        keywords: cmd.keywords,
        shortcut: cmd.shortcut,
        execute: GpuiCommandAction::RegistryAction(action_ref),
    })
}

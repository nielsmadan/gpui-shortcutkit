pub mod appearance;
pub mod palette;
pub mod panel;
pub mod provider;
pub mod session;
pub mod view;

use std::fmt;
use std::rc::Rc;

use gpui::{App, Entity, Window};
use shortcutkit_core::action::ActionRef;
use shortcutkit_core::headless::{Command, CommandList, ScoredCommand};

use crate::registry::GpuiShortcutRegistry;

pub use appearance::{
    CommandPaletteAppearance, CommandPaletteFont, CommandPaletteFontFace, CommandPaletteSize,
    CommandShortcutStyle,
};
pub use palette::{CommandPalette, PaletteEvent};
pub use panel::{CommandPalettePanel, CommandPalettePanelState, open_command_palette_sheet};
pub use provider::{
    CommandProvider, CommandSourceError, validate_source_commands, validate_source_id,
};
pub use session::{
    CommandKeyAction, CommandNavigation, CommandPresentationSession, EscapeOutcome, ExecutionPlan,
    decode_command_key,
};
pub use view::{CommandPaletteEvent, CommandPaletteView};

pub type CommandCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub enum GpuiCommandAction {
    RegistryAction(ActionRef),
    Custom(CommandCallback),
}

impl GpuiCommandAction {
    pub fn custom(action: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::Custom(Rc::new(action))
    }

    pub fn execute(
        &self,
        registry: &Entity<GpuiShortcutRegistry>,
        window: &mut Window,
        cx: &mut App,
    ) {
        match self {
            Self::RegistryAction(action_ref) => {
                GpuiShortcutRegistry::dispatch_action(registry, action_ref, Some(window), cx);
            }
            Self::Custom(callback) => {
                callback(window, cx);
            }
        }
    }
}

impl fmt::Debug for GpuiCommandAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RegistryAction(action_ref) => {
                f.debug_tuple("RegistryAction").field(action_ref).finish()
            }
            Self::Custom(_) => f.write_str("Custom(<fn>)"),
        }
    }
}

pub type GpuiCommand = Command<GpuiCommandAction>;
pub type GpuiCommandList = CommandList<GpuiCommandAction>;
pub type GpuiScoredCommand = ScoredCommand<GpuiCommandAction>;

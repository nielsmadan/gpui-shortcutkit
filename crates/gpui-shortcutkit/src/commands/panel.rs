use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, Focusable as _, ParentElement as _,
    Styled as _, Task, Window, WindowBounds, WindowHandle, WindowId, WindowKind, WindowOptions,
    div, px, size,
};
use gpui_component::dialog::DialogId;
use gpui_component::{Root, WindowExt as _};
use shortcutkit_core::shortcut::Platform;

use crate::commands::appearance::CommandPaletteAppearance;
use crate::commands::palette::CommandPalette;
use crate::commands::view::CommandPaletteView;

pub const COMMAND_PALETTE_WIDTH: f32 = 560.0;
pub const COMMAND_PALETTE_HEIGHT: f32 = 400.0;

type OnceDismissCallback = Box<dyn FnOnce(&mut Window, &mut App)>;

pub fn open_command_palette_sheet(
    palette: Entity<CommandPalette>,
    appearance: CommandPaletteAppearance,
    window: &mut Window,
    cx: &mut App,
    on_dismiss: impl FnOnce(&mut Window, &mut App) + 'static,
) -> Entity<CommandPaletteView> {
    let view = cx.new(|cx| CommandPaletteView::new_unfocused(palette, appearance, window, cx));
    let on_dismiss: Rc<RefCell<Option<OnceDismissCallback>>> =
        Rc::new(RefCell::new(Some(Box::new(on_dismiss))));
    let dialog_id_slot: Rc<Cell<Option<DialogId>>> = Rc::new(Cell::new(None));

    let finish_dismiss = {
        let view_weak = view.downgrade();
        let on_dismiss = Rc::clone(&on_dismiss);
        let dialog_id_slot = Rc::clone(&dialog_id_slot);
        move |close_dialog: bool, window: &mut Window, cx: &mut App| {
            let callback = on_dismiss.borrow_mut().take();
            let search_focus = view_weak.upgrade().map(|view| {
                view.update(cx, |v, cx| {
                    v.session_mut().dismiss();
                    v.release_ownership(cx);
                    v.search_input().read(cx).focus_handle(cx)
                })
            });
            if close_dialog && let Some(dialog_id) = dialog_id_slot.take() {
                window.close_dialog_by_id(dialog_id, cx);
            } else if !close_dialog {
                dialog_id_slot.take();
            }
            // Clear dangling search-input focus when the host window had no prior focus to restore.
            if let Some(search_focus) = search_focus
                && search_focus.is_focused(window)
            {
                window.blur(cx);
            }
            if let Some(callback) = callback {
                callback(window, cx);
            }
        }
    };

    let view_dismiss = finish_dismiss.clone();
    view.update(cx, |v, _| {
        v.set_dismiss_handler(Rc::new(move |window, cx| {
            view_dismiss(true, window, cx);
        }));
    });

    let view_for_dialog = view.clone();
    let on_close_dismiss = finish_dismiss.clone();
    let on_cancel_dismiss = finish_dismiss;
    let dialog_id = window.open_dialog(cx, move |dialog, _, _| {
        let on_close_cb = on_close_dismiss.clone();
        let on_cancel_cb = on_cancel_dismiss.clone();
        dialog
            .keyboard(false)
            .close_button(false)
            .overlay_closable(true)
            .w(px(COMMAND_PALETTE_WIDTH))
            .p_0()
            .on_close(move |_, window, cx| {
                on_close_cb(false, window, cx);
            })
            .on_cancel(move |_, window, cx| {
                on_cancel_cb(true, window, cx);
                false
            })
            .child(
                div()
                    .w_full()
                    .h(px(COMMAND_PALETTE_HEIGHT))
                    .child(view_for_dialog.clone()),
            )
    });
    dialog_id_slot.set(Some(dialog_id));
    let search_input = view.read(cx).search_input().clone();
    search_input.update(cx, |input, cx| input.focus(window, cx));
    view
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPalettePanelState {
    Closed,
    Opening,
    Open,
    Closing,
}

struct PanelInner {
    palette: Entity<CommandPalette>,
    appearance: CommandPaletteAppearance,
    platform: Platform,
    state: CommandPalettePanelState,
    has_activated: bool,
    generation: u64,
    window_handle: Option<WindowHandle<Root>>,
    any_window_handle: Option<AnyWindowHandle>,
    view: Option<Entity<CommandPaletteView>>,
    open_task: Option<Task<()>>,
}

#[derive(Clone)]
pub struct CommandPalettePanel {
    inner: Rc<RefCell<PanelInner>>,
}

impl CommandPalettePanel {
    pub fn new(palette: Entity<CommandPalette>, appearance: CommandPaletteAppearance) -> Self {
        Self {
            inner: Rc::new(RefCell::new(PanelInner {
                palette,
                appearance,
                platform: Platform::current(),
                state: CommandPalettePanelState::Closed,
                has_activated: false,
                generation: 0,
                window_handle: None,
                any_window_handle: None,
                view: None,
                open_task: None,
            })),
        }
    }

    pub fn with_platform(self, platform: Platform) -> Self {
        self.inner.borrow_mut().platform = platform;
        self
    }

    pub fn state(&self) -> CommandPalettePanelState {
        self.inner.borrow().state
    }

    pub fn is_visible(&self) -> bool {
        matches!(
            self.inner.borrow().state,
            CommandPalettePanelState::Opening | CommandPalettePanelState::Open
        )
    }

    pub fn has_activated(&self) -> bool {
        self.inner.borrow().has_activated
    }

    pub fn appearance(&self) -> CommandPaletteAppearance {
        self.inner.borrow().appearance.clone()
    }

    pub fn view(&self) -> Option<Entity<CommandPaletteView>> {
        self.inner.borrow().view.clone()
    }

    pub fn window_handle(&self) -> Option<WindowHandle<Root>> {
        self.inner.borrow().window_handle
    }

    pub fn set_appearance(&self, appearance: CommandPaletteAppearance, cx: &mut App) {
        let view = {
            let mut inner = self.inner.borrow_mut();
            inner.appearance = appearance.clone();
            inner.view.clone()
        };
        if let Some(view) = view {
            view.update(cx, |v, cx| v.set_appearance(appearance, cx));
        }
    }

    pub fn show(&self, cx: &mut App) {
        let existing = {
            let inner = self.inner.borrow();
            match inner.state {
                CommandPalettePanelState::Open | CommandPalettePanelState::Opening => {
                    Some((inner.window_handle, inner.view.clone()))
                }
                CommandPalettePanelState::Closed | CommandPalettePanelState::Closing => None,
            }
        };
        if let Some((handle, view)) = existing {
            cx.activate(true);
            if let Some(handle) = handle {
                let _ = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    if let Some(view) = &view {
                        let search = view.read(cx).search_input().clone();
                        search.update(cx, |input, cx| input.focus(window, cx));
                    }
                });
            }
            return;
        }

        // Resolve target window before activating so background summons keep local contexts.
        let registry = self.inner.borrow().palette.read(cx).registry().clone();
        let target_window_id = resolve_target_window_id(&registry, cx);
        cx.activate(true);

        let (opening, palette, platform) = {
            let mut inner = self.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            inner.state = CommandPalettePanelState::Opening;
            inner.has_activated = false;
            inner.window_handle = None;
            inner.any_window_handle = None;
            inner.view = None;
            inner.open_task = None;
            (inner.generation, inner.palette.clone(), inner.platform)
        };

        let bounds = Bounds::centered(
            None,
            size(px(COMMAND_PALETTE_WIDTH), px(COMMAND_PALETTE_HEIGHT)),
            cx,
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            ..Default::default()
        };

        let weak_inner = Rc::downgrade(&self.inner);
        let weak_for_task = Rc::downgrade(&self.inner);
        let open_window_task = cx.open_window(options, move |window, cx| {
            let appearance = weak_inner
                .upgrade()
                .map(|inner| inner.borrow().appearance.clone())
                .unwrap_or_default();
            let target_id = target_window_id.unwrap_or_else(|| window.window_handle().window_id());

            let weak_for_view = weak_inner.clone();
            let view = cx.new(|cx| {
                let mut view =
                    CommandPaletteView::new_for_window(palette, target_id, appearance, window, cx)
                        .platform(platform);

                let weak_dismiss = weak_for_view.clone();
                view.set_dismiss_handler(Rc::new(move |window, _cx| {
                    close_panel_window(&weak_dismiss, opening, window);
                }));

                let weak_activate = weak_for_view.clone();
                let activation_sub =
                    cx.observe_window_activation(window, move |this, window, cx| {
                        let should_close = if let Some(inner_rc) = weak_activate.upgrade() {
                            let mut inner = inner_rc.borrow_mut();
                            if inner.generation != opening
                                || matches!(
                                    inner.state,
                                    CommandPalettePanelState::Closed
                                        | CommandPalettePanelState::Closing
                                )
                            {
                                false
                            } else if window.is_window_active() {
                                inner.has_activated = true;
                                inner.state = CommandPalettePanelState::Open;
                                false
                            } else if inner.has_activated
                                && !this.search_input().read(cx).is_composing()
                            {
                                inner.state = CommandPalettePanelState::Closing;
                                inner.generation = inner.generation.wrapping_add(1);
                                inner.has_activated = false;
                                inner.window_handle = None;
                                inner.any_window_handle = None;
                                inner.view = None;
                                inner.open_task = None;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };

                        if should_close {
                            this.session_mut().dismiss();
                            this.release_ownership(cx);
                            window.remove_window();
                            if let Some(inner_rc) = weak_activate.upgrade() {
                                let mut inner = inner_rc.borrow_mut();
                                if inner.state == CommandPalettePanelState::Closing {
                                    inner.state = CommandPalettePanelState::Closed;
                                }
                            }
                        }
                    });
                view.retain_subscription(activation_sub);

                let weak_release = weak_for_view;
                let release_sub = cx.on_release(move |_, _| {
                    if let Some(inner_rc) = weak_release.upgrade() {
                        let mut inner = inner_rc.borrow_mut();
                        if inner.generation == opening {
                            inner.state = CommandPalettePanelState::Closed;
                            inner.has_activated = false;
                            inner.window_handle = None;
                            inner.any_window_handle = None;
                            inner.view = None;
                            inner.open_task = None;
                        }
                    }
                });
                view.retain_subscription(release_sub);

                view
            });

            let keep = if let Some(inner_rc) = weak_inner.upgrade() {
                let mut inner = inner_rc.borrow_mut();
                if inner.generation == opening {
                    inner.any_window_handle = Some(window.window_handle());
                    inner.view = Some(view.clone());
                    if window.is_window_active() {
                        inner.has_activated = true;
                        inner.state = CommandPalettePanelState::Open;
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !keep {
                view.update(cx, |v, cx| {
                    v.session_mut().dismiss();
                    v.release_ownership(cx);
                });
                window.remove_window();
            }

            cx.new(|cx| Root::new(view, window, cx))
        });

        let wait_task = cx.spawn(async move |cx| {
            let result = open_window_task.await;
            let Some(inner_rc) = weak_for_task.upgrade() else {
                return;
            };
            match result {
                Ok(handle) => {
                    let keep = {
                        let mut inner = inner_rc.borrow_mut();
                        if inner.generation == opening
                            && matches!(
                                inner.state,
                                CommandPalettePanelState::Opening | CommandPalettePanelState::Open
                            )
                        {
                            inner.window_handle = Some(handle);
                            inner.open_task = None;
                            true
                        } else {
                            false
                        }
                    };
                    if !keep {
                        cx.update(|cx| {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        });
                    }
                }
                Err(_) => {
                    let mut inner = inner_rc.borrow_mut();
                    if inner.generation == opening {
                        inner.state = CommandPalettePanelState::Closed;
                        inner.has_activated = false;
                        inner.window_handle = None;
                        inner.any_window_handle = None;
                        inner.view = None;
                        inner.open_task = None;
                    }
                }
            }
        });
        self.inner.borrow_mut().open_task = Some(wait_task);
    }

    pub fn hide(&self, cx: &mut App) {
        let (handle, any_handle, view) = {
            let mut inner = self.inner.borrow_mut();
            if inner.state == CommandPalettePanelState::Closed {
                return;
            }
            inner.state = CommandPalettePanelState::Closing;
            inner.generation = inner.generation.wrapping_add(1);
            inner.has_activated = false;
            inner.open_task = None;
            (
                inner.window_handle.take(),
                inner.any_window_handle.take(),
                inner.view.take(),
            )
        };

        if let Some(view) = view {
            view.update(cx, |v, cx| {
                v.session_mut().dismiss();
                v.release_ownership(cx);
            });
        }
        if let Some(handle) = handle {
            let _ = handle.update(cx, |_, window, _| {
                window.remove_window();
            });
        } else if let Some(any_handle) = any_handle {
            let _ = any_handle.update(cx, |_, window, _| {
                window.remove_window();
            });
        }
        self.inner.borrow_mut().state = CommandPalettePanelState::Closed;
    }
}

fn resolve_target_window_id(
    registry: &Entity<crate::registry::GpuiShortcutRegistry>,
    cx: &App,
) -> Option<WindowId> {
    let reg = registry.read(cx);
    if let Some(active) = cx.active_window() {
        let active_id = active.window_id();
        if !reg.activation_snapshot(active_id).is_empty() {
            return Some(active_id);
        }
        let windows = cx.windows();
        if let Some(with_ctx) = windows.iter().find(|w| {
            let id = w.window_id();
            reg.is_host_window(id) && !reg.activation_snapshot(id).is_empty()
        }) {
            return Some(with_ctx.window_id());
        }
        return Some(active_id);
    }

    let windows = cx.windows();
    windows
        .iter()
        .find(|w| {
            let id = w.window_id();
            reg.is_host_window(id) && !reg.activation_snapshot(id).is_empty()
        })
        .or_else(|| {
            windows
                .iter()
                .find(|w| !reg.activation_snapshot(w.window_id()).is_empty())
        })
        .or_else(|| windows.iter().find(|w| reg.is_host_window(w.window_id())))
        .or_else(|| windows.first())
        .map(|w| w.window_id())
}

fn close_panel_window(
    weak_inner: &std::rc::Weak<RefCell<PanelInner>>,
    opening: u64,
    window: &mut Window,
) {
    let should_close = if let Some(inner_rc) = weak_inner.upgrade() {
        let mut inner = inner_rc.borrow_mut();
        if inner.generation == opening
            && matches!(
                inner.state,
                CommandPalettePanelState::Opening | CommandPalettePanelState::Open
            )
        {
            inner.state = CommandPalettePanelState::Closing;
            inner.generation = inner.generation.wrapping_add(1);
            inner.has_activated = false;
            inner.window_handle = None;
            inner.any_window_handle = None;
            inner.view = None;
            inner.open_task = None;
            true
        } else {
            false
        }
    } else {
        false
    };
    if should_close {
        window.remove_window();
        if let Some(inner_rc) = weak_inner.upgrade() {
            let mut inner = inner_rc.borrow_mut();
            if inner.state == CommandPalettePanelState::Closing {
                inner.state = CommandPalettePanelState::Closed;
            }
        }
    }
}

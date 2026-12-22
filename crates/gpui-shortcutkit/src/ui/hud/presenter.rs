use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, RenderOnce, Styled, Subscription,
    Task, Window, WindowId, deferred, div, px,
};
use gpui_component::ActiveTheme;
use shortcutkit_core::action::{ActionFiredEvent, ActionFiredSource, ActionRef};
use shortcutkit_core::shortcut::Platform;

use crate::registry::{GpuiShortcutRegistry, RegistryEvent};
use crate::ui::hud::{
    HintHUDOptions, HintHUDPlacement, HintHUDPresentation, HintPolicyGate, HintToastContext,
    ShortcutHintContainerStyle, ShortcutHintToastStyle,
};

pub type HintToastRenderer = Rc<dyn Fn(&HintToastContext, &mut Window, &mut App) -> AnyElement>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveHintToast {
    pub id: u64,
    pub action: ActionRef,
    pub context: HintToastContext,
    pub target_window: Option<WindowId>,
}

pub struct ShortcutHintPresenter {
    registry: Entity<GpuiShortcutRegistry>,
    options: HintHUDOptions,
    platform: Platform,
    gate: HintPolicyGate,
    registered_windows: Vec<WindowId>,
    window_durations: HashMap<WindowId, Duration>,
    active_toast: Option<ActiveHintToast>,
    next_toast_id: u64,
    dismiss_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ShortcutHintPresenter {
    pub fn new(
        registry: Entity<GpuiShortcutRegistry>,
        options: HintHUDOptions,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_gate(registry, options, HintPolicyGate::new(), cx)
    }

    pub fn with_gate(
        registry: Entity<GpuiShortcutRegistry>,
        options: HintHUDOptions,
        gate: HintPolicyGate,
        cx: &mut Context<Self>,
    ) -> Self {
        let registry_sub = cx.subscribe(&registry, |this, _, event: &RegistryEvent, cx| {
            if let RegistryEvent::ActionFired(fired) = event {
                this.handle_action_fired(fired, cx);
            }
        });

        let weak = cx.weak_entity();
        let window_closed_sub = cx.on_window_closed(move |cx, window_id| {
            if let Some(presenter) = weak.upgrade() {
                presenter.update(cx, |this, cx| {
                    this.unregister_window(window_id, cx);
                });
            }
        });

        Self {
            registry,
            options,
            platform: Platform::current(),
            gate,
            registered_windows: Vec::new(),
            window_durations: HashMap::new(),
            active_toast: None,
            next_toast_id: 0,
            dismiss_task: None,
            _subscriptions: vec![registry_sub, window_closed_sub],
        }
    }

    pub fn with_platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    pub fn options(&self) -> HintHUDOptions {
        self.options
    }

    pub fn set_options(&mut self, options: HintHUDOptions, cx: &mut Context<Self>) {
        self.options = options;
        cx.notify();
    }

    pub fn register_window(&mut self, window_id: WindowId, cx: &mut Context<Self>) {
        self.push_window_recency(window_id);
        cx.notify();
    }

    pub fn mark_window_active(&mut self, window_id: WindowId, cx: &mut Context<Self>) {
        self.push_window_recency(window_id);
        cx.notify();
    }

    pub(crate) fn ensure_window_registered(
        &mut self,
        window_id: WindowId,
        is_active: bool,
        duration_override: Option<Duration>,
    ) {
        if is_active {
            self.push_window_recency(window_id);
        } else if !self.registered_windows.contains(&window_id) {
            self.registered_windows.insert(0, window_id);
        }
        match duration_override {
            Some(duration) => {
                self.window_durations.insert(window_id, duration);
            }
            None => {
                self.window_durations.remove(&window_id);
            }
        }
    }

    pub fn unregister_window(&mut self, window_id: WindowId, cx: &mut Context<Self>) {
        let before = self.registered_windows.len();
        self.registered_windows.retain(|&id| id != window_id);
        self.window_durations.remove(&window_id);
        let dismissed = if self
            .active_toast
            .as_ref()
            .is_some_and(|toast| toast.target_window == Some(window_id))
        {
            self.clear_toast();
            true
        } else {
            false
        };
        if dismissed || self.registered_windows.len() != before {
            cx.notify();
        }
    }

    pub fn registered_windows(&self) -> &[WindowId] {
        &self.registered_windows
    }

    pub fn active_toast(&self) -> Option<&ActiveHintToast> {
        self.active_toast.as_ref()
    }

    pub fn toast_for_window(&self, window_id: WindowId) -> Option<&ActiveHintToast> {
        self.active_toast
            .as_ref()
            .filter(|toast| toast.target_window == Some(window_id))
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.active_toast.is_some() {
            self.clear_toast();
            cx.notify();
        }
    }

    pub fn reset_policy_gate(&mut self) {
        self.gate.reset();
    }

    fn push_window_recency(&mut self, window_id: WindowId) {
        if self.registered_windows.last() == Some(&window_id) {
            return;
        }
        self.registered_windows.retain(|&id| id != window_id);
        self.registered_windows.push(window_id);
    }

    fn select_target_window(&self, cx: &App) -> Option<WindowId> {
        if let Some(active) = cx.active_window() {
            let active_id = active.window_id();
            if self.registered_windows.contains(&active_id) {
                return Some(active_id);
            }
        }
        self.registered_windows.last().copied()
    }

    fn handle_action_fired(&mut self, event: &ActionFiredEvent, cx: &mut Context<Self>) {
        if event.source != ActionFiredSource::Programmatic {
            return;
        }

        let (hints_enabled, hint_frequency, context) = {
            let reg = self.registry.read(cx);
            let enabled = reg.hints_enabled();
            let frequency = reg.hint_frequency();
            let ctx = reg
                .key_bindings()
                .groups
                .iter()
                .find(|g| g.context_id == event.context_id)
                .and_then(|g| g.entries.iter().find(|e| e.action_id == event.action_id))
                .and_then(|entry| {
                    let primary = entry.effective_shortcuts.first()?;
                    Some(HintToastContext::new(
                        entry.display_name.clone(),
                        primary.display_string(self.platform),
                    ))
                });
            (enabled, frequency, ctx)
        };

        if !hints_enabled {
            return;
        }
        let Some(context) = context else {
            return;
        };

        let action_ref = ActionRef::new(event.context_id.clone(), event.action_id.clone());
        if !self.gate.should_show(&action_ref, hint_frequency) {
            return;
        }

        let target_window = self.select_target_window(cx);
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let toast_id = self.next_toast_id;

        self.gate.mark_shown(action_ref.clone());
        self.active_toast = Some(ActiveHintToast {
            id: toast_id,
            action: action_ref,
            context,
            target_window,
        });

        let duration = target_window
            .and_then(|id| self.window_durations.get(&id).copied())
            .unwrap_or(self.options.duration);
        self.dismiss_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = this.update(cx, |presenter, cx| {
                presenter.dismiss_if_matching(toast_id, cx);
            });
        }));

        cx.notify();
    }

    fn dismiss_if_matching(&mut self, toast_id: u64, cx: &mut Context<Self>) {
        if self
            .active_toast
            .as_ref()
            .is_some_and(|toast| toast.id == toast_id)
        {
            self.clear_toast();
            cx.notify();
        }
    }

    fn clear_toast(&mut self) {
        self.dismiss_task = None;
        self.active_toast = None;
    }
}

#[derive(IntoElement)]
pub struct ShortcutHintOverlay {
    presenter: Entity<ShortcutHintPresenter>,
    child: Option<AnyElement>,
    style: ShortcutHintToastStyle,
    options_override: Option<HintHUDOptions>,
    renderer: Option<HintToastRenderer>,
}

impl ShortcutHintOverlay {
    pub fn new(presenter: Entity<ShortcutHintPresenter>, child: impl IntoElement) -> Self {
        Self {
            presenter,
            child: Some(child.into_any_element()),
            style: ShortcutHintToastStyle::default(),
            options_override: None,
            renderer: None,
        }
    }

    pub fn overlay_only(presenter: Entity<ShortcutHintPresenter>) -> Self {
        Self {
            presenter,
            child: None,
            style: ShortcutHintToastStyle::default(),
            options_override: None,
            renderer: None,
        }
    }

    pub fn style(mut self, style: ShortcutHintToastStyle) -> Self {
        self.style = style;
        self
    }

    pub fn options(mut self, options: HintHUDOptions) -> Self {
        self.options_override = Some(options);
        self
    }

    pub fn renderer(
        mut self,
        renderer: impl Fn(&HintToastContext, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.renderer = Some(Rc::new(renderer));
        self
    }
}

fn render_builtin_toast(
    context: &HintToastContext,
    style: &ShortcutHintToastStyle,
    cx: &App,
) -> AnyElement {
    let metrics = style.size.metrics();
    let font_size = style
        .font_size
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(metrics.font_size);
    let text_color = style.text_color.unwrap_or(cx.theme().popover_foreground);
    let bg_color = style.background_color.unwrap_or(cx.theme().popover);
    let border_color = cx.theme().border;

    let text = div()
        .text_size(px(font_size))
        .text_color(text_color)
        .whitespace_nowrap()
        .child(context.text.clone());

    match style.container {
        ShortcutHintContainerStyle::RoundedRectangle => div()
            .px(px(metrics.horizontal_padding))
            .py(px(metrics.vertical_padding))
            .rounded(px(metrics.corner_radius))
            .bg(bg_color)
            .border_1()
            .border_color(border_color)
            .shadow_md()
            .child(text)
            .into_any_element(),
        ShortcutHintContainerStyle::Capsule => div()
            .px(px(metrics.horizontal_padding))
            .py(px(metrics.vertical_padding))
            .rounded_full()
            .bg(bg_color)
            .border_1()
            .border_color(border_color)
            .shadow_md()
            .child(text)
            .into_any_element(),
        ShortcutHintContainerStyle::Rectangle => div()
            .px(px(metrics.horizontal_padding))
            .py(px(metrics.vertical_padding))
            .bg(bg_color)
            .border_1()
            .border_color(border_color)
            .shadow_md()
            .child(text)
            .into_any_element(),
        ShortcutHintContainerStyle::None => text.into_any_element(),
    }
}

fn position_toast(toast: AnyElement, placement: HintHUDPlacement) -> AnyElement {
    let base = div().absolute().inset_0().p_4().flex();
    let positioned = match placement {
        HintHUDPlacement::TopLeading => base.items_start().justify_start(),
        HintHUDPlacement::Top => base.items_start().justify_center(),
        HintHUDPlacement::TopTrailing => base.items_start().justify_end(),
        HintHUDPlacement::Leading => base.items_center().justify_start(),
        HintHUDPlacement::Center => base.items_center().justify_center(),
        HintHUDPlacement::Trailing => base.items_center().justify_end(),
        HintHUDPlacement::BottomLeading => base.items_end().justify_start(),
        HintHUDPlacement::Bottom => base.items_end().justify_center(),
        HintHUDPlacement::BottomTrailing => base.items_end().justify_end(),
    };
    positioned.child(toast).into_any_element()
}

impl RenderOnce for ShortcutHintOverlay {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let window_id = window.window_handle().window_id();
        let is_active = window.is_window_active();
        let duration_override = self.options_override.map(|opts| opts.duration);
        self.presenter.update(cx, |presenter, _| {
            presenter.ensure_window_registered(window_id, is_active, duration_override);
        });

        let (toast_ctx, options) = {
            let presenter = self.presenter.read(cx);
            let ctx = presenter
                .toast_for_window(window_id)
                .map(|toast| toast.context.clone());
            let opts = self.options_override.unwrap_or_else(|| presenter.options());
            (ctx, opts)
        };

        let overlay_el = toast_ctx.map(|ctx| {
            let toast = match &self.renderer {
                Some(custom) => custom(&ctx, window, cx),
                None => render_builtin_toast(&ctx, &self.style, cx),
            };
            let positioned = position_toast(toast, options.placement);
            match options.presentation {
                HintHUDPresentation::View => positioned,
                HintHUDPresentation::Window => {
                    deferred(positioned).with_priority(10).into_any_element()
                }
            }
        });

        match self.child {
            Some(child) => {
                let mut container = div().relative().size_full().child(child);
                if let Some(overlay) = overlay_el {
                    container = container.child(overlay);
                }
                container.into_any_element()
            }
            None => overlay_el.unwrap_or_else(|| div().into_any_element()),
        }
    }
}

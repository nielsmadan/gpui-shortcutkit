#![cfg(feature = "ui")]

mod common;

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription,
    TestAppContext, Window, div,
};
use gpui_component::Root;
use gpui_shortcutkit::action::ActionRef;
use gpui_shortcutkit::context::ContextSpec;
use gpui_shortcutkit::core::define_actions;
use gpui_shortcutkit::core::persistence::HintPolicy;
use gpui_shortcutkit::core_registry::ShortcutRegistry;
use gpui_shortcutkit::registry::{GpuiShortcutRegistry, init_registry};
use gpui_shortcutkit::shortcut::{Platform, Shortcut};
use gpui_shortcutkit::ui::{
    HintHUDOptions, HintHUDPlacement, HintHUDPresentation, KeyBindingsLegendView, LegendAppearance,
    LegendColumns, LegendEntryLayout, LegendLabelWidth, LegendOptions, LegendShortcutStyle,
    LegendSize, LegendStyle, ShortcutHintContainerStyle, ShortcutHintOverlay,
    ShortcutHintPresenter, ShortcutHintSize, ShortcutHintToastStyle,
};

define_actions! {
    enum AppAction {
        Save {
            id: "save",
            display_name: "Save Document",
            description: "Write changes to disk",
            defaults: ["cmd+s"],
        },
        Export {
            id: "export",
            display_name: "Export PDF",
            defaults: ["shift+cmd+e"],
        },
        Unbound {
            id: "unbound",
            display_name: "Unbound Action",
        },
    }
}

define_actions! {
    enum CanvasAction {
        Rect {
            id: "rect",
            display_name: "Rectangle",
            defaults: ["r"],
        },
    }
}

fn sc(raw: &str) -> Shortcut {
    Shortcut::parse_ascii_for(raw, Platform::MacOs).unwrap()
}

fn build_registry(cx: &mut App) -> Entity<GpuiShortcutRegistry> {
    let core = ShortcutRegistry::new(
        vec![
            ContextSpec::local::<AppAction>("app")
                .display_name("App")
                .build(),
            ContextSpec::local::<CanvasAction>("canvas")
                .display_name("Canvas")
                .build(),
        ],
        Vec::<BTreeSet<String>>::new(),
    )
    .expect("valid registry");
    let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
    init_registry(entity.clone(), cx);
    entity
}

struct HudShell {
    presenter: Entity<ShortcutHintPresenter>,
    style: ShortcutHintToastStyle,
    options_override: Option<HintHUDOptions>,
    custom_render_count: Option<Rc<Cell<usize>>>,
    _observe_sub: Subscription,
}

impl HudShell {
    fn new(
        presenter: Entity<ShortcutHintPresenter>,
        style: ShortcutHintToastStyle,
        options_override: Option<HintHUDOptions>,
        custom_render_count: Option<Rc<Cell<usize>>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe_sub = cx.observe(&presenter, |_, _, cx| cx.notify());
        Self {
            presenter,
            style,
            options_override,
            custom_render_count,
            _observe_sub: observe_sub,
        }
    }
}

impl Render for HudShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut overlay = ShortcutHintOverlay::new(self.presenter.clone(), div().size_full())
            .style(self.style.clone());
        if let Some(opts) = self.options_override {
            overlay = overlay.options(opts);
        }
        if let Some(counter) = &self.custom_render_count {
            let counter = Rc::clone(counter);
            overlay = overlay.renderer(move |ctx, _window, _cx| {
                counter.set(counter.get() + 1);
                div().child(ctx.text.clone()).into_any_element()
            });
        }
        overlay
    }
}

#[gpui::test]
fn presenter_shows_toast_only_in_target_window_and_prunes_closed_window(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(
            registry.clone(),
            HintHUDOptions::default().with_duration(Duration::from_secs(2)),
            cx,
        )
        .with_platform(Platform::MacOs)
    });

    let p1 = presenter.clone();
    let win1 = cx.add_window(move |window, cx| {
        let shell =
            cx.new(|cx| HudShell::new(p1, ShortcutHintToastStyle::default(), None, None, cx));
        Root::new(shell, window, cx)
    });
    let win1_id = win1.window_id();

    let p2 = presenter.clone();
    let win2 = cx.add_window(move |window, cx| {
        let shell = cx.new(|cx| {
            HudShell::new(
                p2,
                ShortcutHintToastStyle::default()
                    .with_container(ShortcutHintContainerStyle::Capsule)
                    .with_size(ShortcutHintSize::Medium),
                Some(
                    HintHUDOptions::default()
                        .with_presentation(HintHUDPresentation::Window)
                        .with_placement(HintHUDPlacement::Bottom),
                ),
                None,
                cx,
            )
        });
        Root::new(shell, window, cx)
    });
    let win2_id = win2.window_id();

    cx.run_until_parked();

    // Mark win1 active so it is the target window.
    presenter.update(cx, |p, cx| p.mark_window_active(win1_id, cx));

    let save = ActionRef::new("app", "save");
    cx.update(|cx| GpuiShortcutRegistry::dispatch_action(&registry, &save, None, cx));

    presenter.read_with(cx, |p, _| {
        let toast1 = p.toast_for_window(win1_id).expect("toast shown in win1");
        assert_eq!(toast1.action, save);
        assert_eq!(toast1.context.action_name, "Save Document");
        assert_eq!(toast1.context.shortcut, "⌘S");
        assert!(p.toast_for_window(win2_id).is_none());
    });

    // Closing win1 prunes it and dismisses its active toast.
    win1.update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();

    presenter.read_with(cx, |p, _| {
        assert!(!p.registered_windows().contains(&win1_id));
        assert!(p.registered_windows().contains(&win2_id));
        assert!(p.active_toast().is_none());
    });

    // Next programmatic notify targets the remaining window (win2).
    let export = ActionRef::new("app", "export");
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &export, cx));
    cx.run_until_parked();

    presenter.read_with(cx, |p, _| {
        let toast2 = p.toast_for_window(win2_id).expect("toast shown in win2");
        assert_eq!(toast2.action, export);
    });
}

#[gpui::test]
fn presenter_ignores_shortcut_source_disabled_hints_and_unbound_actions(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(registry.clone(), HintHUDOptions::default(), cx)
            .with_platform(Platform::MacOs)
    });

    let save = ActionRef::new("app", "save");
    let unbound = ActionRef::new("app", "unbound");

    // Shortcut-sourced fire must not show a hint.
    cx.update(|cx| GpuiShortcutRegistry::dispatch_global_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_none()));

    // Unbound action must not show a hint even when programmatic.
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &unbound, cx));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_none()));

    // Disabled hints suppress programmatic fires.
    registry.update(cx, |reg, cx| reg.set_hints_enabled(false, cx));
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_none()));

    // Re-enabling hints allows programmatic fire.
    registry.update(cx, |reg, cx| reg.set_hints_enabled(true, cx));
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_some()));
}

#[gpui::test]
fn presenter_enforces_once_per_session_per_action(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    registry.update(cx, |reg, cx| {
        reg.set_hint_frequency(HintPolicy::OncePerSession, cx);
    });
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(
            registry.clone(),
            HintHUDOptions::default().with_duration(Duration::from_secs(2)),
            cx,
        )
    });

    let save = ActionRef::new("app", "save");
    let export = ActionRef::new("app", "export");

    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| {
        assert_eq!(p.active_toast().map(|t| &t.action), Some(&save));
    });

    presenter.update(cx, |p, cx| p.dismiss(cx));

    // Repeat of `save` is suppressed under OncePerSession.
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_none()));

    // Distinct action `export` is still shown.
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &export, cx));
    presenter.read_with(cx, |p, _| {
        assert_eq!(p.active_toast().map(|t| &t.action), Some(&export));
    });
}

#[gpui::test]
fn presenter_auto_dismisses_and_handles_rapid_retriggers_without_premature_dismissal(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    registry.update(cx, |reg, cx| {
        reg.set_hint_frequency(HintPolicy::Always, cx);
    });
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(
            registry.clone(),
            HintHUDOptions::default().with_duration(Duration::from_secs(2)),
            cx,
        )
    });

    let save = ActionRef::new("app", "save");
    let export = ActionRef::new("app", "export");

    // First toast at t = 0s.
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    let first_id = presenter.read_with(cx, |p, _| p.active_toast().unwrap().id);

    // Advance 1.5s, then re-trigger with `export`.
    cx.executor().advance_clock(Duration::from_millis(1500));
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &export, cx));
    let second_id = presenter.read_with(cx, |p, _| {
        let t = p.active_toast().unwrap();
        assert_eq!(t.action, export);
        t.id
    });
    assert!(second_id > first_id);

    // Advance 1.0s (t = 2.5s): past first toast's 2s deadline, second toast must still be visible.
    cx.executor().advance_clock(Duration::from_secs(1));
    presenter.read_with(cx, |p, _| {
        let t = p
            .active_toast()
            .expect("second toast must not be prematurely dismissed");
        assert_eq!(t.id, second_id);
        assert_eq!(t.action, export);
    });

    // Advance another 1.1s (t = 3.6s): past second toast's 2s deadline -> dismissed.
    cx.executor().advance_clock(Duration::from_millis(1100));
    presenter.read_with(cx, |p, _| {
        assert!(p.active_toast().is_none());
    });
}

#[gpui::test]
fn overlay_invokes_custom_renderer_when_toast_active(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(registry.clone(), HintHUDOptions::default(), cx)
            .with_platform(Platform::MacOs)
    });

    let render_count = Rc::new(Cell::new(0usize));
    let counter_for_shell = Rc::clone(&render_count);
    let presenter_for_shell = presenter.clone();

    let win = cx.add_window(move |window, cx| {
        let shell = cx.new(|cx| {
            HudShell::new(
                presenter_for_shell,
                ShortcutHintToastStyle::default(),
                None,
                Some(counter_for_shell),
                cx,
            )
        });
        Root::new(shell, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(render_count.get(), 0);

    let win_id = win.window_id();
    presenter.update(cx, |p, cx| p.mark_window_active(win_id, cx));

    let save = ActionRef::new("app", "save");
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    cx.run_until_parked();

    assert!(render_count.get() >= 1);
}

#[gpui::test]
fn inactive_window_registration_does_not_displace_active_target_window(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(registry.clone(), HintHUDOptions::default(), cx)
            .with_platform(Platform::MacOs)
    });

    let p1 = presenter.clone();
    let win1 = cx.add_window(move |window, cx| {
        let shell =
            cx.new(|cx| HudShell::new(p1, ShortcutHintToastStyle::default(), None, None, cx));
        Root::new(shell, window, cx)
    });
    let win1_id = win1.window_id();
    cx.run_until_parked();

    // Mark win1 as the most recently active window.
    presenter.update(cx, |p, cx| p.mark_window_active(win1_id, cx));

    // Add a second window that renders while inactive.
    let p2 = presenter.clone();
    let win2 = cx.add_window(move |window, cx| {
        let shell =
            cx.new(|cx| HudShell::new(p2, ShortcutHintToastStyle::default(), None, None, cx));
        Root::new(shell, window, cx)
    });
    let win2_id = win2.window_id();
    cx.run_until_parked();

    // win1 must remain the fallback target (last in registered_windows) over inactive win2.
    presenter.read_with(cx, |p, _| {
        assert_eq!(p.registered_windows().last(), Some(&win1_id));
        assert!(p.registered_windows().contains(&win2_id));
    });

    let save = ActionRef::new("app", "save");
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| {
        assert!(p.toast_for_window(win1_id).is_some());
        assert!(p.toast_for_window(win2_id).is_none());
    });
}

#[gpui::test]
fn overlay_options_duration_override_controls_auto_dismiss(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let presenter = cx.new(|cx| {
        ShortcutHintPresenter::new(
            registry.clone(),
            HintHUDOptions::default().with_duration(Duration::from_secs(2)),
            cx,
        )
        .with_platform(Platform::MacOs)
    });

    let p1 = presenter.clone();
    let win = cx.add_window(move |window, cx| {
        let shell = cx.new(|cx| {
            HudShell::new(
                p1,
                ShortcutHintToastStyle::default(),
                Some(HintHUDOptions::default().with_duration(Duration::from_secs(5))),
                None,
                cx,
            )
        });
        Root::new(shell, window, cx)
    });
    let win_id = win.window_id();
    cx.run_until_parked();
    presenter.update(cx, |p, cx| p.mark_window_active(win_id, cx));

    let save = ActionRef::new("app", "save");
    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &save, cx));
    presenter.read_with(cx, |p, _| assert!(p.toast_for_window(win_id).is_some()));

    // Past presenter default (2s), but before overlay's 5s override -> still visible.
    cx.executor().advance_clock(Duration::from_secs(3));
    presenter.read_with(cx, |p, _| assert!(p.toast_for_window(win_id).is_some()));

    // Past overlay's 5s override -> dismissed.
    cx.executor().advance_clock(Duration::from_millis(2100));
    presenter.read_with(cx, |p, _| assert!(p.active_toast().is_none()));
}

#[gpui::test]
fn legend_view_updates_live_on_rebinding_and_activation(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let reg_for_view = registry.clone();

    let legend_slot: Rc<std::cell::RefCell<Option<Entity<KeyBindingsLegendView>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let legend_slot_for_view = Rc::clone(&legend_slot);

    let win = cx.add_window(move |window, cx| {
        let legend = cx.new(|cx| {
            KeyBindingsLegendView::live(
                reg_for_view,
                LegendStyle::Panel,
                None,
                LegendOptions::default()
                    .with_size(LegendSize::Medium)
                    .with_columns(LegendColumns::Fixed(2))
                    .with_entry_layout(LegendEntryLayout::LabelLeading)
                    .with_label_width(LegendLabelWidth::Flexible)
                    .with_shortcut_style(LegendShortcutStyle::Compact)
                    .with_appearance(LegendAppearance::default()),
                cx,
            )
            .with_platform(Platform::MacOs)
            .with_label(|entry| (entry.action_id == "save").then(|| "Save File".to_string()))
        });
        *legend_slot_for_view.borrow_mut() = Some(legend.clone());
        Root::new(legend, window, cx)
    });
    cx.run_until_parked();

    let legend = legend_slot.borrow().clone().unwrap();
    let win_id = win.window_id();

    // Initially no local contexts are active, so active_bindings is empty.
    let initial_groups = win
        .update(cx, |_, window, cx| {
            legend.read(cx).resolved_bindings(window, cx).groups.len()
        })
        .unwrap();
    assert_eq!(initial_groups, 0);

    // Activate "app" context -> live legend now resolves its bound actions (omitting Unbound).
    let _guard = registry
        .update(cx, |reg, cx| reg.activate_context(win_id, "app", cx))
        .unwrap();
    cx.run_until_parked();

    let after_activate = win
        .update(cx, |_, window, cx| {
            legend.read(cx).resolved_bindings(window, cx)
        })
        .unwrap();
    assert_eq!(after_activate.groups.len(), 1);
    assert_eq!(after_activate.groups[0].entries.len(), 2);
    assert_eq!(
        after_activate.groups[0].entries[0].effective_shortcuts,
        vec![sc("cmd+s")]
    );

    // Rebinding "app.save" updates the live legend's resolved shortcut immediately.
    let save = ActionRef::new("app", "save");
    registry
        .update(cx, |reg, cx| {
            reg.set_shortcuts(&save, vec![sc("opt+cmd+s")], cx)
        })
        .unwrap();
    cx.run_until_parked();

    let after_rebind = win
        .update(cx, |_, window, cx| {
            legend.read(cx).resolved_bindings(window, cx)
        })
        .unwrap();
    assert_eq!(
        after_rebind.groups[0].entries[0].effective_shortcuts,
        vec![sc("opt+cmd+s")]
    );

    // Switching options to compact strip + Text style + Embedded renders cleanly.
    legend.update(cx, |view, cx| {
        view.set_style(LegendStyle::Embedded, cx);
        view.set_options(
            LegendOptions::default()
                .with_compact(true)
                .with_shortcut_style(LegendShortcutStyle::Text),
            cx,
        );
    });
    cx.run_until_parked();

    // Explicit context_ids live legend shows specified context even when not active.
    let only_canvas: HashSet<String> = ["canvas".to_string()].into_iter().collect();
    let reg_for_canvas = registry.clone();
    let canvas_legend = cx.new(|cx| {
        KeyBindingsLegendView::live(
            reg_for_canvas,
            LegendStyle::Sheet,
            Some(only_canvas),
            LegendOptions::default().with_columns(LegendColumns::Single),
            cx,
        )
    });
    let canvas_bindings = win
        .update(cx, |_, window, cx| {
            canvas_legend.read(cx).resolved_bindings(window, cx)
        })
        .unwrap();
    assert_eq!(canvas_bindings.groups.len(), 1);
    assert_eq!(canvas_bindings.groups[0].context_id, "canvas");
    assert_eq!(canvas_bindings.groups[0].entries.len(), 1);
}

#[gpui::test]
fn legend_exposes_accesskit_action_shortcut_pairs_without_tab_stops(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let registry = cx.update(build_registry);
    let reg_for_view = registry.clone();
    let legend_slot: Rc<std::cell::RefCell<Option<Entity<KeyBindingsLegendView>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let legend_slot_for_view = Rc::clone(&legend_slot);

    let win = cx.add_window(move |window, cx| {
        let legend = cx.new(|cx| {
            KeyBindingsLegendView::live(
                reg_for_view,
                LegendStyle::Panel,
                None,
                LegendOptions::default()
                    .with_size(LegendSize::Medium)
                    .with_columns(LegendColumns::Fixed(2))
                    .with_shortcut_style(LegendShortcutStyle::Compact),
                cx,
            )
            .with_platform(Platform::MacOs)
            .with_label(|entry| (entry.action_id == "save").then(|| "Save File".to_string()))
        });
        *legend_slot_for_view.borrow_mut() = Some(legend.clone());
        Root::new(legend, window, cx)
    });
    cx.run_until_parked();

    let legend = legend_slot.borrow().clone().unwrap();
    let win_id = win.window_id();
    let _guard = registry
        .update(cx, |reg, cx| reg.activate_context(win_id, "app", cx))
        .unwrap();
    cx.run_until_parked();

    let mut vcx = gpui::VisualTestContext::from_window(win.into(), cx);
    vcx.simulate_accessibility_activation();

    let capture_tree = |vcx: &mut gpui::VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    let tree = capture_tree(&mut vcx);
    assert_eq!(tree.tab_stop_count, 0);
    assert!(
        tree.find_by_role_and_label("Region", "Keyboard shortcuts")
            .is_some()
    );
    assert!(tree.find_by_role_and_label("Group", "App").is_some());
    let heading = tree
        .find_by_role_and_label("Heading", "App")
        .expect("group heading");
    assert_eq!(heading.level, Some(3));
    assert!(tree.find_by_role_and_label("List", "App").is_some());

    let save_item = tree
        .find_by_role_and_label("ListItem", "Save File: ⌘S")
        .expect("save legend item");
    assert_eq!(save_item.keyboard_shortcut.as_deref(), Some("⌘S"));
    assert_eq!(
        save_item.description.as_deref(),
        Some("Write changes to disk")
    );
    let export_item = tree
        .find_by_role_and_label("ListItem", "Export PDF: ⇧⌘E")
        .expect("export legend item");
    assert_eq!(export_item.keyboard_shortcut.as_deref(), Some("⇧⌘E"));

    // Live rebinding updates the AccessKit entry label and keyboard_shortcut.
    let save = ActionRef::new("app", "save");
    registry
        .update(&mut vcx, |reg, cx| {
            reg.set_shortcuts(&save, vec![sc("opt+cmd+s")], cx)
        })
        .unwrap();
    vcx.run_until_parked();
    let after_rebind = capture_tree(&mut vcx);
    assert_eq!(after_rebind.tab_stop_count, 0);
    let rebound_item = after_rebind
        .find_by_role_and_label("ListItem", "Save File: ⌥⌘S")
        .expect("rebound legend item");
    assert_eq!(rebound_item.keyboard_shortcut.as_deref(), Some("⌥⌘S"));

    // Compact embedded strip exposes horizontal List with passive ListItems and zero tab stops.
    legend.update(&mut vcx, |view, cx| {
        view.set_style(LegendStyle::Embedded, cx);
        view.set_options(
            LegendOptions::default()
                .with_compact(true)
                .with_shortcut_style(LegendShortcutStyle::Text),
            cx,
        );
    });
    vcx.run_until_parked();
    let compact_tree = capture_tree(&mut vcx);
    assert_eq!(compact_tree.tab_stop_count, 0);
    let list = compact_tree
        .find_by_role_and_label("List", "Keyboard shortcuts")
        .expect("compact list");
    assert_eq!(list.orientation.as_deref(), Some("Horizontal"));
    assert!(
        compact_tree
            .find_by_role_and_label("ListItem", "Save File: ⌥⌘S")
            .is_some()
    );
    assert!(
        compact_tree
            .find_by_role_and_label("ListItem", "Export PDF: ⇧⌘E")
            .is_some()
    );

    // Auto column layout also preserves passive ListItems and zero tab stops.
    legend.update(&mut vcx, |view, cx| {
        view.set_style(LegendStyle::Sheet, cx);
        view.set_options(
            LegendOptions::default()
                .with_columns(LegendColumns::Auto { min_width: 140.0 })
                .with_compact(false),
            cx,
        );
    });
    vcx.run_until_parked();
    let auto_tree = capture_tree(&mut vcx);
    assert_eq!(auto_tree.tab_stop_count, 0);
    assert!(auto_tree.find_by_role_and_label("List", "App").is_some());
    assert!(
        auto_tree
            .find_by_role_and_label("ListItem", "Save File: ⌥⌘S")
            .is_some()
    );
}

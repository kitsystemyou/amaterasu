#[cfg(target_os = "windows")]
use std::cell::RefCell;
use std::rc::Rc;

use amaterasu_backend::{BackendError, HeadlessBackend, HeadlessNode, PlatformBackend};
use amaterasu_core::{
    Dispatcher, DpiScale, FluentTokens, PhysicalRect, Rect, Size, SystemTheme, UiEvent,
    reactive_generation,
};
use amaterasu_ui::{Reconciler, WindowView};

/// Contextual environment metrics provided during each declarative render pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderContext {
    pub dpi: DpiScale,
    pub system_theme: SystemTheme,
    pub resolved_theme: SystemTheme,
    pub tokens: FluentTokens,
    pub viewport: Size,
}

type RenderFn<S> = Box<dyn Fn(&S, &RenderContext) -> WindowView>;
type MessageFn<S, M> = Option<Rc<dyn Fn(&S, M)>>;
type IdHandlerFn<S> = Option<Rc<dyn Fn(&S, u32)>>;

/// Top-level declarative Amaterasu application builder.
pub struct App<S, M: Send + 'static = ()> {
    state: S,
    render: RenderFn<S>,
    dispatcher: Dispatcher<M>,
    on_message: MessageFn<S, M>,
    on_hotkey: IdHandlerFn<S>,
    on_tray_menu: IdHandlerFn<S>,
}

impl<S> App<S, ()> {
    /// Creates an application from initial state `state` and a declarative `render` function.
    pub fn new(state: S, render: impl Fn(&S, &RenderContext) -> WindowView + 'static) -> Self {
        Self::with_messages(state, render)
    }
}

impl<S, M: Send + 'static> App<S, M> {
    /// Creates an application configured to receive typed background messages `M` via [`Dispatcher<M>`].
    pub fn with_messages(
        state: S,
        render: impl Fn(&S, &RenderContext) -> WindowView + 'static,
    ) -> Self {
        Self {
            state,
            render: Box::new(render),
            dispatcher: Dispatcher::new(),
            on_message: None,
            on_hotkey: None,
            on_tray_menu: None,
        }
    }

    /// Returns a cloneable thread-safe [`Dispatcher`] for posting background messages to the UI thread.
    pub fn dispatcher(&self) -> Dispatcher<M> {
        self.dispatcher.clone()
    }

    /// Registers a handler for messages posted via [`Dispatcher`].
    pub fn on_message(mut self, handler: impl Fn(&S, M) + 'static) -> Self {
        self.on_message = Some(Rc::new(handler));
        self
    }

    /// Registers a handler for registered Windows global hotkeys (`WM_HOTKEY`).
    pub fn on_hotkey(mut self, handler: impl Fn(&S, u32) + 'static) -> Self {
        self.on_hotkey = Some(Rc::new(handler));
        self
    }

    /// Registers a handler for system tray context menu selections.
    pub fn on_tray_menu(mut self, handler: impl Fn(&S, u32) + 'static) -> Self {
        self.on_tray_menu = Some(Rc::new(handler));
        self
    }

    /// Mounts the application onto a specific [`PlatformBackend`].
    pub fn mount_with_backend<B: PlatformBackend>(
        self,
        backend: B,
    ) -> Result<MountedApp<S, B, M>, BackendError> {
        MountedApp::mount(self, backend)
    }

    /// Mounts the application onto a [`HeadlessBackend`] wrapped in an ergonomic [`TestSession`].
    pub fn mount_headless(self) -> TestSession<S, M> {
        self.mount_headless_with(HeadlessBackend::new())
    }

    /// Mounts the application onto a pre-configured [`HeadlessBackend`].
    pub fn mount_headless_with(self, backend: HeadlessBackend) -> TestSession<S, M> {
        let mounted = MountedApp::mount(self, backend).expect("headless mount cannot fail");
        TestSession { mounted }
    }

    /// Runs the application event loop.
    ///
    /// On Windows (`target_os = "windows"`), this launches the native Win32/DWM window loop.
    /// On non-Windows hosts, this runs a headless preview mount and prints the rendered tree summary.
    pub fn run(self) -> Result<(), BackendError>
    where
        S: 'static,
    {
        #[cfg(target_os = "windows")]
        {
            use amaterasu_backend::Win32Backend;
            let initial_ctx = RenderContext {
                dpi: DpiScale::DEFAULT,
                system_theme: SystemTheme::Light,
                resolved_theme: SystemTheme::Light,
                tokens: FluentTokens::for_theme(SystemTheme::Light),
                viewport: Size::new(800.0, 600.0),
            };
            let initial_view = (self.render)(&self.state, &initial_ctx);
            let backend = Win32Backend::new(&initial_view.window)?;
            self.dispatcher.set_wakeup_hook(backend.wakeup_hook());
            let mounted = Rc::new(RefCell::new(MountedApp::mount(self, backend)?));
            let mounted_for_hook = Rc::clone(&mounted);
            Win32Backend::set_live_step_hook(Some(Rc::new(move || {
                if let Ok(mut guard) = mounted_for_hook.try_borrow_mut() {
                    let _ = guard.step();
                }
            })));
            while Win32Backend::pump_one_message() {
                if !mounted.borrow_mut().step()? {
                    break;
                }
            }
            Win32Backend::set_live_step_hook(None);
            mounted.borrow_mut().shutdown();
            Ok(())
        }

        #[cfg(not(target_os = "windows"))]
        {
            self.run_headless_preview()
        }
    }

    /// Mounts on `HeadlessBackend`, reconciles, and prints a diagnostic summary of the native tree.
    pub fn run_headless_preview(self) -> Result<(), BackendError> {
        let mut session = self.mount_headless();
        session.step();
        let backend = session.backend();
        let spec = backend.window_spec();
        println!(
            "[Amaterasu Headless Preview] Window: '{}' ({:.0}x{:.0} DIP, DPI: {}, Backdrop: {:?}, Theme: {:?})",
            spec.title,
            spec.width,
            spec.height,
            backend.dpi().dpi(),
            spec.backdrop,
            backend.resolved_theme()
        );
        if let Some(root_id) = backend.root_id() {
            print_headless_tree(backend, root_id, 0);
        }
        if let Some(tray) = backend.tray_icon() {
            println!("  TrayIcon: '{}' ({} items)", tray.tooltip, tray.menu.len());
        }
        if !backend.hotkeys().is_empty() {
            println!("  Hotkeys: {} registered", backend.hotkeys().len());
        }
        Ok(())
    }
}

fn print_headless_tree(backend: &HeadlessBackend, id: amaterasu_ui::NodeId, depth: usize) {
    if let Some(node) = backend.node(id) {
        let indent = "  ".repeat(depth + 1);
        let key_str = node
            .key
            .as_deref()
            .map(|k| format!(" key=\"{k}\""))
            .unwrap_or_default();
        let label_str = node
            .props
            .effective_a11y_label()
            .map(|l| format!(" a11y=\"{l}\""))
            .unwrap_or_default();
        println!(
            "{indent}{:?}{key_str}{label_str} rect=({:.1},{:.1} {:.1}x{:.1}) px=({},{},{}x{})",
            node.kind,
            node.logical_rect.x,
            node.logical_rect.y,
            node.logical_rect.width,
            node.logical_rect.height,
            node.physical_rect.x,
            node.physical_rect.y,
            node.physical_rect.width,
            node.physical_rect.height,
        );
        for &child_id in &node.children {
            print_headless_tree(backend, child_id, depth + 1);
        }
    }
}

/// Mounted application bound to a [`PlatformBackend`].
pub struct MountedApp<S, B: PlatformBackend, M: Send + 'static = ()> {
    app: App<S, M>,
    backend: B,
    reconciler: Reconciler,
    last_generation: u64,
    last_viewport: Size,
    last_dpi: DpiScale,
    last_system_theme: SystemTheme,
}

impl<S, B: PlatformBackend, M: Send + 'static> MountedApp<S, B, M> {
    fn mount(app: App<S, M>, mut backend: B) -> Result<Self, BackendError> {
        let mut reconciler = Reconciler::new();
        let initial_ctx = RenderContext {
            dpi: backend.dpi(),
            system_theme: backend.system_theme(),
            resolved_theme: backend.resolved_theme(),
            tokens: FluentTokens::for_theme(backend.resolved_theme()),
            viewport: backend.viewport(),
        };
        let initial_view = (app.render)(&app.state, &initial_ctx);
        let viewport = Size::new(initial_view.window.width, initial_view.window.height);
        let patches = reconciler.reconcile(&initial_view, viewport, backend.dpi());
        backend.apply_patches(&patches)?;

        let actual_viewport = backend.viewport();
        let actual_dpi = backend.dpi();
        let actual_theme = backend.resolved_theme();
        if actual_viewport != initial_ctx.viewport
            || actual_viewport != viewport
            || actual_dpi != initial_ctx.dpi
            || actual_theme != initial_ctx.resolved_theme
        {
            let actual_ctx = RenderContext {
                dpi: actual_dpi,
                system_theme: backend.system_theme(),
                resolved_theme: actual_theme,
                tokens: FluentTokens::for_theme(actual_theme),
                viewport: actual_viewport,
            };
            let actual_view = (app.render)(&app.state, &actual_ctx);
            let adjust_patches = reconciler.reconcile(&actual_view, actual_viewport, actual_dpi);
            backend.apply_patches(&adjust_patches)?;
        }

        // Re-render once if WindowSpec changed resolved theme or viewport on mount.
        let mut mounted = Self {
            app,
            backend,
            reconciler,
            last_generation: reactive_generation(),
            last_viewport: actual_viewport,
            last_dpi: DpiScale::DEFAULT,
            last_system_theme: SystemTheme::Light,
        };
        mounted.last_dpi = mounted.backend.dpi();
        mounted.last_system_theme = mounted.backend.system_theme();
        Ok(mounted)
    }

    /// Processes queued backend events and dispatcher messages, reconciling if state/metrics changed.
    ///
    /// Returns `false` if [`UiEvent::CloseRequested`] was received.
    pub fn step(&mut self) -> Result<bool, BackendError> {
        let messages = self.app.dispatcher.drain();
        if let Some(ref handler) = self.app.on_message {
            for msg in messages {
                handler(&self.app.state, msg);
            }
        }

        let events = self.backend.poll_events();
        let mut keep_running = true;
        let mut env_changed = false;

        for event in events {
            match &event {
                UiEvent::CloseRequested => {
                    keep_running = false;
                }
                UiEvent::WindowResized { .. }
                | UiEvent::DpiChanged { .. }
                | UiEvent::SystemThemeChanged { .. } => {
                    env_changed = true;
                }
                UiEvent::HotkeyPressed { id } => {
                    if let Some(ref handler) = self.app.on_hotkey {
                        handler(&self.app.state, *id);
                    }
                }
                UiEvent::TrayMenuSelected { id } => {
                    if let Some(ref handler) = self.app.on_tray_menu {
                        handler(&self.app.state, *id);
                    }
                }
                _ => {
                    self.reconciler.dispatch_event(&event);
                }
            }
        }

        let current_gen = reactive_generation();
        let current_viewport = self.backend.viewport();
        let current_dpi = self.backend.dpi();
        let current_sys_theme = self.backend.system_theme();

        if env_changed
            || current_gen != self.last_generation
            || current_viewport != self.last_viewport
            || current_dpi != self.last_dpi
            || current_sys_theme != self.last_system_theme
        {
            let ctx = self.render_context();
            let view = (self.app.render)(&self.app.state, &ctx);
            let patches = self
                .reconciler
                .reconcile(&view, current_viewport, current_dpi);
            self.backend.apply_patches(&patches)?;
            self.last_generation = reactive_generation();
            self.last_viewport = current_viewport;
            self.last_dpi = current_dpi;
            self.last_system_theme = current_sys_theme;
        }

        Ok(keep_running)
    }

    pub fn render_context(&self) -> RenderContext {
        let resolved = self.backend.resolved_theme();
        RenderContext {
            dpi: self.backend.dpi(),
            system_theme: self.backend.system_theme(),
            resolved_theme: resolved,
            tokens: FluentTokens::for_theme(resolved),
            viewport: self.backend.viewport(),
        }
    }

    pub fn state(&self) -> &S {
        &self.app.state
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn shutdown(&mut self) {
        self.backend.shutdown();
    }
}

/// High-level headless test driver wrapping [`MountedApp<S, HeadlessBackend, M>`].
pub struct TestSession<S, M: Send + 'static = ()> {
    mounted: MountedApp<S, HeadlessBackend, M>,
}

impl<S, M: Send + 'static> TestSession<S, M> {
    /// Processes any pending events and reactive updates.
    pub fn step(&mut self) -> &mut Self {
        self.mounted.step().expect("headless step cannot fail");
        self
    }

    /// Simulates clicking a button identified by `key` and reconciles immediately.
    pub fn click(&mut self, key: &str) -> &mut Self {
        self.mounted
            .backend_mut()
            .simulate_click_key(key)
            .expect("click target key should exist");
        self.step()
    }

    /// Simulates IME/text input on a `TextInput` identified by `key` and reconciles immediately.
    pub fn type_text(&mut self, key: &str, text: &str) -> &mut Self {
        self.mounted
            .backend_mut()
            .simulate_type_key(key, text)
            .expect("text_input target key should exist");
        self.step()
    }

    /// Simulates toggling a `Checkbox` identified by `key` and reconciles immediately.
    pub fn toggle(&mut self, key: &str) -> &mut Self {
        self.mounted
            .backend_mut()
            .simulate_toggle_key(key)
            .expect("checkbox target key should exist");
        self.step()
    }

    /// Simulates selecting an item index in a `ListView` identified by `key` and reconciles immediately.
    pub fn select(&mut self, key: &str, index: usize) -> &mut Self {
        self.mounted
            .backend_mut()
            .simulate_select_key(key, index)
            .expect("list_view target key should exist");
        self.step()
    }

    /// Simulates dragging a `Splitter` identified by `key` by `delta_dip` DIPs and reconciles immediately.
    pub fn drag(&mut self, key: &str, delta_dip: f32) -> &mut Self {
        self.mounted
            .backend_mut()
            .simulate_drag_key(key, delta_dip)
            .expect("splitter target key should exist");
        self.step()
    }

    /// Simulates switching monitor DPI (`WM_DPICHANGED`) and recalculates physical rects.
    pub fn set_dpi(&mut self, dpi: u32) -> &mut Self {
        self.mounted.backend_mut().simulate_dpi_change(dpi);
        self.step()
    }

    /// Simulates switching the OS theme (`WM_SETTINGCHANGE`) and re-renders.
    pub fn set_system_theme(&mut self, theme: SystemTheme) -> &mut Self {
        self.mounted.backend_mut().simulate_system_theme(theme);
        self.step()
    }

    /// Simulates resizing the window viewport in DIPs and recomputes Flexbox layout.
    pub fn resize(&mut self, width: f32, height: f32) -> &mut Self {
        self.mounted.backend_mut().simulate_resize(width, height);
        self.step()
    }

    /// Simulates pressing a registered global hotkey (`WM_HOTKEY`).
    pub fn trigger_hotkey(&mut self, id: u32) -> &mut Self {
        self.mounted.backend_mut().simulate_hotkey(id);
        self.step()
    }

    /// Simulates clicking a system tray menu item.
    pub fn trigger_tray_menu(&mut self, id: u32) -> &mut Self {
        self.mounted.backend_mut().simulate_tray_menu(id);
        self.step()
    }

    pub fn node(&self, key: &str) -> Option<&HeadlessNode> {
        self.mounted.backend().find_by_key(key)
    }

    pub fn rect(&self, key: &str) -> Option<Rect> {
        self.node(key).map(|n| n.logical_rect)
    }

    pub fn physical_rect(&self, key: &str) -> Option<PhysicalRect> {
        self.node(key).map(|n| n.physical_rect)
    }

    pub fn tokens(&self) -> FluentTokens {
        self.mounted.render_context().tokens
    }

    /// Asserts that a widget identified by `key` exposes the expected UI Automation label.
    pub fn assert_a11y_label(&self, key: &str, expected: &str) {
        let node = self
            .node(key)
            .unwrap_or_else(|| panic!("expected node with key '{key}'"));
        assert_eq!(
            node.props.effective_a11y_label(),
            Some(expected),
            "unexpected accessibility label for '{key}'"
        );
    }

    pub fn state(&self) -> &S {
        self.mounted.state()
    }

    pub fn backend(&self) -> &HeadlessBackend {
        self.mounted.backend()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    #[test]
    fn test_session_end_to_end_reactivity_dpi_and_dispatcher() {
        #[derive(Clone)]
        struct State {
            count: Signal<i32>,
            summary: Computed<String>,
        }

        let count = Signal::new(0);
        let c_for_computed = count.clone();
        let summary = Computed::new(move || format!("Count: {}", c_for_computed.get()));

        let app = App::with_messages(State { count, summary }, |state, ctx| {
            let inc = state.count.clone();
            let dec = state.count.clone();
            let theme_tag = match ctx.resolved_theme {
                SystemTheme::Light => "Light",
                SystemTheme::Dark => "Dark",
            };
            WindowView::new(
                "Counter Test",
                420.0,
                260.0,
                v_stack()
                    .padding(16.0)
                    .gap(12.0)
                    .child(label(format!("{} [{}]", state.summary.get(), theme_tag)).key("summary"))
                    .child(
                        h_stack()
                            .gap(8.0)
                            .child(
                                button("+1")
                                    .key("inc")
                                    .a11y_label("Increment Counter")
                                    .on_click(move || inc.update(|v| *v += 1)),
                            )
                            .child(
                                button("-1")
                                    .key("dec")
                                    .on_click(move || dec.update(|v| *v -= 1)),
                            ),
                    ),
            )
            .backdrop(Backdrop::Mica)
            .theme_mode(ThemeMode::System)
        })
        .on_message(|state, delta: i32| {
            state.count.update(|v| *v += delta);
        });

        let tx = app.dispatcher();
        let mut session = app.mount_headless();

        session.assert_a11y_label("inc", "Increment Counter");
        assert_eq!(
            session.node("summary").expect("summary").props.text,
            "Count: 0 [Light]"
        );

        session.click("inc").click("inc");
        assert_eq!(session.state().count.get(), 2);
        assert_eq!(
            session.node("summary").expect("summary").props.text,
            "Count: 2 [Light]"
        );

        // Background thread message delivery via Dispatcher
        std::thread::spawn(move || {
            tx.send(10);
        })
        .join()
        .expect("worker thread");
        session.step();
        assert_eq!(session.state().count.get(), 12);

        // Dark mode & 150% DPI scaling
        session.set_system_theme(SystemTheme::Dark).set_dpi(144);
        assert_eq!(
            session.node("summary").expect("summary").props.text,
            "Count: 12 [Dark]"
        );
        assert_eq!(
            session.tokens().background,
            FluentTokens::for_theme(SystemTheme::Dark).background
        );
        let inc_rect = session.rect("inc").expect("inc rect");
        let inc_phys = session.physical_rect("inc").expect("inc physical rect");
        assert_eq!(inc_phys.width, (inc_rect.width * 1.5).round() as i32);
    }

    #[test]
    fn test_session_splitter_drag_updates_and_respects_disabled() {
        #[derive(Clone)]
        struct SplitState {
            left_w: Signal<f32>,
            drag_ended: Signal<u32>,
            locked: Signal<bool>,
        }

        let state = SplitState {
            left_w: Signal::new(200.0),
            drag_ended: Signal::new(0),
            locked: Signal::new(false),
        };

        let app = App::new(state, |st, _ctx| {
            let w_sig = st.left_w.clone();
            let end_sig = st.drag_ended.clone();
            let w = st.left_w.get();
            let locked = st.locked.get();

            WindowView::new(
                "Splitter Test",
                640.0,
                400.0,
                h_stack()
                    .child(v_stack().width(w).child(label("Left").key("left-lbl")))
                    .child(
                        v_splitter()
                            .key("split")
                            .disabled(locked)
                            .on_drag(move |delta| {
                                w_sig.update(|cur| *cur = (*cur + delta).clamp(100.0, 500.0));
                            })
                            .on_drag_end(move || {
                                end_sig.update(|n| *n += 1);
                            }),
                    )
                    .child(
                        v_stack()
                            .flex_grow(1.0)
                            .child(label("Right").key("right-lbl")),
                    ),
            )
        });

        let mut session = app.mount_headless();
        let initial_right_x = session.rect("right-lbl").expect("right").x;
        session.drag("split", 60.0);
        assert!((session.state().left_w.get() - 260.0).abs() < 0.01);
        assert_eq!(session.state().drag_ended.get(), 1);
        let moved_right_x = session.rect("right-lbl").expect("right moved").x;
        assert!((moved_right_x - initial_right_x - 60.0).abs() < 0.5);

        session.state().locked.set(true);
        session.step().drag("split", 40.0);
        assert!((session.state().left_w.get() - 260.0).abs() < 0.01);
        assert_eq!(session.state().drag_ended.get(), 1);
    }

    #[test]
    fn modern_rounded_widgets_and_layout() {
        let playing = Signal::new(false);
        let app = App::new(playing, |playing, _ctx| {
            let p = playing.clone();
            WindowView::new(
                "Rounded Panel",
                460.0,
                300.0,
                card()
                    .key("panel-card")
                    .gap(10.0)
                    .child(badge(if playing.get() { "Playing" } else { "Idle" }).key("badge"))
                    .child(
                        h_stack()
                            .gap(8.0)
                            .child(
                                circle_button("▶", 40.0)
                                    .key("play-circle")
                                    .accent()
                                    .on_click(move || p.update(|v| *v = !*v)),
                            )
                            .child(pill_button("Generate").key("gen-pill").subtle())
                            .child(button("Outline").key("out-btn").outline()),
                    ),
            )
        });

        let mut session = app.mount_headless();
        let card_node = session.node("panel-card").expect("panel-card");
        assert_eq!(card_node.props.corner_style, CornerStyle::Rounded(12));
        assert!(card_node.props.surface_fill);

        let circle_rect = session.rect("play-circle").expect("circle rect");
        assert_eq!(circle_rect.width, 40.0);
        assert_eq!(circle_rect.height, 40.0);

        let pill = session.node("gen-pill").expect("pill");
        assert_eq!(pill.props.corner_style, CornerStyle::Pill);
        assert_eq!(pill.props.variant, VisualVariant::Subtle);

        let out = session.node("out-btn").expect("out-btn");
        assert_eq!(out.props.corner_style, CornerStyle::Rounded(6));
        assert_eq!(out.props.variant, VisualVariant::Outline);

        session.click("play-circle");
        assert_eq!(session.node("badge").expect("badge").props.text, "Playing");
    }
}

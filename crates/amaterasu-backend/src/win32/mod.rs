pub mod ffi;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use amaterasu_core::{
    Color, ControlState, CornerStyle, Dip, DpiScale, FluentTokens, HotkeySpec, PhysicalPx,
    PhysicalRect, RoundedShapeSpec, Size, SystemTheme, TrayIconSpec, UiEvent, VisualVariant,
    WindowSpec, rasterize_rounded_shape,
};
use amaterasu_ui::{NativeProps, NodeId, Patch, WidgetKind};

use crate::backend::{BackendError, PlatformBackend};
use ffi::*;

thread_local! {
    static LIVE_STEP_HOOK: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

struct ControlEntry {
    hwnd: HWND,
    kind: WidgetKind,
    props: NativeProps,
}

#[derive(Clone)]
struct SharedVisualNode {
    parent: Option<NodeId>,
    kind: WidgetKind,
    props: NativeProps,
    physical_rect: PhysicalRect,
    hovered: bool,
}

struct SharedState {
    events: VecDeque<UiEvent>,
    resolved_theme: SystemTheme,
    min_size_dip: Option<Size>,
    dpi: u32,
    ui_font_handle: usize,
    light_bg_brush: usize,
    dark_bg_brush: usize,
    light_surface_brush: usize,
    dark_surface_brush: usize,
    nodes: HashMap<NodeId, SharedVisualNode>,
    hwnd_to_node: HashMap<usize, NodeId>,
    draw_order: Vec<NodeId>,
}

struct SharedBridge {
    state: Mutex<SharedState>,
}

struct ButtonSubclassData {
    orig_proc: WNDPROC,
    node_id: NodeId,
    bridge: Arc<SharedBridge>,
}

struct SplitterHwndState {
    node_id: u64,
    vertical_bar: bool,
    dragging: bool,
    hovered: bool,
    last_screen_pos: i32,
}

/// Native Windows backend using direct Win32/DWM/Shell FFI with zero external crate dependencies.
pub struct Win32Backend {
    hinstance: HINSTANCE,
    main_hwnd: HWND,
    ui_font: HFONT,
    controls: HashMap<NodeId, ControlEntry>,
    hwnd_to_node: HashMap<usize, NodeId>,
    registered_hotkeys: Vec<u32>,
    tray_installed: bool,
    window_spec: WindowSpec,
    viewport: Size,
    dpi: DpiScale,
    system_theme: SystemTheme,
    bridge: Arc<SharedBridge>,
}

impl Win32Backend {
    /// Registers or clears the UI-thread callback invoked immediately during modal Win32 resize/DPI events.
    pub fn set_live_step_hook(hook: Option<Rc<dyn Fn()>>) {
        LIVE_STEP_HOOK.with(|slot| {
            *slot.borrow_mut() = hook;
        });
    }

    /// Blocks until the next Win32 message arrives and dispatches it to the window procedure.
    pub fn pump_one_message() -> bool {
        unsafe {
            let mut msg: MSG = zeroed();
            let res = GetMessageW(&mut msg, null_mut(), 0, 0);
            if res <= 0 {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            true
        }
    }

    /// Initializes Per-Monitor DPI v2 awareness and creates the top-level native window.
    pub fn new(initial: &WindowSpec) -> Result<Self, BackendError> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hinstance = GetModuleHandleW(null());
            let class_name = to_wide_null("AmaterasuWindowClass");

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as UINT,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let splitter_class_name = to_wide_null("AmaterasuSplitterClass");
            let splitter_wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as UINT,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(splitter_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: splitter_class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&splitter_wc);

            let system_theme = detect_system_theme();
            let resolved_theme = initial.theme_mode.resolve(system_theme);
            let light_tokens = FluentTokens::for_theme(SystemTheme::Light);
            let dark_tokens = FluentTokens::for_theme(SystemTheme::Dark);

            let light_bg_brush = CreateSolidBrush(light_tokens.background.to_colorref()) as usize;
            let dark_bg_brush = CreateSolidBrush(dark_tokens.background.to_colorref()) as usize;
            let light_surface_brush = CreateSolidBrush(light_tokens.surface.to_colorref()) as usize;
            let dark_surface_brush = CreateSolidBrush(dark_tokens.surface.to_colorref()) as usize;

            let raw_sys_dpi = GetDpiForSystem();
            let sys_dpi = DpiScale::from_dpi(if raw_sys_dpi == 0 { 96 } else { raw_sys_dpi });

            let bridge = Arc::new(SharedBridge {
                state: Mutex::new(SharedState {
                    events: VecDeque::new(),
                    resolved_theme,
                    min_size_dip: initial.min_size,
                    dpi: sys_dpi.dpi(),
                    ui_font_handle: 0,
                    light_bg_brush,
                    dark_bg_brush,
                    light_surface_brush,
                    dark_surface_brush,
                    nodes: HashMap::new(),
                    hwnd_to_node: HashMap::new(),
                    draw_order: Vec::new(),
                }),
            });
            let bridge_ptr = Arc::into_raw(Arc::clone(&bridge)) as *mut c_void;

            let (outer_w, outer_h) =
                compute_outer_window_size(initial.width, initial.height, sys_dpi, true);
            let title = to_wide_null(&initial.title);

            // Create hidden first so GWLP_USERDATA, theme, and DPI font are ready before first paint.
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                outer_w,
                outer_h,
                null_mut(),
                null_mut(),
                hinstance,
                bridge_ptr,
            );
            if hwnd.is_null() {
                drop(Arc::from_raw(bridge_ptr as *const SharedBridge));
                free_brushes(
                    light_bg_brush,
                    dark_bg_brush,
                    light_surface_brush,
                    dark_surface_brush,
                );
                return Err(BackendError::WindowCreationFailed(
                    "CreateWindowExW returned null".to_string(),
                ));
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, bridge_ptr as isize);
            let actual_dpi = DpiScale::from_dpi(GetDpiForWindow(hwnd));
            if actual_dpi.dpi() != sys_dpi.dpi() {
                let (adj_w, adj_h) =
                    compute_outer_window_size(initial.width, initial.height, actual_dpi, true);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    0,
                    0,
                    adj_w,
                    adj_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | 0x0002, // SWP_NOMOVE
                );
            }
            if let Ok(mut st) = bridge.state.lock() {
                st.dpi = actual_dpi.dpi();
            }

            let ui_font = create_dpi_font(actual_dpi);
            if let Ok(mut st) = bridge.state.lock() {
                st.ui_font_handle = ui_font as usize;
            }

            let mut backend = Self {
                hinstance,
                main_hwnd: hwnd,
                ui_font,
                controls: HashMap::new(),
                hwnd_to_node: HashMap::new(),
                registered_hotkeys: Vec::new(),
                tray_installed: false,
                window_spec: initial.clone(),
                viewport: Size::new(initial.width, initial.height),
                dpi: actual_dpi,
                system_theme,
                bridge,
            };
            backend.apply_window_attributes(initial);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            backend.viewport = query_client_dip(hwnd, actual_dpi);
            Ok(backend)
        }
    }

    /// Returns a thread-safe wakeup closure suitable for `Dispatcher::set_wakeup_hook`.
    pub fn wakeup_hook(&self) -> impl Fn() + Send + Sync + 'static {
        let hwnd_addr = self.main_hwnd as usize;
        move || unsafe {
            PostMessageW(hwnd_addr as HWND, WM_AMATERASU_WAKEUP, 0, 0);
        }
    }

    /// Blocks until the next Win32 message arrives and dispatches it to the window procedure.
    pub fn wait_and_pump_message(&self) -> bool {
        Self::pump_one_message()
    }

    fn pump_nonblocking(&self) {
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, 1) != 0 {
                if msg.message == 0x0012 {
                    // WM_QUIT
                    if let Ok(mut st) = self.bridge.state.lock() {
                        st.events.push_back(UiEvent::CloseRequested);
                    }
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn apply_window_attributes(&mut self, spec: &WindowSpec) {
        let resolved = spec.theme_mode.resolve(self.system_theme);
        let prev_resolved = self
            .bridge
            .state
            .lock()
            .map(|st| st.resolved_theme)
            .unwrap_or(resolved);

        if let Ok(mut st) = self.bridge.state.lock() {
            st.resolved_theme = resolved;
            st.min_size_dip = spec.min_size;
        }

        unsafe {
            let title = to_wide_null(&spec.title);
            SetWindowTextW(self.main_hwnd, title.as_ptr());

            let dark: BOOL = match resolved {
                SystemTheme::Dark => 1,
                SystemTheme::Light => 0,
            };
            DwmSetWindowAttribute(
                self.main_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const BOOL).cast(),
                size_of::<BOOL>() as DWORD,
            );

            let backdrop = spec.backdrop.dwm_backdrop_type();
            DwmSetWindowAttribute(
                self.main_hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop as *const u32).cast(),
                size_of::<u32>() as DWORD,
            );

            if prev_resolved != resolved {
                for entry in self.controls.values() {
                    apply_control_theme(entry.hwnd, entry.kind, resolved);
                }
            }
        }
    }

    fn refresh_dpi_font(&mut self) {
        unsafe {
            let new_font = create_dpi_font(self.dpi);
            if !new_font.is_null() {
                let old_font = self.ui_font;
                self.ui_font = new_font;
                if let Ok(mut st) = self.bridge.state.lock() {
                    st.ui_font_handle = new_font as usize;
                }
                for entry in self.controls.values() {
                    SendMessageW(entry.hwnd, WM_SETFONT, self.ui_font as WPARAM, 1);
                }
                if !old_font.is_null() {
                    DeleteObject(old_font as HGDIOBJ);
                }
            }
        }
    }

    fn create_control(
        &mut self,
        id: NodeId,
        kind: WidgetKind,
        props: &NativeProps,
    ) -> Result<(), BackendError> {
        let (class_name, style): (&str, DWORD) = match kind {
            WidgetKind::Container | WidgetKind::Spacer => {
                // Layout-only nodes do not allocate an extra HWND.
                return Ok(());
            }
            WidgetKind::Label if props.surface_fill => {
                // Surface-filled labels (e.g. pill badges) are painted directly in WM_PAINT.
                return Ok(());
            }
            WidgetKind::Label => (
                "STATIC",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | SS_NOPREFIX,
            ),
            WidgetKind::Button => (
                "BUTTON",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP | BS_OWNERDRAW,
            ),
            WidgetKind::TextInput => (
                "EDIT",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL,
            ),
            WidgetKind::Checkbox => (
                "BUTTON",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP | BS_AUTOCHECKBOX,
            ),
            WidgetKind::ListView => (
                "LISTBOX",
                WS_CHILD
                    | WS_VISIBLE
                    | WS_CLIPSIBLINGS
                    | WS_TABSTOP
                    | WS_BORDER
                    | WS_VSCROLL
                    | LBS_NOTIFY
                    | LBS_NOINTEGRALHEIGHT,
            ),
            WidgetKind::Divider => (
                "STATIC",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | SS_ETCHEDHORZ,
            ),
            WidgetKind::Splitter => (
                "AmaterasuSplitterClass",
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            ),
        };

        let disabled_flag = if props.disabled { WS_DISABLED } else { 0 };
        let class_w = to_wide_null(class_name);
        let initial_text = format_control_text(kind, &props.text);
        let text_w = to_wide_null(&initial_text);

        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class_w.as_ptr(),
                text_w.as_ptr(),
                style | disabled_flag,
                0,
                0,
                100,
                28,
                self.main_hwnd,
                (id.raw() as usize) as HMENU,
                self.hinstance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err(BackendError::ControlOperationFailed(format!(
                    "failed to create Win32 control for node {}",
                    id.raw()
                )));
            }
            if kind == WidgetKind::Splitter {
                let splitter_state = Box::into_raw(Box::new(SplitterHwndState {
                    node_id: id.raw(),
                    vertical_bar: props.vertical,
                    dragging: false,
                    hovered: false,
                    last_screen_pos: 0,
                }));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, splitter_state as isize);
            }
            if !self.ui_font.is_null() {
                SendMessageW(hwnd, WM_SETFONT, self.ui_font as WPARAM, 0);
            }
            if kind == WidgetKind::Button {
                let prev_proc_raw = GetWindowLongPtrW(hwnd, GWLP_WNDPROC) as usize;
                let orig_proc: WNDPROC = if prev_proc_raw != 0 {
                    Some(std::mem::transmute::<
                        usize,
                        unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT,
                    >(prev_proc_raw))
                } else {
                    None
                };
                let subclass_data = Box::new(ButtonSubclassData {
                    orig_proc,
                    node_id: id,
                    bridge: Arc::clone(&self.bridge),
                });
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(subclass_data) as isize);
                SetWindowLongPtrW(
                    hwnd,
                    GWLP_WNDPROC,
                    button_subclass_proc as *const () as usize as isize,
                );
            }
            apply_control_theme(hwnd, kind, self.resolved_theme());
            Self::sync_control_props(hwnd, kind, props);
            self.hwnd_to_node.insert(hwnd as usize, id);
            if let Ok(mut st) = self.bridge.state.lock() {
                st.hwnd_to_node.insert(hwnd as usize, id);
            }
            self.controls.insert(
                id,
                ControlEntry {
                    hwnd,
                    kind,
                    props: props.clone(),
                },
            );
        }
        Ok(())
    }

    unsafe fn sync_control_props(hwnd: HWND, kind: WidgetKind, props: &NativeProps) {
        unsafe {
            EnableWindow(hwnd, if props.disabled { 0 } else { 1 });
            match kind {
                WidgetKind::Label | WidgetKind::TextInput => {
                    let formatted = format_control_text(kind, &props.text);
                    let text_w = to_wide_null(&formatted);
                    SetWindowTextW(hwnd, text_w.as_ptr());
                }
                WidgetKind::Button => {
                    let text_w = to_wide_null(&props.text);
                    SetWindowTextW(hwnd, text_w.as_ptr());
                    InvalidateRect(hwnd, null(), 0);
                }
                WidgetKind::Checkbox => {
                    let formatted = format_control_text(kind, &props.text);
                    let text_w = to_wide_null(&formatted);
                    SetWindowTextW(hwnd, text_w.as_ptr());
                    let state = if props.checked {
                        BST_CHECKED
                    } else {
                        BST_UNCHECKED
                    };
                    SendMessageW(hwnd, BM_SETCHECK, state, 0);
                }
                WidgetKind::ListView => {
                    SendMessageW(hwnd, LB_RESETCONTENT, 0, 0);
                    for item in &props.items {
                        let item_w = to_wide_null(item);
                        SendMessageW(hwnd, LB_ADDSTRING, 0, item_w.as_ptr() as LPARAM);
                    }
                    if let Some(sel) = props.selected_index {
                        SendMessageW(hwnd, LB_SETCURSEL, sel, 0);
                    }
                }
                WidgetKind::Splitter => {
                    let st_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SplitterHwndState;
                    if !st_ptr.is_null() {
                        (*st_ptr).vertical_bar = props.vertical;
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                WidgetKind::Container | WidgetKind::Spacer | WidgetKind::Divider => {}
            }
        }
    }

    fn sync_tray(&mut self, spec: Option<&TrayIconSpec>) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as DWORD;
            nid.hWnd = self.main_hwnd;
            nid.uID = 1;

            if let Some(tray) = spec {
                nid.uFlags = NIF_MESSAGE | NIF_TIP;
                nid.uCallbackMessage = WM_AMATERASU_TRAY;
                let tip_utf16: Vec<u16> = tray.tooltip.encode_utf16().take(127).collect();
                for (dst, src) in nid.szTip.iter_mut().zip(tip_utf16.iter()) {
                    *dst = *src;
                }
                let op = if self.tray_installed {
                    NIM_MODIFY
                } else {
                    NIM_ADD
                };
                Shell_NotifyIconW(op, &mut nid);
                self.tray_installed = true;
            } else if self.tray_installed {
                Shell_NotifyIconW(NIM_DELETE, &mut nid);
                self.tray_installed = false;
            }
        }
    }

    fn sync_hotkeys(&mut self, hotkeys: &[HotkeySpec]) {
        unsafe {
            for id in self.registered_hotkeys.drain(..) {
                UnregisterHotKey(self.main_hwnd, id as i32);
            }
            for hk in hotkeys {
                if RegisterHotKey(
                    self.main_hwnd,
                    hk.id as i32,
                    hk.modifiers.bits(),
                    hk.key as UINT,
                ) != 0
                {
                    self.registered_hotkeys.push(hk.id);
                }
            }
        }
    }
}

impl PlatformBackend for Win32Backend {
    fn apply_patches(&mut self, patches: &[Patch]) -> Result<(), BackendError> {
        let mut layout_updates = Vec::new();
        let mut needs_redraw = false;

        for patch in patches {
            match patch {
                Patch::UpdateWindow(spec) => {
                    self.window_spec = spec.clone();
                    self.apply_window_attributes(spec);
                    needs_redraw = true;
                }
                Patch::CreateNode {
                    id,
                    parent,
                    kind,
                    props,
                    ..
                } => {
                    if let Ok(mut st) = self.bridge.state.lock() {
                        st.nodes.insert(
                            *id,
                            SharedVisualNode {
                                parent: *parent,
                                kind: *kind,
                                props: props.clone(),
                                physical_rect: PhysicalRect::default(),
                                hovered: false,
                            },
                        );
                        st.draw_order.push(*id);
                    }
                    self.create_control(*id, *kind, props)?;
                    needs_redraw = true;
                }
                Patch::UpdateProps { id, props } => {
                    let mut kind_opt = None;
                    if let Ok(mut st) = self.bridge.state.lock()
                        && let Some(node) = st.nodes.get_mut(id)
                    {
                        node.props = props.clone();
                        kind_opt = Some(node.kind);
                    }
                    if kind_opt == Some(WidgetKind::Label) {
                        if props.surface_fill {
                            if let Some(entry) = self.controls.remove(id) {
                                self.hwnd_to_node.remove(&(entry.hwnd as usize));
                                if let Ok(mut st) = self.bridge.state.lock() {
                                    st.hwnd_to_node.remove(&(entry.hwnd as usize));
                                }
                                unsafe { DestroyWindow(entry.hwnd) };
                            }
                        } else if !self.controls.contains_key(id) {
                            self.create_control(*id, WidgetKind::Label, props)?;
                        }
                    }
                    if let Some(entry) = self.controls.get_mut(id) {
                        entry.props = props.clone();
                        let hwnd = entry.hwnd;
                        let kind = entry.kind;
                        unsafe {
                            Self::sync_control_props(hwnd, kind, props);
                        }
                    }
                    needs_redraw = true;
                }
                Patch::SetLayout {
                    id, physical_rect, ..
                } => {
                    if let Ok(mut st) = self.bridge.state.lock()
                        && let Some(node) = st.nodes.get_mut(id)
                    {
                        node.physical_rect = *physical_rect;
                    }
                    if let Some(entry) = self.controls.get(id) {
                        layout_updates.push((entry.hwnd, *physical_rect));
                    }
                }
                Patch::RemoveNode { id } => {
                    if let Ok(mut st) = self.bridge.state.lock() {
                        st.nodes.remove(id);
                        st.draw_order.retain(|existing| existing != id);
                    }
                    if let Some(entry) = self.controls.remove(id) {
                        self.hwnd_to_node.remove(&(entry.hwnd as usize));
                        if let Ok(mut st) = self.bridge.state.lock() {
                            st.hwnd_to_node.remove(&(entry.hwnd as usize));
                        }
                        unsafe {
                            DestroyWindow(entry.hwnd);
                        }
                    }
                    needs_redraw = true;
                }
                Patch::SyncTray(tray) => {
                    self.sync_tray(tray.as_ref());
                }
                Patch::SyncHotkeys(hotkeys) => {
                    self.sync_hotkeys(hotkeys);
                }
            }
        }

        if !layout_updates.is_empty() {
            needs_redraw = true;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS;
            unsafe {
                let mut hdwp = BeginDeferWindowPos(layout_updates.len() as i32);
                if !hdwp.is_null() {
                    for (hwnd, rect) in &layout_updates {
                        hdwp = DeferWindowPos(
                            hdwp,
                            *hwnd,
                            null_mut(),
                            rect.x,
                            rect.y,
                            rect.width.max(0),
                            rect.height.max(0),
                            flags,
                        );
                        if hdwp.is_null() {
                            break;
                        }
                    }
                    if !hdwp.is_null() {
                        EndDeferWindowPos(hdwp);
                    }
                } else {
                    for (hwnd, rect) in &layout_updates {
                        SetWindowPos(
                            *hwnd,
                            null_mut(),
                            rect.x,
                            rect.y,
                            rect.width.max(0),
                            rect.height.max(0),
                            flags,
                        );
                    }
                }
            }
        }

        if needs_redraw {
            unsafe {
                RedrawWindow(
                    self.main_hwnd,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }

        Ok(())
    }

    fn poll_events(&mut self) -> Vec<UiEvent> {
        self.pump_nonblocking();
        let mut drained = Vec::new();
        let mut dpi_changed = false;
        let mut theme_changed = false;

        if let Ok(mut st) = self.bridge.state.lock() {
            while let Some(ev) = st.events.pop_front() {
                match &ev {
                    UiEvent::WindowResized { width, height } => {
                        self.viewport = Size::new(*width, *height);
                    }
                    UiEvent::DpiChanged { dpi } => {
                        self.dpi = DpiScale::from_dpi(*dpi);
                        st.dpi = self.dpi.dpi();
                        dpi_changed = true;
                    }
                    UiEvent::SystemThemeChanged { theme } => {
                        self.system_theme = *theme;
                        theme_changed = true;
                    }
                    _ => {}
                }
                drained.push(ev);
            }
        }

        if dpi_changed {
            self.refresh_dpi_font();
            self.viewport = query_client_dip(self.main_hwnd, self.dpi);
        }
        if theme_changed {
            let spec = self.window_spec.clone();
            self.apply_window_attributes(&spec);
        }

        drained
    }

    fn dpi(&self) -> DpiScale {
        self.dpi
    }

    fn viewport(&self) -> Size {
        self.viewport
    }

    fn system_theme(&self) -> SystemTheme {
        self.system_theme
    }

    fn resolved_theme(&self) -> SystemTheme {
        self.window_spec.theme_mode.resolve(self.system_theme)
    }

    fn shutdown(&mut self) {
        Self::set_live_step_hook(None);
        self.sync_tray(None);
        self.sync_hotkeys(&[]);

        let brushes = self
            .bridge
            .state
            .lock()
            .map(|st| {
                (
                    st.light_bg_brush,
                    st.dark_bg_brush,
                    st.light_surface_brush,
                    st.dark_surface_brush,
                )
            })
            .unwrap_or((0, 0, 0, 0));

        unsafe {
            if let Ok(mut st) = self.bridge.state.lock() {
                st.ui_font_handle = 0;
            }
            let ptr = GetWindowLongPtrW(self.main_hwnd, GWLP_USERDATA);
            if ptr != 0 {
                SetWindowLongPtrW(self.main_hwnd, GWLP_USERDATA, 0);
                drop(Arc::from_raw(ptr as *const SharedBridge));
            }
            DestroyWindow(self.main_hwnd);
            if !self.ui_font.is_null() {
                DeleteObject(self.ui_font as HGDIOBJ);
                self.ui_font = null_mut();
            }
            free_brushes(brushes.0, brushes.1, brushes.2, brushes.3);
        }
    }
}

fn format_control_text(kind: WidgetKind, raw: &str) -> String {
    match kind {
        WidgetKind::Checkbox => raw.replace('&', "&&"),
        _ => raw.to_string(),
    }
}

fn detect_system_theme() -> SystemTheme {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide_null("AppsUseLightTheme");
    let mut data: DWORD = 1;
    let mut data_size: DWORD = size_of::<DWORD>() as DWORD;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut data as *mut DWORD).cast(),
            &mut data_size,
        )
    };
    if status == 0 && data == 0 {
        SystemTheme::Dark
    } else {
        SystemTheme::Light
    }
}

fn compute_outer_window_size(
    client_w_dip: f32,
    client_h_dip: f32,
    dpi: DpiScale,
    clamp_to_workarea: bool,
) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: dpi.to_physical(Dip(client_w_dip)).0.max(1),
        bottom: dpi.to_physical(Dip(client_h_dip)).0.max(1),
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0, dpi.dpi());
    }
    let mut outer_w = (rc.right - rc.left).max(1);
    let mut outer_h = (rc.bottom - rc.top).max(1);

    if clamp_to_workarea {
        let mut work = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0)
        };
        if ok != 0 && work.right > work.left && work.bottom > work.top {
            outer_w = outer_w.min(work.right - work.left);
            outer_h = outer_h.min(work.bottom - work.top);
        }
    }

    (outer_w, outer_h)
}

fn query_client_dip(hwnd: HWND, dpi: DpiScale) -> Size {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    Size::new(
        dpi.to_dip(PhysicalPx((rc.right - rc.left).max(0))).0,
        dpi.to_dip(PhysicalPx((rc.bottom - rc.top).max(0))).0,
    )
}

unsafe fn create_dpi_font(dpi: DpiScale) -> HFONT {
    let height = -((14.0 * dpi.scale_factor()).round() as i32).max(10);
    let face = to_wide_null("Yu Gothic UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_NORMAL,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        )
    }
}

unsafe fn apply_control_theme(hwnd: HWND, kind: WidgetKind, resolved: SystemTheme) {
    let theme_name = match kind {
        WidgetKind::TextInput | WidgetKind::ListView => match resolved {
            SystemTheme::Dark => Some("DarkMode_Explorer"),
            SystemTheme::Light => Some("Explorer"),
        },
        _ => None,
    };
    if let Some(name) = theme_name {
        let name_w = to_wide_null(name);
        unsafe {
            SetWindowTheme(hwnd, name_w.as_ptr(), null());
        }
    }
}

unsafe fn free_brushes(a: usize, b: usize, c: usize, d: usize) {
    for ptr in [a, b, c, d] {
        if ptr != 0 {
            unsafe {
                DeleteObject(ptr as HGDIOBJ);
            }
        }
    }
}

fn run_live_step_hook() {
    LIVE_STEP_HOOK.with(|slot| {
        let hook = slot.borrow().clone();
        if let Some(cb) = hook {
            cb();
        }
    });
}

fn push_parent_event(hwnd: HWND, event: UiEvent) {
    let parent = unsafe { GetParent(hwnd) };
    if parent.is_null() {
        return;
    }
    let bridge_ptr = unsafe { GetWindowLongPtrW(parent, GWLP_USERDATA) } as *const SharedBridge;
    if !bridge_ptr.is_null() {
        let bridge = unsafe { &*bridge_ptr };
        if let Ok(mut st) = bridge.state.lock() {
            st.events.push_back(event);
        }
    }
}

fn parent_theme_and_dpi(hwnd: HWND) -> (SystemTheme, DpiScale) {
    let parent = unsafe { GetParent(hwnd) };
    if parent.is_null() {
        return (SystemTheme::Light, DpiScale::DEFAULT);
    }
    let dpi = DpiScale::from_dpi(unsafe { GetDpiForWindow(parent) });
    let bridge_ptr = unsafe { GetWindowLongPtrW(parent, GWLP_USERDATA) } as *const SharedBridge;
    let theme = if !bridge_ptr.is_null() {
        let bridge = unsafe { &*bridge_ptr };
        bridge
            .state
            .lock()
            .map(|st| st.resolved_theme)
            .unwrap_or(SystemTheme::Light)
    } else {
        SystemTheme::Light
    };
    (theme, dpi)
}

fn find_backdrop_color(
    nodes: &HashMap<NodeId, SharedVisualNode>,
    node_id: NodeId,
    tokens: &FluentTokens,
) -> Color {
    let mut cursor = nodes.get(&node_id).and_then(|n| n.parent);
    while let Some(pid) = cursor {
        if let Some(parent) = nodes.get(&pid) {
            if parent.kind == WidgetKind::Container && parent.props.surface_fill {
                return tokens.surface;
            }
            cursor = parent.parent;
        } else {
            break;
        }
    }
    tokens.background
}

unsafe fn create_topdown_dib(hdc: HDC, width: i32, height: i32) -> Option<(HBITMAP, *mut u32)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as DWORD,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    let mut bits: *mut c_void = null_mut();
    let bmp = unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    if bmp.is_null() || bits.is_null() {
        if !bmp.is_null() {
            unsafe { DeleteObject(bmp as HGDIOBJ) };
        }
        None
    } else {
        Some((bmp, bits.cast::<u32>()))
    }
}

fn blit_bgra_rect(
    dst: &mut [u32],
    dst_w: usize,
    dst_h: usize,
    src: &[u32],
    src_rect: PhysicalRect,
) {
    if src_rect.width <= 0 || src_rect.height <= 0 {
        return;
    }
    let sw = src_rect.width as usize;
    let sh = src_rect.height as usize;
    for sy in 0..sh {
        let dy = src_rect.y + sy as i32;
        if dy < 0 || dy >= dst_h as i32 {
            continue;
        }
        let dx_start = src_rect.x.max(0) as usize;
        let dx_end = (src_rect.x + src_rect.width).min(dst_w as i32);
        if dx_end <= dx_start as i32 {
            continue;
        }
        let sx_start = (dx_start as i32 - src_rect.x) as usize;
        let count = dx_end as usize - dx_start;
        let dst_idx = (dy as usize) * dst_w + dx_start;
        let src_idx = sy * sw + sx_start;
        dst[dst_idx..dst_idx + count].copy_from_slice(&src[src_idx..src_idx + count]);
    }
}

unsafe fn paint_main_window(hwnd: HWND, bridge: &SharedBridge) {
    let mut ps: PAINTSTRUCT = unsafe { zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut client: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut client) };
    let cw = (client.right - client.left).max(1);
    let ch = (client.bottom - client.top).max(1);

    let (tokens, dpi, font_handle, surfaces) = {
        let Ok(st) = bridge.state.lock() else {
            unsafe { EndPaint(hwnd, &ps) };
            return;
        };
        let tokens = FluentTokens::for_theme(st.resolved_theme);
        let dpi = DpiScale::from_dpi(st.dpi);
        let mut items = Vec::new();
        for &id in &st.draw_order {
            if let Some(node) = st.nodes.get(&id) {
                let is_surface_card = node.kind == WidgetKind::Container && node.props.surface_fill;
                let is_pill_badge = node.kind == WidgetKind::Label && node.props.surface_fill;
                if (is_surface_card || is_pill_badge)
                    && node.physical_rect.width > 0
                    && node.physical_rect.height > 0
                {
                    let backdrop = find_backdrop_color(&st.nodes, id, &tokens);
                    items.push((id, node.clone(), backdrop));
                }
            }
        }
        (tokens, dpi, st.ui_font_handle, items)
    };

    let Some((bmp, bits_ptr)) = (unsafe { create_topdown_dib(hdc, cw, ch) }) else {
        unsafe { EndPaint(hwnd, &ps) };
        return;
    };

    let w_usize = cw as usize;
    let h_usize = ch as usize;
    let total_pixels = w_usize * h_usize;
    let mem_dc = unsafe { CreateCompatibleDC(hdc) };
    let prev_bmp = unsafe { SelectObject(mem_dc, bmp as HGDIOBJ) };
    let prev_font = if font_handle != 0 {
        unsafe { SelectObject(mem_dc, font_handle as HGDIOBJ) }
    } else {
        null_mut()
    };

    let mut frame_buf = vec![tokens.background.to_bgra_u32(); total_pixels];
    let mut badge_texts: Vec<(PhysicalRect, String, Color)> = Vec::new();

    for (_id, node, backdrop) in &surfaces {
        let rw = node.physical_rect.width as usize;
        let rh = node.physical_rect.height as usize;
        let radius_px = node
            .props
            .corner_style
            .resolve_radius_px(rw as f32, rh as f32, dpi);
        let (fill, border_color, border_w_dip, text_color) = if node.kind == WidgetKind::Container {
            (tokens.surface, tokens.border, 1.0, tokens.text_primary)
        } else if node.props.variant == VisualVariant::Standard {
            (
                tokens.surface_hover,
                tokens.border,
                1.0,
                tokens.text_primary,
            )
        } else {
            let p = tokens.resolve_palette(node.props.variant, ControlState::Normal);
            (p.fill, p.border, p.border_width_dip, p.text)
        };
        let mut local_buf = vec![0u32; rw * rh];
        rasterize_rounded_shape(
            &RoundedShapeSpec {
                width: rw,
                height: rh,
                backdrop: *backdrop,
                fill,
                border_color,
                corner_radius_px: radius_px,
                border_width_px: border_w_dip * dpi.scale_factor(),
                is_circle: node.props.corner_style == CornerStyle::Circle,
                focus_ring: None,
            },
            &mut local_buf,
        );
        blit_bgra_rect(
            &mut frame_buf,
            w_usize,
            h_usize,
            &local_buf,
            node.physical_rect,
        );

        if node.kind == WidgetKind::Label && !node.props.text.is_empty() {
            badge_texts.push((node.physical_rect, node.props.text.clone(), text_color));
        }
    }

    unsafe {
        std::ptr::copy_nonoverlapping(frame_buf.as_ptr(), bits_ptr, total_pixels);
        SetBkMode(mem_dc, TRANSPARENT);
        for (rect, text, color) in badge_texts {
            SetTextColor(mem_dc, color.to_colorref());
            let mut rc = RECT {
                left: rect.x,
                top: rect.y,
                right: rect.x + rect.width,
                bottom: rect.y + rect.height,
            };
            let wide = to_wide_null(&text);
            DrawTextW(
                mem_dc,
                wide.as_ptr(),
                -1,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
        BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
        if !prev_font.is_null() {
            SelectObject(mem_dc, prev_font);
        }
        SelectObject(mem_dc, prev_bmp);
        DeleteDC(mem_dc);
        DeleteObject(bmp as HGDIOBJ);
        EndPaint(hwnd, &ps);
    }
}

unsafe fn paint_owner_draw_button(dis: &DRAWITEMSTRUCT, bridge: &SharedBridge) {
    let w = (dis.rcItem.right - dis.rcItem.left).max(1);
    let h = (dis.rcItem.bottom - dis.rcItem.top).max(1);
    let node_id = NodeId(dis.CtlID as u64);

    let (props, hovered, backdrop, tokens, dpi, font_handle) = {
        let Ok(st) = bridge.state.lock() else {
            return;
        };
        let Some(node) = st.nodes.get(&node_id) else {
            return;
        };
        let tokens = FluentTokens::for_theme(st.resolved_theme);
        let dpi = DpiScale::from_dpi(st.dpi);
        let backdrop = find_backdrop_color(&st.nodes, node_id, &tokens);
        (
            node.props.clone(),
            node.hovered,
            backdrop,
            tokens,
            dpi,
            st.ui_font_handle,
        )
    };

    let state = if props.disabled || (dis.itemState & ODS_DISABLED) != 0 {
        ControlState::Disabled
    } else if (dis.itemState & ODS_SELECTED) != 0 {
        ControlState::Pressed
    } else if hovered {
        ControlState::Hovered
    } else {
        ControlState::Normal
    };

    let palette = tokens.resolve_palette(props.variant, state);
    let radius_px = props
        .corner_style
        .resolve_radius_px(w as f32, h as f32, dpi);
    let focus_ring = if (dis.itemState & ODS_FOCUS) != 0 && !props.disabled {
        Some(tokens.focus_ring)
    } else {
        None
    };

    let w_usize = w as usize;
    let h_usize = h as usize;
    let total_pixels = w_usize * h_usize;
    let mut pixel_buf = vec![0u32; total_pixels];
    rasterize_rounded_shape(
        &RoundedShapeSpec {
            width: w_usize,
            height: h_usize,
            backdrop,
            fill: palette.fill,
            border_color: palette.border,
            corner_radius_px: radius_px,
            border_width_px: palette.border_width_dip * dpi.scale_factor(),
            is_circle: props.corner_style == CornerStyle::Circle,
            focus_ring,
        },
        &mut pixel_buf,
    );

    let Some((bmp, bits_ptr)) = (unsafe { create_topdown_dib(dis.hDC, w, h) }) else {
        return;
    };

    unsafe {
        std::ptr::copy_nonoverlapping(pixel_buf.as_ptr(), bits_ptr, total_pixels);
        let mem_dc = CreateCompatibleDC(dis.hDC);
        let prev_bmp = SelectObject(mem_dc, bmp as HGDIOBJ);
        let prev_font = if font_handle != 0 {
            SelectObject(mem_dc, font_handle as HGDIOBJ)
        } else {
            null_mut()
        };

        SetBkMode(mem_dc, TRANSPARENT);
        SetTextColor(mem_dc, palette.text.to_colorref());
        let mut text_rc = RECT {
            left: 4,
            top: 0,
            right: (w - 4).max(4),
            bottom: h,
        };
        let wide = to_wide_null(&props.text);
        DrawTextW(
            mem_dc,
            wide.as_ptr(),
            -1,
            &mut text_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );

        BitBlt(
            dis.hDC,
            dis.rcItem.left,
            dis.rcItem.top,
            w,
            h,
            mem_dc,
            0,
            0,
            SRCCOPY,
        );

        if !prev_font.is_null() {
            SelectObject(mem_dc, prev_font);
        }
        SelectObject(mem_dc, prev_bmp);
        DeleteDC(mem_dc);
        DeleteObject(bmp as HGDIOBJ);
    }
}

unsafe extern "system" fn button_subclass_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let data_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ButtonSubclassData;
    if data_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let data = unsafe { &*data_ptr };
    let orig_proc = data.orig_proc;

    match msg {
        WM_SETCURSOR => {
            let enabled = data
                .bridge
                .state
                .lock()
                .ok()
                .and_then(|st| st.nodes.get(&data.node_id).map(|n| !n.props.disabled))
                .unwrap_or(true);
            if enabled {
                unsafe { SetCursor(LoadCursorW(null_mut(), IDC_HAND)) };
                return 1;
            }
        }
        WM_MOUSEMOVE => {
            let became_hovered = data
                .bridge
                .state
                .lock()
                .ok()
                .and_then(|mut st| {
                    st.nodes.get_mut(&data.node_id).map(|node| {
                        if !node.hovered {
                            node.hovered = true;
                            true
                        } else {
                            false
                        }
                    })
                })
                .unwrap_or(false);
            if became_hovered {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as DWORD,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut tme);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        }
        WM_MOUSELEAVE => {
            let left_hover = data
                .bridge
                .state
                .lock()
                .ok()
                .and_then(|mut st| {
                    st.nodes.get_mut(&data.node_id).map(|node| {
                        if node.hovered {
                            node.hovered = false;
                            true
                        } else {
                            false
                        }
                    })
                })
                .unwrap_or(false);
            if left_hover {
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
        }
        WM_NCDESTROY => {
            let res = if orig_proc.is_some() {
                unsafe { CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam) }
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(data_ptr));
            }
            return res;
        }
        _ => {}
    }

    if orig_proc.is_some() {
        unsafe { CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

unsafe extern "system" fn splitter_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let st_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SplitterHwndState;

    match msg {
        WM_SETCURSOR => {
            let enabled = unsafe { IsWindowEnabled(hwnd) } != 0;
            let vertical_bar = if !st_ptr.is_null() {
                unsafe { (*st_ptr).vertical_bar }
            } else {
                true
            };
            let cursor_id = if !enabled {
                IDC_ARROW
            } else if vertical_bar {
                IDC_SIZEWE
            } else {
                IDC_SIZENS
            };
            unsafe {
                SetCursor(LoadCursorW(null_mut(), cursor_id));
            }
            1
        }
        WM_LBUTTONDOWN => {
            if st_ptr.is_null() || unsafe { IsWindowEnabled(hwnd) } == 0 {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                SetCapture(hwnd);
                GetCursorPos(&mut pt);
                (*st_ptr).dragging = true;
                (*st_ptr).last_screen_pos = if (*st_ptr).vertical_bar { pt.x } else { pt.y };
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            if st_ptr.is_null() {
                return 0;
            }
            unsafe {
                if !(*st_ptr).hovered {
                    (*st_ptr).hovered = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as DWORD,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    InvalidateRect(hwnd, null(), 0);
                }

                if (*st_ptr).dragging {
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    let cur = if (*st_ptr).vertical_bar { pt.x } else { pt.y };
                    let delta_px = cur - (*st_ptr).last_screen_pos;
                    if delta_px != 0 {
                        (*st_ptr).last_screen_pos = cur;
                        let (_, dpi) = parent_theme_and_dpi(hwnd);
                        let delta_dip = delta_px as f32 / dpi.scale_factor();
                        let target = (*st_ptr).node_id;
                        push_parent_event(hwnd, UiEvent::SplitterDragged { target, delta_dip });
                        run_live_step_hook();
                    }
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if !st_ptr.is_null() && unsafe { (*st_ptr).dragging } {
                let target = unsafe {
                    (*st_ptr).dragging = false;
                    ReleaseCapture();
                    InvalidateRect(hwnd, null(), 0);
                    (*st_ptr).node_id
                };
                push_parent_event(hwnd, UiEvent::SplitterDragEnded { target });
                run_live_step_hook();
            }
            0
        }
        WM_CAPTURECHANGED => {
            if !st_ptr.is_null() && (lparam as HWND) != hwnd && unsafe { (*st_ptr).dragging } {
                let target = unsafe {
                    (*st_ptr).dragging = false;
                    InvalidateRect(hwnd, null(), 0);
                    (*st_ptr).node_id
                };
                push_parent_event(hwnd, UiEvent::SplitterDragEnded { target });
                run_live_step_hook();
            }
            0
        }
        WM_MOUSELEAVE => {
            if !st_ptr.is_null() && unsafe { (*st_ptr).hovered } {
                unsafe {
                    (*st_ptr).hovered = false;
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe {
                GetClientRect(hwnd, &mut rc);
            }
            let (theme, dpi) = parent_theme_and_dpi(hwnd);
            let tokens = FluentTokens::for_theme(theme);
            let bg_brush = unsafe { CreateSolidBrush(tokens.background.to_colorref()) };
            if !bg_brush.is_null() {
                unsafe {
                    FillRect(hdc, &rc, bg_brush);
                    DeleteObject(bg_brush as HGDIOBJ);
                }
            }

            let (vertical_bar, dragging, hovered) = if !st_ptr.is_null() {
                unsafe {
                    (
                        (*st_ptr).vertical_bar,
                        (*st_ptr).dragging,
                        (*st_ptr).hovered,
                    )
                }
            } else {
                (true, false, false)
            };

            let grip_color = if dragging {
                tokens.accent.to_colorref()
            } else if hovered {
                match theme {
                    SystemTheme::Light => Color::rgb(138, 138, 138).to_colorref(),
                    SystemTheme::Dark => Color::rgb(112, 112, 112).to_colorref(),
                }
            } else {
                match theme {
                    SystemTheme::Light => Color::rgb(212, 212, 212).to_colorref(),
                    SystemTheme::Dark => Color::rgb(64, 64, 64).to_colorref(),
                }
            };

            let thickness = if dragging || hovered {
                ((3.0 * dpi.scale_factor()).round() as i32).max(3)
            } else {
                ((2.0 * dpi.scale_factor()).round() as i32).max(2)
            };

            let grip_rc = if vertical_bar {
                let w = (rc.right - rc.left).max(0);
                let cx = rc.left + w / 2;
                let left = (cx - thickness / 2).max(rc.left);
                let right = (left + thickness).min(rc.right);
                RECT {
                    left,
                    top: rc.top,
                    right,
                    bottom: rc.bottom,
                }
            } else {
                let h = (rc.bottom - rc.top).max(0);
                let cy = rc.top + h / 2;
                let top = (cy - thickness / 2).max(rc.top);
                let bottom = (top + thickness).min(rc.bottom);
                RECT {
                    left: rc.left,
                    top,
                    right: rc.right,
                    bottom,
                }
            };

            let grip_brush = unsafe { CreateSolidBrush(grip_color) };
            if !grip_brush.is_null() {
                unsafe {
                    FillRect(hdc, &grip_rc, grip_brush);
                    DeleteObject(grip_brush as HGDIOBJ);
                }
            }

            unsafe {
                EndPaint(hwnd, &ps);
            }
            0
        }
        WM_NCDESTROY => {
            if !st_ptr.is_null() {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(st_ptr));
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let bridge_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const SharedBridge;
    let push_event = |event: UiEvent| {
        if !bridge_ptr.is_null() {
            let bridge = unsafe { &*bridge_ptr };
            if let Ok(mut st) = bridge.state.lock() {
                st.events.push_back(event);
            }
        }
    };

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            if !bridge_ptr.is_null() {
                let bridge = unsafe { &*bridge_ptr };
                unsafe { paint_main_window(hwnd, bridge) };
                0
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_DRAWITEM => {
            if !bridge_ptr.is_null() && lparam != 0 {
                let bridge = unsafe { &*bridge_ptr };
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                unsafe { paint_owner_draw_button(dis, bridge) };
                1
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if !bridge_ptr.is_null() {
                let bridge = unsafe { &*bridge_ptr };
                let (theme, l_brush, d_brush, l_surf, d_surf, in_card) = bridge
                    .state
                    .lock()
                    .map(|st| {
                        let in_card = st
                            .hwnd_to_node
                            .get(&(lparam as usize))
                            .copied()
                            .is_some_and(|nid| {
                                let tokens = FluentTokens::for_theme(st.resolved_theme);
                                find_backdrop_color(&st.nodes, nid, &tokens) == tokens.surface
                            });
                        (
                            st.resolved_theme,
                            st.light_bg_brush,
                            st.dark_bg_brush,
                            st.light_surface_brush,
                            st.dark_surface_brush,
                            in_card,
                        )
                    })
                    .unwrap_or((SystemTheme::Light, 0, 0, 0, 0, false));
                let tokens = FluentTokens::for_theme(theme);
                let (brush, bk_color) = if in_card {
                    let b = match theme {
                        SystemTheme::Dark => d_surf as HBRUSH,
                        SystemTheme::Light => l_surf as HBRUSH,
                    };
                    (b, tokens.surface.to_colorref())
                } else {
                    let b = match theme {
                        SystemTheme::Dark => d_brush as HBRUSH,
                        SystemTheme::Light => l_brush as HBRUSH,
                    };
                    (b, tokens.background.to_colorref())
                };
                if !brush.is_null() {
                    let hdc = wparam as HDC;
                    unsafe {
                        SetTextColor(hdc, tokens.text_primary.to_colorref());
                        SetBkColor(hdc, bk_color);
                    }
                    return brush as LRESULT;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            if !bridge_ptr.is_null() {
                let bridge = unsafe { &*bridge_ptr };
                let (theme, l_surf, d_surf) = bridge
                    .state
                    .lock()
                    .map(|st| {
                        (
                            st.resolved_theme,
                            st.light_surface_brush,
                            st.dark_surface_brush,
                        )
                    })
                    .unwrap_or((SystemTheme::Light, 0, 0));
                let tokens = FluentTokens::for_theme(theme);
                let brush = match theme {
                    SystemTheme::Dark => d_surf as HBRUSH,
                    SystemTheme::Light => l_surf as HBRUSH,
                };
                if !brush.is_null() {
                    let hdc = wparam as HDC;
                    unsafe {
                        SetTextColor(hdc, tokens.text_primary.to_colorref());
                        SetBkColor(hdc, tokens.surface.to_colorref());
                    }
                    return brush as LRESULT;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_GETMINMAXINFO => {
            if !bridge_ptr.is_null() {
                let bridge = unsafe { &*bridge_ptr };
                let (min_sz, dpi_val) = bridge
                    .state
                    .lock()
                    .map(|st| (st.min_size_dip, st.dpi))
                    .unwrap_or((None, 96));
                if let Some(sz) = min_sz {
                    let dpi = DpiScale::from_dpi(dpi_val);
                    let (min_w, min_h) = compute_outer_window_size(sz.width, sz.height, dpi, true);
                    let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                    mmi.ptMinTrackSize.x = min_w;
                    mmi.ptMinTrackSize.y = min_h;
                    return 0;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_COMMAND => {
            let control_id = (wparam & 0xFFFF) as u64;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            let ctrl_hwnd = lparam as HWND;
            match code {
                BN_CLICKED => {
                    let kind_opt = if !bridge_ptr.is_null() {
                        let bridge = unsafe { &*bridge_ptr };
                        bridge
                            .state
                            .lock()
                            .ok()
                            .and_then(|st| st.nodes.get(&NodeId(control_id)).map(|n| n.kind))
                    } else {
                        None
                    };
                    if kind_opt == Some(WidgetKind::Checkbox) {
                        let check_state = unsafe { SendMessageW(ctrl_hwnd, BM_GETCHECK, 0, 0) };
                        push_event(UiEvent::CheckedChanged {
                            target: control_id,
                            checked: check_state == BST_CHECKED as isize,
                        });
                    } else {
                        push_event(UiEvent::Click { target: control_id });
                    }
                }
                EN_CHANGE => {
                    let len = unsafe { GetWindowTextLengthW(ctrl_hwnd) };
                    let mut buf = vec![0u16; (len.max(0) as usize) + 1];
                    unsafe { GetWindowTextW(ctrl_hwnd, buf.as_mut_ptr(), buf.len() as i32) };
                    let text = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
                    push_event(UiEvent::TextChanged {
                        target: control_id,
                        text,
                    });
                }
                LBN_SELCHANGE => {
                    let idx = unsafe { SendMessageW(ctrl_hwnd, LB_GETCURSEL, 0, 0) };
                    if idx >= 0 {
                        push_event(UiEvent::ListSelected {
                            target: control_id,
                            index: idx as usize,
                        });
                    }
                }
                _ => {}
            }
            0
        }
        WM_SIZE => {
            if wparam == SIZE_MINIMIZED {
                return 0;
            }
            let phys_w = (lparam & 0xFFFF) as i16 as i32;
            let phys_h = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let dpi = DpiScale::from_dpi(unsafe { GetDpiForWindow(hwnd) });
            let w = dpi.to_dip(PhysicalPx(phys_w.max(0))).0;
            let h = dpi.to_dip(PhysicalPx(phys_h.max(0))).0;
            push_event(UiEvent::WindowResized {
                width: w,
                height: h,
            });
            run_live_step_hook();
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam & 0xFFFF) as u32;
            let sug = unsafe { &*(lparam as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    sug.left,
                    sug.top,
                    sug.right - sug.left,
                    sug.bottom - sug.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            push_event(UiEvent::DpiChanged { dpi: new_dpi });
            run_live_step_hook();
            0
        }
        WM_SETTINGCHANGE => {
            let theme = detect_system_theme();
            push_event(UiEvent::SystemThemeChanged { theme });
            0
        }
        WM_HOTKEY => {
            push_event(UiEvent::HotkeyPressed { id: wparam as u32 });
            0
        }
        WM_DESTROY => {
            push_event(UiEvent::CloseRequested);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

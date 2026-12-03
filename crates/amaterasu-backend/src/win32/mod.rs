pub mod ffi;

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

use amaterasu_core::{DpiScale, HotkeySpec, Size, SystemTheme, TrayIconSpec, UiEvent, WindowSpec};
use amaterasu_ui::{NativeProps, NodeId, Patch, WidgetKind};

use crate::backend::{BackendError, PlatformBackend};
use ffi::*;

struct ControlEntry {
    hwnd: HWND,
    kind: WidgetKind,
    props: NativeProps,
}

struct SharedBridge {
    events: Mutex<VecDeque<UiEvent>>,
}

/// Native Windows backend using direct Win32/DWM/Shell FFI with zero external crate dependencies.
pub struct Win32Backend {
    hinstance: HINSTANCE,
    main_hwnd: HWND,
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
    /// Initializes Per-Monitor DPI v2 awareness and creates the top-level native window.
    pub fn new(initial: &WindowSpec) -> Result<Self, BackendError> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = to_wide_null("AmaterasuWindowClass");

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as UINT,
                style: 0,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let bridge = Arc::new(SharedBridge {
                events: Mutex::new(VecDeque::new()),
            });
            let bridge_ptr = Arc::into_raw(Arc::clone(&bridge)) as *mut c_void;

            let title = to_wide_null(&initial.title);
            let dpi_guess = DpiScale::DEFAULT;
            let phys_w = dpi_guess.to_physical(amaterasu_core::Dip(initial.width)).0;
            let phys_h = dpi_guess.to_physical(amaterasu_core::Dip(initial.height)).0;

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                phys_w,
                phys_h,
                null_mut(),
                null_mut(),
                hinstance,
                bridge_ptr,
            );
            if hwnd.is_null() {
                drop(Arc::from_raw(bridge_ptr as *const SharedBridge));
                return Err(BackendError::WindowCreationFailed(
                    "CreateWindowExW returned null".to_string(),
                ));
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, bridge_ptr as isize);
            let actual_dpi = DpiScale::from_dpi(GetDpiForWindow(hwnd));
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let mut backend = Self {
                hinstance,
                main_hwnd: hwnd,
                controls: HashMap::new(),
                hwnd_to_node: HashMap::new(),
                registered_hotkeys: Vec::new(),
                tray_installed: false,
                window_spec: initial.clone(),
                viewport: Size::new(initial.width, initial.height),
                dpi: actual_dpi,
                system_theme: SystemTheme::Light,
                bridge,
            };
            backend.apply_window_attributes(initial);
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

    fn pump_nonblocking(&self) {
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, 1) != 0 {
                if msg.message == 0x0012 {
                    // WM_QUIT
                    if let Ok(mut queue) = self.bridge.events.lock() {
                        queue.push_back(UiEvent::CloseRequested);
                    }
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn apply_window_attributes(&mut self, spec: &WindowSpec) {
        unsafe {
            let title = to_wide_null(&spec.title);
            SetWindowTextW(self.main_hwnd, title.as_ptr());

            let dark: BOOL = match spec.theme_mode.resolve(self.system_theme) {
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
            WidgetKind::Label => ("STATIC", WS_CHILD | WS_VISIBLE),
            WidgetKind::Button => ("BUTTON", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON),
            WidgetKind::TextInput => (
                "EDIT",
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL,
            ),
            WidgetKind::Checkbox => (
                "BUTTON",
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
            ),
            WidgetKind::ListView => (
                "LISTBOX",
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | WS_VSCROLL | LBS_NOTIFY,
            ),
            WidgetKind::Divider => ("STATIC", WS_CHILD | WS_VISIBLE | SS_ETCHEDHORZ),
        };

        let disabled_flag = if props.disabled { WS_DISABLED } else { 0 };
        let class_w = to_wide_null(class_name);
        let text_w = to_wide_null(&props.text);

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
            self.sync_control_props(hwnd, kind, props);
            self.hwnd_to_node.insert(hwnd as usize, id);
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

    unsafe fn sync_control_props(&self, hwnd: HWND, kind: WidgetKind, props: &NativeProps) {
        unsafe {
            EnableWindow(hwnd, if props.disabled { 0 } else { 1 });
            match kind {
                WidgetKind::Label | WidgetKind::Button | WidgetKind::TextInput => {
                    let text_w = to_wide_null(&props.text);
                    SetWindowTextW(hwnd, text_w.as_ptr());
                }
                WidgetKind::Checkbox => {
                    let text_w = to_wide_null(&props.text);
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
        for patch in patches {
            match patch {
                Patch::UpdateWindow(spec) => {
                    self.window_spec = spec.clone();
                    self.apply_window_attributes(spec);
                }
                Patch::CreateNode {
                    id, kind, props, ..
                } => {
                    self.create_control(*id, *kind, props)?;
                }
                Patch::UpdateProps { id, props } => {
                    if let Some(entry) = self.controls.get_mut(id) {
                        entry.props = props.clone();
                        unsafe {
                            self.sync_control_props(entry.hwnd, entry.kind, props);
                        }
                    }
                }
                Patch::SetLayout {
                    id, physical_rect, ..
                } => {
                    if let Some(entry) = self.controls.get(id) {
                        unsafe {
                            SetWindowPos(
                                entry.hwnd,
                                null_mut(),
                                physical_rect.x,
                                physical_rect.y,
                                physical_rect.width,
                                physical_rect.height,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
                Patch::RemoveNode { id } => {
                    if let Some(entry) = self.controls.remove(id) {
                        self.hwnd_to_node.remove(&(entry.hwnd as usize));
                        unsafe {
                            DestroyWindow(entry.hwnd);
                        }
                    }
                }
                Patch::SyncTray(tray) => {
                    self.sync_tray(tray.as_ref());
                }
                Patch::SyncHotkeys(hotkeys) => {
                    self.sync_hotkeys(hotkeys);
                }
            }
        }
        Ok(())
    }

    fn poll_events(&mut self) -> Vec<UiEvent> {
        self.pump_nonblocking();
        let mut drained = Vec::new();
        if let Ok(mut queue) = self.bridge.events.lock() {
            while let Some(ev) = queue.pop_front() {
                match &ev {
                    UiEvent::WindowResized { width, height } => {
                        self.viewport = Size::new(*width, *height);
                    }
                    UiEvent::DpiChanged { dpi } => {
                        self.dpi = DpiScale::from_dpi(*dpi);
                    }
                    UiEvent::SystemThemeChanged { theme } => {
                        self.system_theme = *theme;
                    }
                    _ => {}
                }
                drained.push(ev);
            }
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
        self.sync_tray(None);
        self.sync_hotkeys(&[]);
        unsafe {
            let ptr = GetWindowLongPtrW(self.main_hwnd, GWLP_USERDATA);
            if ptr != 0 {
                SetWindowLongPtrW(self.main_hwnd, GWLP_USERDATA, 0);
                drop(Arc::from_raw(ptr as *const SharedBridge));
            }
            DestroyWindow(self.main_hwnd);
        }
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
            if let Ok(mut queue) = bridge.events.lock() {
                queue.push_back(event);
            }
        }
    };

    match msg {
        WM_COMMAND => {
            let control_id = (wparam & 0xFFFF) as u64;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            let ctrl_hwnd = lparam as HWND;
            match code {
                BN_CLICKED => {
                    // Check if control is a checkbox via BM_GETCHECK state or treat as click/toggle.
                    let mut class_buf = [0u16; 1];
                    let _ = class_buf;
                    let check_state = unsafe { SendMessageW(ctrl_hwnd, BM_GETCHECK, 0, 0) };
                    if check_state == BST_CHECKED as isize || check_state == BST_UNCHECKED as isize
                    {
                        let style = unsafe { GetWindowLongPtrW(ctrl_hwnd, GWL_STYLE) } as DWORD;
                        if (style & 0x0F) == BS_AUTOCHECKBOX {
                            push_event(UiEvent::CheckedChanged {
                                target: control_id,
                                checked: check_state == BST_CHECKED as isize,
                            });
                        } else {
                            push_event(UiEvent::Click { target: control_id });
                        }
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
            let phys_w = (lparam & 0xFFFF) as i32;
            let phys_h = ((lparam >> 16) & 0xFFFF) as i32;
            let dpi = DpiScale::from_dpi(unsafe { GetDpiForWindow(hwnd) });
            let w = dpi.to_dip(amaterasu_core::PhysicalPx(phys_w)).0;
            let h = dpi.to_dip(amaterasu_core::PhysicalPx(phys_h)).0;
            push_event(UiEvent::WindowResized {
                width: w,
                height: h,
            });
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam & 0xFFFF) as u32;
            push_event(UiEvent::DpiChanged { dpi: new_dpi });
            0
        }
        WM_SETTINGCHANGE => {
            push_event(UiEvent::SystemThemeChanged {
                theme: SystemTheme::Dark,
            });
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

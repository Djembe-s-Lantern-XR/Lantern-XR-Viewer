//! Opt-in capture of explicitly selected application windows. No audio or file recording.
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{self as d3d, ID3D11Device, ID3D11Texture2D},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::Interface,
};

use super::Settings;
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, POINT, RECT},
    Graphics::{Dwm::*, Gdi::ClientToScreen},
    System::Threading::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
type Handle = windows_sys::Win32::Foundation::HWND;

#[derive(Clone)]
pub(in crate::app::vr_chat) struct Choice {
    pub(super) monitor: Option<Display>,
    pub hwnd: isize,
    pub process: u32,
    birth: u64,
    pub key: u64,
    pub exe: String,
    pub class: String,
    pub title: String,
    pub name: String,
}

// The legacy opaque key remains a hint, never an authorization.
fn identity(hwnd: Handle, pid: u32) -> Option<(u64, u64, String, String, String)> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let mut start = FILETIME::default();
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut n) != 0
            && GetProcessTimes(
                process,
                &mut start,
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut FILETIME::default(),
            ) != 0;
        let _ = CloseHandle(process);
        let mut class = [0u16; 256];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), 256);
        if !ok || len <= 0 {
            return None;
        }
        let filename = String::from_utf16_lossy(&path[..n as usize]);
        let name = std::path::Path::new(&filename).file_stem()?.to_str()?.to_owned();
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "aurora-viewer"
                | "shellexperiencehost"
                | "startmenuexperiencehost"
                | "textinputhost"
                | "credentialuibroker"
                | "lockapp"
                | "logonui"
                | "searchhost"
                | "systemsettings"
                | "consent"
        ) {
            return None;
        }
        let key = path[..n as usize]
            .iter()
            .chain(&class[..len as usize])
            .fold(14695981039346656037u64, |v, c| (v ^ *c as u64).wrapping_mul(1099511628211));
        Some((
            key,
            ((start.dwHighDateTime as u64) << 32) | start.dwLowDateTime as u64,
            name,
            filename,
            String::from_utf16_lossy(&class[..len as usize]),
        ))
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Display {
    handle: isize,
    origin: [i32; 2],
    size: [usize; 2],
    device: [u16; 32],
}
impl Display {
    fn read(handle: isize) -> Option<Self> {
        use windows_sys::Win32::Graphics::Gdi::*;
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as _;
        // SAFETY: the extended structure starts with MONITORINFO.
        if unsafe { GetMonitorInfoW(handle as _, &mut info.monitorInfo) } == 0 {
            return None;
        }
        let r = info.monitorInfo.rcMonitor;
        Some(Self {
            handle,
            origin: [r.left, r.top],
            size: [(r.right - r.left) as usize, (r.bottom - r.top) as usize],
            device: info.szDevice,
        })
    }
    fn point(self, uv: egui::Vec2, size: [usize; 2]) -> Result<POINT, Failure> {
        if size != self.size || !(0.0..1.).contains(&uv.x) || !(0.0..1.).contains(&uv.y) {
            return Err(Failure::Bounds);
        }
        Ok(POINT {
            x: self.origin[0] + (uv.x * size[0] as f32) as i32,
            y: self.origin[1] + (uv.y * size[1] as f32) as i32,
        })
    }
}
pub(super) fn displays() -> Vec<Choice> {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe extern "system" fn add(h: HMONITOR, _: HDC, _: *mut RECT, p: isize) -> i32 {
        if let Some(m) = Display::read(h as isize) {
            let key = m.device.iter().fold(0xade0fe99u64, |a, v| a.wrapping_mul(257) ^ u64::from(*v));
            let name = String::from_utf16_lossy(&m.device).trim_end_matches('\0').to_owned();
            // SAFETY: synchronous callback receives the live list below.
            unsafe { &mut *(p as *mut Vec<Choice>) }.push(Choice {
                hwnd: 0,
                key,
                process: 0,
                birth: 0,
                exe: String::new(),
                class: String::new(),
                name,
                title: format!("{} × {}  ({}, {})", m.size[0], m.size[1], m.origin[0], m.origin[1]),
                monitor: Some(m),
            });
        }
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(add), &mut list as *mut _ as isize);
    }
    list
}

fn eligible(hwnd: Handle) -> bool {
    unsafe {
        let mut affinity = 0;
        let mut cloak = 0u32;
        IsWindowVisible(hwnd) != 0
            && hwnd != GetShellWindow()
            && hwnd != GetDesktopWindow()
            && GetAncestor(hwnd, GA_ROOT) == hwnd
            && (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) == 0
            && GetWindowDisplayAffinity(hwnd, &mut affinity) != 0
            && affinity == 0
            && DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4) >= 0
            && cloak == 0
    }
}
pub(super) fn choices() -> Vec<Choice> {
    unsafe extern "system" fn add(hwnd: Handle, param: isize) -> i32 {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0
                && pid != std::process::id()
                && eligible(hwnd)
                && let Some((key, birth, name, exe, class)) = identity(hwnd, pid)
            {
                let mut title = [0u16; 384];
                let len = GetWindowTextW(hwnd, title.as_mut_ptr(), 384);
                if len > 0 {
                    (*(param as *mut Vec<Choice>)).push(Choice {
                        monitor: None,
                        hwnd: hwnd as isize,
                        exe,
                        class,
                        process: pid,
                        birth,
                        key,
                        title: String::from_utf16_lossy(&title[..len as usize]),
                        name,
                    });
                }
            }
        }
        1
    }
    let mut list = Vec::<Choice>::new();
    unsafe {
        EnumWindows(Some(add), (&mut list as *mut Vec<Choice>) as isize);
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Failure {
    Lost,
    Focus,
    Integrity,
    Bounds,
    Border,
    Covered,
    Clip,
    Warp,
    Mouse,
    Keys,
    Busy,
}
impl Failure {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Lost => aurora_i18n::tr!("ui-xr-fail-lost"),
            Self::Focus => aurora_i18n::tr!("ui-xr-fail-focus"),
            Self::Integrity => aurora_i18n::tr!("ui-xr-fail-integrity"),
            Self::Bounds => aurora_i18n::tr!("ui-xr-fail-bounds"),
            Self::Border => aurora_i18n::tr!("ui-xr-fail-border"),
            Self::Covered => aurora_i18n::tr!("ui-xr-fail-covered"),
            Self::Clip => aurora_i18n::tr!("ui-xr-fail-clip"),
            Self::Warp => aurora_i18n::tr!("ui-xr-fail-warp"),
            Self::Mouse => aurora_i18n::tr!("ui-xr-fail-mouse"),
            Self::Keys => aurora_i18n::tr!("ui-xr-fail-keys"),
            Self::Busy => aurora_i18n::tr!("ui-xr-fail-busy"),
        }
    }
}

fn integrity(pid: u32) -> Option<u32> {
    use windows_sys::Win32::Security::*;
    // SAFETY: query only the mandatory level of the selected process. Token
    // storage is aligned for TOKEN_MANDATORY_LABEL and holds the trailing SID.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let mut token = std::ptr::null_mut();
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut token);
        CloseHandle(p);
        if ok == 0 {
            return None;
        }
        let mut data = [0usize; 64];
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            data.as_mut_ptr().cast(),
            size_of_val(&data) as _,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let sid = (*data.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        if IsValidSid(sid) == 0 {
            return None;
        }
        let n = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, n.into()))
    }
}

// Native popup menus live in a separate non-activating window. Only
// accept the foreground GUI thread's own menu, never a foreign overlay.
// Check the final root again after activation and pointer warping.
fn recipient(expected: isize, actual: isize, foreground: bool) -> Result<(), Failure> {
    if !foreground {
        Err(Failure::Focus)
    } else if expected == 0 || actual != expected {
        Err(Failure::Covered)
    } else {
        Ok(())
    }
}

#[test]
fn vr_1061_occlusion_rejects_overlapping_window_and_lost_focus() {
    assert!(recipient(111, 111, true).is_ok());
    assert!(matches!(recipient(111, 222, true), Err(Failure::Covered)));
    assert!(matches!(recipient(111, 0, true), Err(Failure::Covered)));
    assert!(matches!(recipient(111, 111, false), Err(Failure::Focus)));
}

fn desktop_root(pt: POINT) -> Handle {
    // SAFETY: read-only hit tests with live local buffers. Handles are
    // checked again against process birth, integrity and focus before input.
    unsafe {
        let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        let mut class = [0u16; 16];
        let len = GetClassNameW(root, class.as_mut_ptr(), 16);
        if len != 6 || !class[..6].iter().copied().eq("#32768".encode_utf16()) {
            return root;
        }
        let front = GetForegroundWindow();
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        if !front.is_null()
            && GetWindowThreadProcessId(root, std::ptr::null_mut()) == GetWindowThreadProcessId(front, std::ptr::null_mut())
            && GetGUIThreadInfo(0, &mut info) != 0
            && !info.hwndMenuOwner.is_null()
            && GetAncestor(info.hwndMenuOwner, GA_ROOT) == front
        {
            front
        } else {
            std::ptr::null_mut()
        }
    }
}

impl Choice {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as Handle)
    }
    pub(super) fn at(&self, uv: egui::Vec2, size: [usize; 2]) -> Result<Self, Failure> {
        let Some(m) = self.monitor else { return Ok(self.clone()) };
        if !self.ready() {
            return Err(Failure::Lost);
        }
        let pt = m.point(uv, size)?;
        // Bind the content click to the exact top-level window under this
        // physical point. Recheck after activation and again before send.
        unsafe {
            let root = desktop_root(pt);
            let mut process = 0;
            GetWindowThreadProcessId(root, &mut process);
            if root.is_null() || process == std::process::id() || process == 0 || IsWindowEnabled(root) == 0 {
                return Err(Failure::Covered);
            }
            let (key, birth, name, exe, class) = identity(root, process).ok_or(Failure::Covered)?;
            Ok(Self {
                monitor: Some(m),
                hwnd: root as isize,
                exe,
                class,
                key,
                birth,
                process,
                name,
                title: String::new(),
            })
        }
    }
    pub(super) fn cursor(&self, size: [usize; 2]) -> Option<egui::Vec2> {
        if !self.foreground() {
            return None;
        }
        unsafe {
            let mut p = POINT::default();
            if GetCursorPos(&mut p) == 0 {
                return None;
            }
            let [x, y] = if let Some(m) = self.monitor {
                m.origin
            } else {
                let mut r = RECT::default();
                if DwmGetWindowAttribute(
                    self.hwnd as Handle,
                    DWMWA_EXTENDED_FRAME_BOUNDS as _,
                    (&mut r as *mut RECT).cast(),
                    size_of::<RECT>() as _,
                ) < 0
                {
                    return None;
                }
                [r.left, r.top]
            };
            Some(egui::vec2((p.x - x) as f32 / size[0] as f32, (p.y - y) as f32 / size[1] as f32))
        }
    }
    pub(super) fn compatible(&self) -> Option<bool> {
        Some(integrity(self.process)? <= integrity(std::process::id())?)
    }
    pub fn alive(&self) -> bool {
        if let Some(m) = self.monitor {
            if Display::read(m.handle) != Some(m) {
                return false;
            }
            if self.hwnd == 0 {
                return true;
            }
        }
        let h = self.hwnd as Handle;
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
        }
        self.process == pid && identity(h, pid).is_some_and(|(k, b, ..)| k == self.key && b == self.birth)
    }
    // This reason is for display only. An unknown desktop is never proof of
    // cloaking or evidence that a window is safe to capture.
    pub(super) fn blocked(&self) -> Option<super::status::Status> {
        use super::status::Status;
        if !self.alive() {
            return Some(Status::Missing);
        }
        let h = self.hwnd as Handle;
        // SAFETY: a checked top level window, no data read from its contents.
        unsafe {
            let mut flags = 0;
            if GetWindowDisplayAffinity(h, &mut flags) != 0 && flags != 0 {
                return Some(Status::Restricted);
            }
            if IsIconic(h) != 0 {
                return Some(Status::Minimized);
            }
            let mut cloak = 0u32;
            if DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4) >= 0 && cloak != 0 {
                use windows::Win32::{
                    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
                    UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager},
                };
                // Winit may already own a single-threaded COM apartment.
                let manager: windows::core::Result<IVirtualDesktopManager> =
                    CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER);
                let here = manager.and_then(|m| m.IsWindowOnCurrentVirtualDesktop(HWND(h)));
                return Some(if here.is_ok_and(|b| !b.as_bool()) {
                    Status::Desktop
                } else {
                    Status::Hidden
                });
            }
            if IsWindowVisible(h) == 0 {
                return Some(Status::Hidden);
            }
        }
        if !eligible(h) {
            return Some(Status::Missing);
        }
        None
    }
    pub fn ready(&self) -> bool {
        if self.monitor.is_some() && self.hwnd == 0 {
            return self.alive();
        }
        self.alive() && eligible(self.hwnd as Handle) && unsafe { IsIconic(self.hwnd as Handle) == 0 }
    }
    pub fn foreground(&self) -> bool {
        front() == self.hwnd && self.ready()
    }
    pub(super) fn preflight(&self) -> Result<(), Failure> {
        if !self.ready() {
            return Err(Failure::Lost);
        }
        let own = integrity(std::process::id());
        let target = integrity(self.process);
        log::info!(
            "XR Apps: preflight integrity={own:?}/{target:?} foreground={}",
            front() == self.hwnd
        );
        if own.zip(target).is_none_or(|(a, b)| b > a) {
            return Err(Failure::Integrity);
        }
        Ok(())
    }
    pub(super) fn client(&self, size: [usize; 2]) -> Option<egui::Rect> {
        let h = self.hwnd as Handle;
        // SAFETY: read-only desktop rectangles in the calling thread's
        // per-monitor DPI context. Match the coordinate model of point().
        unsafe {
            let mut frame = RECT::default();
            let mut raw = RECT::default();
            let mut client = RECT::default();
            let mut o = POINT::default();
            if GetWindowRect(h, &mut raw) == 0 || GetClientRect(h, &mut client) == 0 || ClientToScreen(h, &mut o) == 0 {
                return None;
            }
            let diff = |r: RECT| (r.right - r.left - size[0] as i32).abs() + (r.bottom - r.top - size[1] as i32).abs();
            if DwmGetWindowAttribute(
                h,
                DWMWA_EXTENDED_FRAME_BOUNDS as _,
                (&mut frame as *mut RECT).cast(),
                size_of::<RECT>() as _,
            ) < 0
                || diff(raw) < diff(frame)
            {
                frame = raw
            }
            if diff(frame) > 3 {
                return None;
            }
            let dims = egui::vec2(size[0] as f32, size[1] as f32);
            Some(egui::Rect::from_min_size(
                egui::pos2((o.x - frame.left) as f32 / dims.x, (o.y - frame.top) as f32 / dims.y),
                egui::vec2(client.right as f32, client.bottom as f32) / dims,
            ))
        }
    }
    pub fn activate(&self) -> bool {
        self.ready() && activate(self.hwnd) && self.foreground()
    }

    // WGC includes the visible frame. Compare both rectangles with the current
    // frame. Reject a size transition instead of mapping a stale click.
    fn point(&self, uv: egui::Vec2, size: [usize; 2], diag: bool) -> Result<POINT, Failure> {
        if let Some(m) = self.monitor {
            let p = m.point(uv, size)?;
            if desktop_root(p) != self.hwnd as Handle {
                return Err(Failure::Covered);
            }
            return Ok(p);
        }
        let h = self.hwnd as Handle;
        unsafe {
            let mut ext = RECT::default();
            let mut raw = RECT::default();
            let mut client = RECT::default();
            let mut origin = POINT::default();
            if GetWindowRect(h, &mut raw) == 0 || GetClientRect(h, &mut client) == 0 || ClientToScreen(h, &mut origin) == 0 {
                return Err(Failure::Bounds);
            }
            if DwmGetWindowAttribute(
                h,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut ext as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            ) < 0
            {
                ext = raw;
            }
            let diff = |r: &RECT| (r.right - r.left - size[0] as i32).abs() + (r.bottom - r.top - size[1] as i32).abs();
            let rect = if diff(&ext) <= diff(&raw) { ext } else { raw };
            if diag {
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as _,
                    ..Default::default()
                };
                GetGUIThreadInfo(0, &mut info);
                let mine = integrity(std::process::id());
                let theirs = integrity(self.process);
                log::info!(
                    "XR Apps: integrity={mine:?}/{theirs:?} root_focus={} owned={} popup={} enabled={} visible_uncloaked={}",
                    info.hwndFocus == h,
                    !GetWindow(h, GW_OWNER).is_null(),
                    GetLastActivePopup(h) != h,
                    IsWindowEnabled(h) != 0,
                    eligible(h)
                );
                if mine.zip(theirs).is_some_and(|(a, b)| b > a) {
                    return Err(Failure::Integrity);
                }
                log::info!(
                    "XR Apps: foreground={} child_focus={} dpi={} capture={size:?} bounds={}x{} client={}x{} offset={},{}",
                    GetForegroundWindow() == h,
                    IsChild(h, info.hwndFocus) != 0,
                    GetDpiForWindow(h),
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    client.right,
                    client.bottom,
                    origin.x - rect.left,
                    origin.y - rect.top
                );
            }
            if diff(&rect) > 3 || !uv.is_finite() || uv.min_elem() < 0. || uv.max_elem() >= 1. {
                return Err(Failure::Bounds);
            }
            let pt = POINT {
                x: rect.left + (uv.x * (rect.right - rect.left) as f32) as i32,
                y: rect.top + (uv.y * (rect.bottom - rect.top) as f32) as i32,
            };
            let target = WindowFromPoint(pt);
            if diag {
                log::info!("XR Apps: hit_root={} hit_child={}", target == h, IsChild(h, target) != 0);
            }
            if !(0..client.right).contains(&(pt.x - origin.x)) || !(0..client.bottom).contains(&(pt.y - origin.y)) {
                return Err(Failure::Border);
            }
            if GetAncestor(target, GA_ROOT) != h || IsWindowEnabled(h) == 0 {
                return Err(Failure::Covered);
            }
            Ok(pt)
        }
    }
    pub(super) fn aim(&self, uv: egui::Vec2, size: [usize; 2], diag: bool) -> bool {
        self.verify(uv, size, diag).is_ok()
    }
    pub(super) fn verify(&self, uv: egui::Vec2, size: [usize; 2], diag: bool) -> Result<(), Failure> {
        if !self.ready() {
            return Err(Failure::Lost);
        }
        if front() != self.hwnd {
            return Err(Failure::Focus);
        }
        let pt = self.point(uv, size, diag)?;
        // A driver, different input desktop, clipped cursor or concurrent
        // physical mouse movement can invalidate even a successful warp.
        unsafe {
            let mut clip = RECT::default();
            if GetClipCursor(&mut clip) != 0 && (!(clip.left..clip.right).contains(&pt.x) || !(clip.top..clip.bottom).contains(&pt.y)) {
                return Err(Failure::Clip);
            }
            let mut actual = POINT::default();
            if SetCursorPos(pt.x, pt.y) == 0 || GetCursorPos(&mut actual) == 0 || actual.x != pt.x || actual.y != pt.y {
                return Err(Failure::Warp);
            }
            if !self.foreground() {
                return Err(Failure::Focus);
            }
            let root = if self.monitor.is_some() {
                desktop_root(actual)
            } else {
                GetAncestor(WindowFromPoint(actual), GA_ROOT)
            };
            recipient(self.hwnd, root as isize, self.foreground())
        }
    }
    pub fn key(&self, event: &egui::Event) -> bool {
        if !self.foreground() {
            return false;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(0, &mut info) == 0 || GetAncestor(info.hwndFocus, GA_ROOT) != self.hwnd as Handle } {
            return false;
        }
        let mut batch = Vec::new();
        let mut pair = |vk, scan, flags| {
            for up in [0, KEYEVENTF_KEYUP] {
                batch.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: scan,
                            dwFlags: flags | up,
                            ..Default::default()
                        },
                    },
                });
            }
        };
        match event {
            egui::Event::Text(text) => {
                for unit in text.encode_utf16() {
                    pair(0, unit, KEYEVENTF_UNICODE)
                }
            }
            egui::Event::Key { key, pressed: true, .. } => {
                use egui::Key::*;
                let vk = match key {
                    Enter => VK_RETURN,
                    Backspace => VK_BACK,
                    Tab => VK_TAB,
                    Delete => VK_DELETE,
                    ArrowLeft => VK_LEFT,
                    ArrowRight => VK_RIGHT,
                    ArrowUp => VK_UP,
                    ArrowDown => VK_DOWN,
                    Space => VK_SPACE,
                    _ => return true,
                };
                pair(vk, 0, 0);
            }
            _ => return true,
        }
        self.foreground() && unsafe { SendInput(batch.len() as _, batch.as_ptr(), size_of::<INPUT>() as _) == batch.len() as u32 }
    }
}
/// Run only on the window's event thread, for an explicit activation.
pub fn keyboard_here(hwnd: isize) -> bool {
    // SAFETY: querying our own message queue returns a borrowed handle.
    hwnd != 0 && front() == hwnd && unsafe { GetFocus() as isize == hwnd }
}
pub fn focus_viewer(hwnd: isize) -> bool {
    // SAFETY: the caller obtained the viewer HWND from the live winit window.
    // Never attach input queues or pass a key to someone else's process.
    unsafe {
        let h = hwnd as Handle;
        if hwnd == 0 || GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId() {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        if !activate(hwnd) {
            return false;
        }
        if GetFocus() != h {
            SetFocus(h);
        }
    }
    keyboard_here(hwnd)
}
pub fn front() -> isize {
    unsafe { GetForegroundWindow() as isize }
}
pub fn activate(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    if front() == hwnd {
        return true;
    }
    // Windows can accept a handoff before the target queue has processed
    // activation. Request a bounded, no-op round trip on that queue only
    // for an accepted change. Never post a deferred click or attach queues.
    // SAFETY: WM_NULL carries no pointers or data. Only the UI/return
    // thread enters this path, never the OpenXR render or capture worker.
    unsafe {
        let h = hwnd as Handle;
        let started = Instant::now();
        if SetForegroundWindow(h) != 0 && front() != hwnd && GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId() {
            SendMessageTimeoutW(
                h,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                5,
                std::ptr::null_mut(),
            );
            // Some window loops reply before the OS publishes the new
            // foreground handle. Only wait on an actual ownership change.
            while front() != hwnd && started.elapsed() < Duration::from_millis(12) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    front() == hwnd
}
pub fn mouse(down: Option<bool>, wheel: i32) -> bool {
    let flags = match down {
        Some(true) => MOUSEEVENTF_LEFTDOWN,
        Some(false) => MOUSEEVENTF_LEFTUP,
        None => MOUSEEVENTF_WHEEL,
    };
    let item = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: wheel as _,
                ..Default::default()
            },
        },
    };
    unsafe { SendInput(1, &item, size_of::<INPUT>() as _) == 1 }
}
// Only after verifying the current foreground recipient and client pixel.
// Submit the pair in one call so a menu never inherits a pending release.
pub(super) fn context_click() -> bool {
    if unsafe { GetAsyncKeyState(VK_RBUTTON as _) } < 0 {
        return false;
    }
    let input = [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP].map(|flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
    unsafe { SendInput(2, input.as_ptr(), size_of::<INPUT>() as _) == 2 }
}
pub fn left_held() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON as _) < 0 }
}
// A foreground handoff can outlive headset focus. Limit the recovery
// hotkey to the lifetime of this specific desktop owner, even if XR stops
// producing input frames. No system-wide keyboard hook.
pub(super) static EMERGENCY: AtomicBool = AtomicBool::new(false);
// WM_SETHOTKEY asks Windows itself to activate the viewer on the user's
// chord. A worker calling SetForegroundWindow can be denied foreground
// rights even when the chord was received. Do not replace a window binding.
struct WindowKey(isize);
impl WindowKey {
    // WM_SETHOTKEY uses HOTKEYF_CONTROL | HOTKEYF_ALT in the high byte.
    const CHORD: usize = VK_F10 as usize | ((2 | 4) << 8);
    fn bind(home: isize) -> Option<Self> {
        // SAFETY: this is the viewer's own HWND on its UI thread. Both
        // messages take scalar values and never carry addresses.
        unsafe {
            let h = home as Handle;
            if home == 0
                || GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId()
                || SendMessageW(h, WM_GETHOTKEY, 0, 0) != 0
            {
                return None;
            }
            match SendMessageW(h, WM_SETHOTKEY, Self::CHORD, 0) {
                1 => Some(Self(home)),
                2 => {
                    SendMessageW(h, WM_SETHOTKEY, 0, 0);
                    None
                }
                _ => None,
            }
        }
    }
}
impl Drop for WindowKey {
    fn drop(&mut self) {
        // SAFETY: only remove the binding still owned by this viewer.
        unsafe {
            let h = self.0 as Handle;
            if GetWindowThreadProcessId(h, std::ptr::null_mut()) == GetCurrentThreadId()
                && SendMessageW(h, WM_GETHOTKEY, 0, 0) == Self::CHORD as isize
            {
                SendMessageW(h, WM_SETHOTKEY, 0, 0);
            }
        }
    }
}
pub(super) struct ReturnKey {
    window_key: Option<WindowKey>,
    cancel: Arc<AtomicBool>,
    foreground: isize,
    worker: std::thread::JoinHandle<()>,
}
impl Drop for ReturnKey {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl ReturnKey {
    pub(super) fn covers(&self, foreground: isize) -> bool {
        // Windows keeps the native activation chord on the viewer HWND
        // when a login or runtime window closes. Only the fallback worker
        // is tied to the original foreground window.
        self.window_key.is_some() || (self.foreground == foreground && !self.worker.is_finished())
    }
    pub(super) fn arm(home: isize, choice: Choice) -> Option<Self> {
        Self::for_foreground(home, choice.hwnd)
    }
    pub(super) fn for_foreground(home: isize, foreground: isize) -> Option<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = cancel.clone();
        let key = WindowKey::bind(home);
        let native = key.is_some();
        log::info!("XR return activation via window hotkey={native}");
        let thread = std::thread::Builder::new()
            .name("xr-app-return".into())
            .spawn(move || unsafe {
                let null = std::ptr::null_mut();
                let register = || RegisterHotKey(null, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_F10 as u32) != 0;
                if !native && !register() && {
                    std::thread::sleep(Duration::from_millis(35));
                    !register()
                } {
                    log::warn!("XR Apps: return shortcut unavailable; use the taskbar");
                    return;
                }
                let rescue = RegisterHotKey(null, 2, MOD_SHIFT | MOD_NOREPEAT, VK_F8 as u32) != 0;
                let mut msg = MSG::default();
                while !worker.load(Ordering::Acquire) && front() == foreground {
                    if PeekMessageW(&mut msg, null, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                        if msg.wParam == 2 && rescue {
                            EMERGENCY.store(true, Ordering::Release);
                        }
                        let mut pid = 0;
                        GetWindowThreadProcessId(home as Handle, &mut pid);
                        if pid == std::process::id() && front() == foreground && !activate(home) {
                            log::warn!("XR Apps: return shortcut refused by Windows");
                        }
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if rescue {
                    UnregisterHotKey(null, 2);
                }
                if !native {
                    UnregisterHotKey(null, 1);
                }
            })
            .ok()?;
        Some(Self {
            window_key: key,
            cancel,
            foreground,
            worker: thread,
        })
    }
}
use aurora_render::xr_share::{Bridge, CaptureDevice, Sample};

pub(super) enum Transport {
    Native(CaptureDevice),
    Staged(CaptureDevice),
}

// Keep the original CPU upload available for a process-local rollback.
fn staged_cpu_upload(value: Option<&str>) -> bool {
    matches!(value, None | Some("1"))
}

pub(super) fn transport(device: &CaptureDevice, cpu: bool) -> Option<Transport> {
    if !cpu {
        return Some(Transport::Native(device.clone()));
    }
    staged_cpu_upload(std::env::var("LANTERN_XR_CPU_UPLOAD").ok().as_deref()).then(|| Transport::Staged(device.clone()))
}

struct Shared {
    bridge: Bridge,
    texture: ID3D11Texture2D,
    mutex: windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex,
}
impl Shared {
    fn new(device: &ID3D11Device, source: &ID3D11Texture2D, gpu: &CaptureDevice) -> Result<Self, Box<dyn std::error::Error>> {
        use windows::Win32::Graphics::Dxgi::*;
        // SAFETY: the texture, adapter and context belong to this worker.
        // Import does not consume the NT handle; close it on either result.
        unsafe {
            let luid = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?.AdapterLuid;
            let mut bytes = [0u8; 8];
            bytes[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
            bytes[4..].copy_from_slice(&luid.HighPart.to_le_bytes());
            let mut desc = d3d::D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&mut desc);
            if desc.Format != Common::DXGI_FORMAT_B8G8R8A8_UNORM || desc.SampleDesc.Count != 1 || desc.ArraySize != 1 || desc.MipLevels != 1
            {
                return Err("unsupported WGC format".into());
            }
            desc.Usage = d3d::D3D11_USAGE_DEFAULT;
            desc.BindFlags = d3d::D3D11_BIND_SHADER_RESOURCE.0 as _;
            desc.CPUAccessFlags = 0;
            desc.MiscFlags = (d3d::D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | d3d::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0) as _;
            let mut tex = None;
            device.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let texture = tex.ok_or("no shared texture")?;
            let mutex = texture.cast()?;
            let handle = texture.cast::<IDXGIResource1>()?.CreateSharedHandle(
                None,
                DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                None,
            )?;
            let result = Bridge::open(gpu, handle.0 as isize, bytes, [desc.Width, desc.Height]);
            CloseHandle(handle.0);
            Ok(Self {
                bridge: result?,
                texture,
                mutex,
            })
        }
    }
    fn send(&mut self, ctx: &d3d::ID3D11DeviceContext, source: &ID3D11Texture2D) -> Result<Option<Sample>, Box<dyn std::error::Error>> {
        if !self.bridge.available() {
            return Ok(None);
        }
        // SAFETY: only S_OK grants access. WAIT_TIMEOUT and WAIT_ABANDONED
        // are positive HRESULTs so Result::is_ok alone is insufficient.
        unsafe {
            let hr = (self.mutex.vtable().AcquireSync)(self.mutex.as_raw(), 0, 50);
            if hr.0 != 0 {
                return Err(format!("DXGI acquire {}", hr.0).into());
            }
            ctx.CopyResource(&self.texture, source);
            self.mutex.ReleaseSync(1)?;
            ctx.Flush();
        }
        self.bridge.copy()
    }
}

// WGC reports QPC in 100 ns intervals. DXGI reports raw QPC ticks.
// Use source time, not poll time, so a stale pool cannot look fresh.
fn sample_time(ticks: i64, wgc: bool) -> Instant {
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut now, mut freq) = (0, 0);
    let at = Instant::now();
    // SAFETY: writable local integers for both synchronous APIs.
    if ticks <= 0 || unsafe { QueryPerformanceCounter(&mut now) == 0 || QueryPerformanceFrequency(&mut freq) == 0 } || freq <= 0 {
        return at;
    }
    let age = now as f64 / freq as f64 - ticks as f64 / if wgc { 1e7 } else { freq as f64 };
    at.checked_sub(Duration::from_secs_f64(age.clamp(0., 86400.))).unwrap_or(at)
}
pub(super) struct Frame {
    pub produced: Instant,
    pub received: u64,
    pub overwritten: u64,
    pub sync_ms: f64,
    pub transfer_ms: f64,
    pub processed: Instant,
    pub acquired: Instant,
    pub size: [usize; 2],
    pub image: Option<egui::ColorImage>,
    pub sample: Option<Sample>,
    pub skipped: u64,
    pub started: Instant,
}
type Latest = Arc<Mutex<Option<Result<Frame, String>>>>;

pub(super) struct Capture {
    pub tid: Arc<std::sync::atomic::AtomicU32>,
    pub arrival: Arc<aurora_render::xr_metrics::Histogram>,
    latest: Latest,
    pub busy: Arc<Mutex<Option<Instant>>>,
    stop: Arc<AtomicBool>,
}

impl Capture {
    pub(super) fn start(choice: Choice, settings: Settings, gpu: Option<Transport>) -> std::io::Result<Self> {
        let latest = Latest::default();
        let busy = Arc::new(Mutex::new(None));
        let timing = busy.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (choice_worker, latest_worker, stop_worker) = (choice.clone(), latest.clone(), stop.clone());
        let tid = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let thread = tid.clone();
        let arrival = Arc::new(aurora_render::xr_metrics::Histogram::default());
        let clock = arrival.clone();
        std::thread::Builder::new().name("vr-window-capture".into()).spawn(move || {
            // SAFETY: no arguments or handles escape the calling thread.
            thread.store(
                unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
                Ordering::Relaxed,
            );
            if let Err(error) = run(&clock, &choice_worker, &latest_worker, &stop_worker, settings, gpu, &timing) {
                *latest_worker.lock().unwrap() = Some(Err(error.to_string()));
            }
        })?;
        Ok(Self {
            latest,
            stop,
            busy,
            tid,
            arrival,
        })
    }

    pub(super) fn depth(&self) -> usize {
        self.latest.try_lock().map_or(1, |v| usize::from(v.is_some()))
    }
    pub(super) fn frame(&self) -> Option<Result<Frame, String>> {
        self.latest.try_lock().ok()?.take()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn run(
    clock: &aurora_render::xr_metrics::Histogram,
    choice: &Choice,
    latest: &Latest,
    stop: &AtomicBool,
    settings: Settings,
    transport: Option<Transport>,
    busy: &Mutex<Option<Instant>>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Keep one process-lifetime MTA reference. WGC has asynchronous workers:
    // tearing down the last apartment with a free-threaded pool still draining
    // crashed the two-window close test. Per-worker RoInitialize stays balanced.
    static MTA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*MTA.get_or_init(|| unsafe { windows::Win32::System::Com::CoIncrementMTAUsage().is_ok() }) {
        return Err("Windows capture apartment unavailable".into());
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    if !choice.ready() || !GraphicsCaptureSession::IsSupported()? {
        return Err("The selected window cannot be captured".into());
    }
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = unsafe {
        if let Some(m) = choice.monitor {
            interop.CreateForMonitor(windows::Win32::Graphics::Gdi::HMONITOR(m.handle as _))?
        } else {
            interop.CreateForWindow(choice.hwnd())?
        }
    };
    let (mut device, mut context) = (None, None);
    // The D3D11 device is private to this capture worker. XR still uses Vulkan.
    unsafe {
        d3d::D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            d3d::D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            d3d::D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let device: ID3D11Device = device.ok_or("No capture device")?;
    let context = context.ok_or("No capture context")?;
    let dxgi: IDXGIDevice = device.cast()?;
    let runtime: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let interval = Duration::from_secs_f64(1. / settings.hz.clamp(5, 60) as f64);
    let (mut gpu, mut uploads) = match transport {
        Some(Transport::Native(device)) => (Some(device), None),
        Some(Transport::Staged(device)) => (None, Some(aurora_render::xr_share::Uploads::new(device))),
        None => (None, None),
    };
    let mut owned: Option<ID3D11Texture2D> = None;
    let mut last_extent = [0usize; 2];
    let mut staging: Option<ID3D11Texture2D> = None;
    let mut shared = None;
    let (mut skipped, mut received, mut overwritten) = (0, 0, 0);
    let mut last_frame = Instant::now();
    // The source belongs to DXGI/WGC until the local D3D copy is queued.
    // No pool lease survives a bridge import, fence, CPU map or sleep.
    let mut transfer = |source: ID3D11Texture2D,
                        started: Instant,
                        produced: Instant,
                        drained: u64,
                        release: &mut dyn FnMut() -> windows::core::Result<()>|
     -> Result<(), Box<dyn std::error::Error>> {
        let acquired = Instant::now();
        *busy.lock().unwrap() = Some(acquired);
        clock.mark(aurora_render::xr_metrics::now_us());
        received += drained + 1;
        skipped += drained;
        let mut desc = d3d::D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        let extent = [desc.Width as usize, desc.Height as usize];
        if extent.iter().any(|d| *d == 0 || *d > 8192) {
            return Err("invalid capture size".into());
        }
        let direct = uploads.as_ref().is_some_and(|pool| pool.supports(extent));
        if last_extent != extent {
            // The first private copy can itself be the readback texture.
            // Never keep a WGC frame or DXGI lease across Map.
            if direct {
                desc.Usage = d3d::D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = d3d::D3D11_CPU_ACCESS_READ.0 as u32;
            } else {
                desc.Usage = d3d::D3D11_USAGE_DEFAULT;
                desc.BindFlags = d3d::D3D11_BIND_SHADER_RESOURCE.0 as _;
                desc.CPUAccessFlags = 0;
            }
            desc.MiscFlags = 0;
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut owned))? };
            staging = None;
            shared = None;
            last_extent = extent;
        }
        let copy = owned.as_ref().ok_or("missing D3D copy")?;
        unsafe { context.CopyResource(copy, &source) };
        drop(source);
        release()?;
        let source = copy.clone();
        let mut sample = None;
        let mut sync_ms = 0.;
        let mut image = None;
        if let Some(vk) = gpu.as_ref() {
            let result = (|| -> Result<_, Box<dyn std::error::Error>> {
                if shared.is_none() {
                    shared = Some(Shared::new(&device, &source, vk)?)
                }
                let start = Instant::now();
                let r = shared.as_mut().unwrap().send(&context, &source);
                sync_ms = start.elapsed().as_secs_f64() * 1000.;
                r
            })();
            match result {
                Ok(Some(s)) => sample = Some(s),
                Ok(None) => {
                    skipped += 1;
                    *busy.lock().unwrap() = None;
                    return Ok(());
                }
                Err(_) => {
                    log::warn!("XR capture transport unavailable, falling back to CPU");
                    shared = None;
                    gpu = None;
                }
            }
        }
        if sample.is_none() {
            let upload = if let Some(pool) = uploads.as_mut().filter(|_| direct) {
                let Some(upload) = pool.acquire(extent) else {
                    skipped += 1;
                    *busy.lock().unwrap() = None;
                    return Ok(());
                };
                Some((pool, upload))
            } else {
                None
            };
            let staging = match staging.as_ref() {
                _ if direct => &source,
                Some(staging) => staging,
                None => {
                    let mut desc = d3d::D3D11_TEXTURE2D_DESC::default();
                    unsafe { source.GetDesc(&mut desc) };
                    desc.Usage = d3d::D3D11_USAGE_STAGING;
                    desc.BindFlags = 0;
                    desc.CPUAccessFlags = d3d::D3D11_CPU_ACCESS_READ.0 as u32;
                    desc.MiscFlags = 0;
                    unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging))? };
                    staging.as_ref().ok_or("No capture readback texture")?
                }
            };
            if !direct {
                unsafe { context.CopyResource(staging, &source) };
            }
            let mut map = d3d::D3D11_MAPPED_SUBRESOURCE::default();
            unsafe { context.Map(staging, 0, d3d::D3D11_MAP_READ, 0, Some(&mut map))? };
            let width = extent[0];
            let height = extent[1];
            if map.pData.is_null() || (map.RowPitch as usize) < width * 4 {
                unsafe { context.Unmap(staging, 0) };
                return Err("Invalid desktop capture row layout".into());
            }
            // SAFETY: the mapping stays live through both synchronous paths.
            // Read only the active columns, never the driver row padding.
            let row = |y: usize| unsafe { std::slice::from_raw_parts(map.pData.cast::<u8>().add(y * map.RowPitch as usize), width * 4) };
            if let Some((pool, upload)) = upload {
                sample = pool.fill(upload, row);
            }
            if sample.is_none() {
                let mut pixels = Vec::with_capacity(width * height);
                for y in 0..height {
                    pixels.extend(row(y).as_chunks::<4>().0.iter().map(|p| egui::Color32::from_rgb(p[2], p[1], p[0])));
                }
                image = Some(egui::ColorImage::new([width, height], pixels));
            }
            unsafe { context.Unmap(staging, 0) };
        }
        let processed = Instant::now();
        let transfer_ms = (processed.duration_since(acquired).as_secs_f64() * 1000. - sync_ms).max(0.);
        let old = {
            let mut pending = latest.lock().unwrap();
            if pending.is_some() {
                overwritten += 1;
            }
            pending.replace(Ok(Frame {
                produced,
                image,
                sample,
                size: extent,
                skipped,
                started,
                received,
                overwritten,
                sync_ms,
                transfer_ms,
                processed,
                acquired,
            }))
        };
        drop(old);
        *busy.lock().unwrap() = None;
        Ok(())
    };
    if let Some(m) = choice.monitor
        && settings.duplication
    {
        use windows::Win32::Graphics::Dxgi::*;
        // Only bind the exact selected output of this D3D device. Avoid silently
        // switching to another display after hotplug or an adapter change.
        let adapter = unsafe { dxgi.GetAdapter()? };
        let mut out = None;
        for n in 0..64 {
            let Ok(output) = (unsafe { adapter.EnumOutputs(n) }) else { break };
            let d = unsafe { output.GetDesc()? };
            if d.Monitor.0 as isize == m.handle {
                if d.Rotation != Common::DXGI_MODE_ROTATION_IDENTITY {
                    return Err("use WGC for rotated displays".into());
                }
                out = Some(unsafe { output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)? });
                break;
            }
        }
        let out = out.ok_or("monitor not on adapter")?;
        while !stop.load(Ordering::Acquire) && choice.ready() {
            let start = Instant::now();
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match unsafe { out.AcquireNextFrame(16, &mut info, &mut resource) } {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(e) => return Err(e.into()),
            }
            let mut released = false;
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                if info.LastPresentTime != 0 && choice.ready() {
                    let src = resource.take().ok_or("missing duplicated frame")?.cast()?;
                    transfer(
                        src,
                        start,
                        sample_time(info.LastPresentTime, false),
                        u64::from(info.AccumulatedFrames.saturating_sub(1)),
                        &mut || {
                            released = true;
                            unsafe { out.ReleaseFrame() }
                        },
                    )?;
                }
                Ok(())
            })();
            if !released {
                unsafe { out.ReleaseFrame()? }
            }
            result?;
            std::thread::sleep(interval.saturating_sub(start.elapsed()));
        }
        return Ok(());
    }
    let mut size = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&runtime, format, 3, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan {
        Duration: (interval.as_nanos() / 100) as i64,
    });
    let closed = Arc::new(AtomicBool::new(false));
    let flag = closed.clone();
    let token = item.Closed(&windows::Foundation::TypedEventHandler::new(move |_, _| {
        flag.store(true, Ordering::Release);
        Ok(())
    }))?;
    session.StartCapture()?;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        while !stop.load(Ordering::Relaxed) {
            if closed.load(Ordering::Acquire)
                || !choice.ready()
                || choice.monitor.is_none() && unsafe { IsHungAppWindow(choice.hwnd as Handle) != 0 }
            {
                return Err("source unavailable".into());
            }
            let now = Instant::now();
            let mut latest = None;
            let mut drained = 0;
            for _ in 0..3 {
                match pool.TryGetNextFrame() {
                    Ok(new) => {
                        if let Some(old) = latest.replace(new) {
                            old.Close()?;
                            drained += 1;
                        }
                    }
                    Err(e) if e.code().is_err() => return Err(e.into()),
                    Err(_) => break,
                }
            }
            if let Some(frame) = latest {
                last_frame = now;
                let content = frame.ContentSize()?;
                if content.Width <= 0 || content.Height <= 0 || content.Width > 8192 || content.Height > 8192 {
                    return Err("invalid capture size".into());
                }
                if content != size {
                    frame.Close()?;
                    drop(frame);
                    pool.Recreate(&runtime, format, 3, content)?;
                    size = content;
                } else if choice.ready() {
                    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                    let source: ID3D11Texture2D = unsafe { access.GetInterface()? };
                    drop(access);
                    transfer(
                        source,
                        now,
                        sample_time(frame.SystemRelativeTime()?.Duration, true),
                        drained,
                        &mut || frame.Close(),
                    )?;
                }
            }
            let pause = if settings.adaptive && last_frame.elapsed() > Duration::from_millis(750) {
                Duration::from_millis(65)
            } else {
                interval
            };
            std::thread::sleep(pause.saturating_sub(now.elapsed()));
        }
        Ok(())
    })();
    let _ = item.RemoveClosed(token);
    let _ = session.Close();
    let _ = pool.Close();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beta6_staged_upload_default_and_rollback() {
        assert!(staged_cpu_upload(None));
        assert!(staged_cpu_upload(Some("1")));
        assert!(!staged_cpu_upload(Some("0")));
        assert!(!staged_cpu_upload(Some("invalid")));
    }
    #[test]
    fn vr_desktop_negative_origin_and_resize_guard() {
        let m = Display {
            handle: 0,
            origin: [-3440, -360],
            size: [3440, 1440],
            device: [0; 32],
        };
        let p = m.point(egui::vec2(0.5, 0.25), m.size).unwrap();
        assert_eq!((p.x, p.y), (-1720, 0));
        assert!(m.point(egui::vec2(0.1, 0.2), [1920, 1080]).is_err());
        assert!(m.point(egui::Vec2::ONE, m.size).is_err());
        assert!(m.point(egui::vec2(f32::NAN, 0.), m.size).is_err());
    }
    // Runs only with the two synthetic moving-pattern windows of the local
    // fixture. No input, foreground changes, or frame storage.
    #[test]
    #[ignore = "requires two disposable animation windows"]
    fn vr107_matched_capture() {
        let pid = std::env::var("LANTERN_FIXTURE_PID").unwrap().parse::<u32>().unwrap();
        let mark = std::env::var("LANTERN_FIXTURE_MARK").unwrap();
        assert!(mark.len() == 32 && mark.bytes().all(|b| b.is_ascii_hexdigit()));
        let windows = choices();
        let targets = [1, 2].map(|n| {
            windows
                .iter()
                .find(|t| t.process == pid && t.name.eq_ignore_ascii_case("powershell") && t.title == format!("LanternXR-Probe-{mark}-{n}"))
                .unwrap()
                .clone()
        });
        for hz in [30, 45] {
            for (phase, n) in [1, 2, 1].into_iter().enumerate() {
                let streams = targets
                    .iter()
                    .take(n)
                    .map(|t| {
                        let mut s = Settings::new(t.key);
                        s.hz = hz;
                        s.cpu = true;
                        Capture::start(t.clone(), s, None).unwrap()
                    })
                    .collect::<Vec<_>>();
                std::thread::sleep(Duration::from_millis(600));
                let begin = Instant::now();
                let mut then = [begin; 2];
                let mut timing = [Vec::new(), Vec::new()];
                let mut age = [Vec::new(), Vec::new()];
                let mut size = [0; 2];
                while begin.elapsed() < Duration::from_secs(6) {
                    for (i, c) in streams.iter().enumerate() {
                        if let Some(Ok(f)) = c.frame() {
                            timing[i].push(then[i].elapsed().as_micros());
                            then[i] = Instant::now();
                            age[i].push(f.produced.elapsed().as_micros());
                            size = f.size;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                for i in 0..n {
                    let v = &mut timing[i];
                    assert!(v.len() > 5);
                    v.remove(0);
                    v.sort_unstable();
                    age[i].sort_unstable();
                    let len = v.len();
                    println!(
                        "matched hz={hz} phase={phase} n={n} stream={i} size={size:?} fps={:.1} median_us={} p95_us={} max_us={} age_us={}",
                        (len + 1) as f64 / begin.elapsed().as_secs_f64(),
                        v[len / 2],
                        v[len * 95 / 100],
                        v[len - 1],
                        age[i][len / 2]
                    );
                }
            }
        }
    }
    #[test]
    #[ignore = "requires explicitly launched, isolated Windows test forms"]
    fn vr_apps_wgc_probe() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let pid: u32 = std::env::var("LANTERN_FIXTURE_PID").unwrap().parse().unwrap();
        let mark = std::env::var("LANTERN_FIXTURE_MARK").unwrap();
        assert_eq!(mark.len(), 32);
        assert!(mark.bytes().all(|b| b.is_ascii_hexdigit()));
        let list = choices();
        let find = |n| {
            list.iter()
                .find(|c| c.process == pid && c.name.eq_ignore_ascii_case("powershell") && c.title == format!("LanternXR-Probe-{mark}-{n}"))
                .unwrap()
                .clone()
        };
        let a = find(1);
        let b = find(2);
        for name in ["brave", "discord", "tomplay"] {
            println!("eligible {} = {}", name, list.iter().any(|c| c.name.eq_ignore_ascii_case(name)));
        }
        assert_ne!(a.hwnd, b.hwnd);
        let mut invalid = a.clone();
        invalid.birth ^= 1;
        assert!(!invalid.activate());
        let mut streams = Vec::new();
        let mut first_size = None;
        for (label, targets) in [
            ("baseline", vec![]),
            ("static", vec![&a]),
            ("active", vec![&b]),
            ("two", vec![&a, &b]),
            ("hidden", vec![]),
        ] {
            streams.clear();
            for t in targets {
                let settings = Settings::new(t.key);
                streams.push(Capture::start(t.clone(), settings, None).unwrap());
            }
            std::thread::sleep(Duration::from_millis(400));
            let now = Instant::now();
            let mut latency = 0.;
            let mut frames = 0;
            let mut delivered = vec![0; streams.len()];
            let mut begin = 0;
            let mut end = 0;
            let cpu = || unsafe {
                let mut k = FILETIME::default();
                let mut u = FILETIME::default();
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut FILETIME::default(),
                    &mut FILETIME::default(),
                    &mut k,
                    &mut u,
                );
                let t = |x: FILETIME| ((x.dwHighDateTime as u64) << 32) | x.dwLowDateTime as u64;
                t(k) + t(u)
            };
            let before = cpu();
            unsafe {
                windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut begin);
            }
            while now.elapsed().as_secs_f32() < 4.0 {
                for (index, worker) in streams.iter().enumerate() {
                    if let Some(frame) = worker.frame() {
                        let f = frame.unwrap();
                        if label == "static" {
                            first_size = Some(f.size);
                        }
                        latency += f.started.elapsed().as_secs_f64() * 1000.;
                        delivered[index] += 1;
                        frames += 1;
                    }
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            unsafe {
                windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut end);
            }
            println!(
                "probe {label} qpc={begin}..{end} frames={frames} delivered_fps={:.2} latency_ms={:.2} cpu_core_pct={:.2}",
                frames as f64 / 4.,
                latency / frames.max(1) as f64,
                (cpu() - before) as f64 / 400000.
            );
            println!("per stream {delivered:?}");
            assert!(delivered.iter().all(|n| *n > 0));
        }
        let size = first_size.unwrap();
        println!("probe captured {size:?}");
        if !a.activate() {
            assert!(!a.aim(egui::vec2(0.5, 0.5), size, false));
            assert!(!a.key(&egui::Event::Text("Q".to_owned())));
            println!("foreground refused; pointer and keyboard blocked");
            return;
        }
        std::thread::sleep(Duration::from_millis(180));
        let center = egui::vec2(0.5, 0.5);
        assert!(!a.aim(egui::vec2(-0.5, 0.5), size, false));
        assert!(a.aim(center, size, true));
        if left_held() {
            return;
        }
        for _ in 0..2 {
            assert!(a.foreground() && mouse(Some(true), 0));
            assert!(mouse(Some(false), 0));
            std::thread::sleep(Duration::from_millis(60));
        }
        assert!(a.aim(center, size, false) && mouse(Some(true), 0));
        std::thread::sleep(Duration::from_millis(80));
        let moved = a.aim(egui::vec2(0.62, 0.5), size, false);
        assert!(mouse(Some(false), 0) && moved);
        assert!(a.aim(center, size, false) && mouse(None, 120));
        std::thread::sleep(Duration::from_millis(80));
        assert!(a.aim(egui::vec2(0.50, 0.11), size, true) && mouse(Some(true), 0));
        assert!(mouse(Some(false), 0));
        std::thread::sleep(Duration::from_millis(120));
        assert!(a.key(&egui::Event::Text("Q".to_owned())));
        assert!(b.activate() && !a.foreground());
        assert!(!a.aim(center, size, true));
        assert!(a.activate());
        println!("verified both focus transfers and stale-owner refusal");
    }
}

#[cfg(test)]
pub(super) fn fixture(exe: &str, hwnd: isize, title: &str) -> Choice {
    Choice {
        hwnd,
        process: 1,
        birth: 1,
        key: 42,
        exe: format!("C:/fixture/{exe}.exe"),
        class: "Fixture".into(),
        monitor: None,
        name: exe.into(),
        title: title.into(),
    }
}

// Opt-in two-process check. Only our own temporary controls receive messages.
// No system keyboard injection, clipboard, viewer profile, network or global hook.
#[test]
#[ignore = "requires an interactive Windows desktop and two disposable test windows"]
fn vr_106_windows_text_handoff() {
    handoff_fixture(false);
}

/// Positive control for the separate, unassisted foreground test. Only this
/// disposable editor can cooperate. Third-party windows need not do so.
#[test]
#[ignore = "requires two isolated, cooperating Windows editor fixtures"]
fn vr_106_cooperative_text_handoff() {
    handoff_fixture(true);
}

#[cfg(test)]
fn handoff_fixture(cooperative: bool) {
    use std::{os::windows::process::CommandExt, process::Command};
    if std::env::var_os("LANTERN_FIXTURE_HANDOFF").is_none() {
        return;
    }
    let child = std::env::var_os("LANTERN_FIXTURE_CHILD").is_some();
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: built-in EDIT class, transient own-thread HWND, no cross-process
    // messages. Pump only the fixture's queue and destroy it before returning.
    unsafe {
        let null = std::ptr::null_mut();
        let h = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            75,
            75,
            240,
            100,
            null,
            null,
            null,
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let pump = || {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        };
        pump();
        let home = h as isize;
        if child {
            assert!(focus_viewer(home));
            if cooperative {
                let parent: u32 = std::env::var("LANTERN_FIXTURE_PARENT").unwrap().parse().unwrap();
                assert!(parent != 0 && parent != u32::MAX);
                assert_ne!(AllowSetForegroundWindow(parent), 0);
            }
            for _ in 0..200 {
                pump();
                if front() != home {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            DestroyWindow(h);
            return;
        }
        assert!(focus_viewer(home));
        let mut other = aurora_child::spawn(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    if cooperative {
                        "vr_106_cooperative_text_handoff"
                    } else {
                        "vr_106_windows_text_handoff"
                    },
                    "--test-threads=1",
                ])
                .env("LANTERN_FIXTURE_PARENT", std::process::id().to_string())
                .creation_flags(0x08000000)
                .env("LANTERN_FIXTURE_CHILD", "1"),
        )
        .unwrap();
        let mut away = false;
        for _ in 0..200 {
            pump();
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
            if pid == other.id() {
                away = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(away && !keyboard_here(home));
        assert!(focus_viewer(home));
        pump();
        assert!(keyboard_here(home));
        assert_ne!(PostMessageW(h, WM_KEYDOWN, 0x58, 1), 0);
        pump();
        let mut text = [0u16; 8];
        let len = GetWindowTextW(h, text.as_mut_ptr(), 8);
        DestroyWindow(h);
        assert!(other.wait().unwrap().success());
        assert_eq!(len, 1);
        let received = String::from_utf16_lossy(&text[..1]);
        assert_eq!(received.to_lowercase(), "x");
        let mut frame = crate::ui::widgets::elide_tests::Frames::new();
        let mut draft = String::new();
        let mut edit = |ui: &mut egui::Ui| {
            ui.text_edit_singleline(&mut draft).request_focus();
        };
        frame.run(vec![], &mut edit);
        frame.run(vec![egui::Event::Text(received.clone())], &mut edit);
        assert_eq!(draft, received);
    }
}

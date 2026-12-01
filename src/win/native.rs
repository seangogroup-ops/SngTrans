//! Các lời gọi Windows: cửa sổ đang dùng, clipboard, gửi Ctrl+C, khởi động cùng Windows, DWM, MCI...

use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::Multimedia::mciSendStringW;
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber,
    OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GetProcessHeap, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, HeapOptimizeResources, HeapSetInformation,
    GMEM_MOVEABLE,
};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    SetProcessWorkingSetSize, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CF_UNICODETEXT: u32 = 13;
const MAX_BACKUP: usize = 24 * 1024 * 1024;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn tick_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

// ---------------------------------------------------------------- cửa sổ / chuột

#[derive(Debug, Clone)]
pub struct ForegroundInfo {
    pub hwnd: HWND,
    pub class: String,
    pub exe: String,
    pub pid: u32,
}

pub fn foreground() -> Option<ForegroundInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut cls = [0u16; 256];
        let n = GetClassNameW(hwnd, &mut cls);
        let class = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        Some(ForegroundInfo { hwnd, class, exe: process_name(pid), pid })
    }
}

/// Tên file exe (chữ thường) của tiến trình, hoặc "" nếu không đọc được.
pub fn process_name(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        Path::new(&full)
            .file_name()
            .map(|f| f.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }
}

pub fn cursor_is_ibeam() -> bool {
    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() {
            return true;
        }
        let ibeam = LoadCursorW(None, IDC_IBEAM).unwrap_or_default();
        !ci.hCursor.0.is_null() && ci.hCursor == ibeam
    }
}

fn key_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn modifiers_down() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|vk| key_down(vk.0 as i32))
}

pub fn wait_modifiers_released(timeout_ms: u64) {
    let t = Instant::now();
    while modifiers_down() && t.elapsed() < Duration::from_millis(timeout_ms) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// (left, top, right, bottom) theo pixel vật lý.
pub fn window_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some((r.left, r.top, r.right, r.bottom))
}

/// Đưa cửa sổ lên trước kể cả khi app đang chạy nền (tránh bị Windows chặn giành focus).
pub fn force_foreground(hwnd: HWND) {
    unsafe {
        let fg = GetForegroundWindow();
        let fg_thread = if fg.0.is_null() { 0 } else { GetWindowThreadProcessId(fg, None) };
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

pub fn topmost_no_activate(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
    }
}

/// DPI của màn hình chứa điểm (x, y).
pub fn dpi_at(x: i32, y: i32) -> u32 {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (0u32, 0u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            return dx;
        }
    }
    96
}

pub fn dpi_of_window(hwnd: HWND) -> u32 {
    let d = unsafe { GetDpiForWindow(hwnd) };
    if d > 0 { d } else { 96 }
}

/// Vùng làm việc (không gồm taskbar) của màn hình chứa điểm: (left, top, right, bottom).
pub fn work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcWork;
            return (r.left, r.top, r.right, r.bottom);
        }
        (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn is_win11() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| {
        reg_get_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
            .and_then(|s| s.trim().parse::<u32>().ok())
            .is_some_and(|b| b >= 22000)
    })
}

fn dwm_set(hwnd: HWND, attr: i32, v: i32) -> bool {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(attr),
            &v as *const i32 as *const c_void,
            4,
        )
        .is_ok()
    }
}

/// Thanh tiêu đề sáng, cùng màu nền cửa sổ (Win11). Lỗi thì bỏ qua.
pub fn set_light_titlebar(hwnd: HWND, caption_ref: i32, text_ref: i32) {
    if hwnd.0.is_null() {
        return;
    }
    for attr in [20, 19] {
        if dwm_set(hwnd, attr, 0) {
            break; // DWMWA_USE_IMMERSIVE_DARK_MODE = tắt
        }
    }
    dwm_set(hwnd, 35, caption_ref); // DWMWA_CAPTION_COLOR (COLORREF 0x00BBGGRR)
    dwm_set(hwnd, 36, text_ref); // DWMWA_TEXT_COLOR
}

/// Win11: bo góc hệ thống và viền màu cho cửa sổ không khung.
pub fn set_rounded_border(hwnd: HWND, border_ref: i32) {
    if hwnd.0.is_null() || !is_win11() {
        return;
    }
    dwm_set(hwnd, 33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
    dwm_set(hwnd, 34, border_ref); // DWMWA_BORDER_COLOR
}

// ---------------------------------------------------------------- clipboard

fn open_clip(retries: u32) -> bool {
    for _ in 0..retries {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

pub fn get_clipboard_text() -> Option<String> {
    if !open_clip(12) {
        return None;
    }
    unsafe {
        let r = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hg = HGLOBAL(h.0);
            let p = GlobalLock(hg) as *const u16;
            if p.is_null() {
                return None;
            }
            let max = GlobalSize(hg) / 2;
            let mut n = 0;
            while n < max && *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(hg);
            Some(s)
        })();
        let _ = CloseClipboard();
        r
    }
}

pub fn set_clipboard_text(text: &str) -> bool {
    if !open_clip(30) {
        return false;
    }
    unsafe {
        let _ = EmptyClipboard();
        let wide = to_wide(text);
        let bytes = wide.len() * 2;
        let ok = (|| {
            let hg = GlobalAlloc(GMEM_MOVEABLE, bytes).ok()?;
            let p = GlobalLock(hg) as *mut u16;
            if p.is_null() {
                let _ = GlobalFree(Some(hg));
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(hg);
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hg.0))).is_err() {
                let _ = GlobalFree(Some(hg));
                return None;
            }
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

/// Chỉ sao lưu các định dạng nằm trong bộ nhớ HGLOBAL (an toàn để chép lại).
fn safe_std_format(f: u32) -> bool {
    matches!(f, 1 | 7 | 8 | 13 | 15 | 16 | 17)
}

pub type ClipSnapshot = Vec<(u32, Vec<u8>)>;

/// Sao lưu clipboard (text, ảnh DIB, danh sách file, HTML, RTF...). None nếu thất bại.
pub fn clipboard_snapshot() -> Option<ClipSnapshot> {
    if !open_clip(12) {
        return None;
    }
    let mut items: ClipSnapshot = Vec::new();
    let mut total = 0usize;
    let mut result = Some(());
    unsafe {
        let mut fmt = 0u32;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            if !(safe_std_format(fmt) || fmt >= 0xC000) {
                continue;
            }
            let Ok(h) = GetClipboardData(fmt) else { continue };
            let hg = HGLOBAL(h.0);
            let size = GlobalSize(hg);
            if size == 0 || size > MAX_BACKUP {
                continue;
            }
            let p = GlobalLock(hg) as *const u8;
            if p.is_null() {
                continue;
            }
            let data = std::slice::from_raw_parts(p, size).to_vec();
            let _ = GlobalUnlock(hg);
            total += size;
            if total > MAX_BACKUP {
                result = None;
                break;
            }
            items.push((fmt, data));
        }
        let _ = CloseClipboard();
    }
    result.map(|_| items)
}

pub fn clipboard_restore(items: &ClipSnapshot) -> bool {
    if !open_clip(12) {
        return false;
    }
    unsafe {
        let _ = EmptyClipboard();
        for (fmt, data) in items {
            let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { continue };
            let p = GlobalLock(hg) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(hg));
                continue;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(hg);
            if SetClipboardData(*fmt, Some(HANDLE(hg.0))).is_err() {
                let _ = GlobalFree(Some(hg));
            }
        }
        let _ = CloseClipboard();
    }
    true
}

fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn send_ctrl_c() {
    let mut seq: Vec<INPUT> = Vec::with_capacity(8);
    if key_down(VK_MENU.0 as i32) {
        // Alt vẫn đang giữ (hay gặp khi bấm dồn Alt+phím): nếu cứ gửi Ctrl+C thì app nhận Ctrl+Alt+C (không chép
        // được), còn khi Alt nhả ra mà không có phím nào xen giữa, Windows bật thanh menu của app. Chèn một phím
        // trống (0xE8) để Windows coi là "đã dùng Alt cho phím khác", rồi nhả Alt giả trước khi gửi Ctrl+C.
        seq.push(key_input(0xE8, false));
        seq.push(key_input(0xE8, true));
        seq.push(key_input(VK_MENU.0, true));
    }
    seq.push(key_input(VK_CONTROL.0, false));
    seq.push(key_input(0x43, false)); // 'C'
    seq.push(key_input(0x43, true));
    seq.push(key_input(VK_CONTROL.0, true));
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Gửi Ctrl+C tới app đang dùng, đọc chữ, rồi trả clipboard về như cũ. "" nếu không có gì.
pub fn copy_selection(timeout_ms: u64) -> String {
    let snap = clipboard_snapshot();
    let seq0 = unsafe { GetClipboardSequenceNumber() };
    send_ctrl_c();
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(timeout_ms) {
        std::thread::sleep(Duration::from_millis(10));
        if unsafe { GetClipboardSequenceNumber() } != seq0 {
            std::thread::sleep(Duration::from_millis(30)); // chờ app ghi xong
            let text = get_clipboard_text().unwrap_or_default();
            if let Some(s) = &snap {
                clipboard_restore(s);
            }
            return text;
        }
    }
    String::new()
}

// ---------------------------------------------------------------- bộ nhớ / console / âm thanh / link

/// Trả RAM nhàn rỗi về cho Windows. Vô hại: trang nào cần sẽ tự nạp lại.
/// Hai bước: bảo heap (nơi Rust cấp phát mọi thứ) trả lại các vùng trống đã cấp, rồi thu gọn Working Set. Chỉ thu Working Set
/// thì phần trống trong heap vẫn bị tính vào bộ nhớ đã cấp (Private Bytes / Commit) sau những lần bận như phân tích file ghi chú,
/// đọc phản hồi mạng, dựng thẻ dịch.
pub fn trim_memory() {
    /// `HEAP_OPTIMIZE_RESOURCES_INFORMATION` (crate `windows` không có kiểu này): Version phải là 1, Flags phải là 0.
    #[repr(C)]
    struct HeapOptimize {
        version: u32,
        flags: u32,
    }
    unsafe {
        let info = HeapOptimize { version: 1, flags: 0 };
        let _ = HeapSetInformation(
            Some(GetProcessHeap().unwrap_or_default()),
            HeapOptimizeResources,
            Some(&info as *const _ as *const std::ffi::c_void),
            std::mem::size_of::<HeapOptimize>(),
        );
        let h = GetCurrentProcess();
        if EmptyWorkingSet(h).is_err() {
            let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
        }
    }
}

/// Cho app WinExe in nhật ký ra cửa sổ cmd đã mở nó (dùng với --debug).
pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Gửi lệnh MCI; trả về (mã lỗi, chuỗi trả về).
pub fn mci(cmd: &str) -> (u32, String) {
    let c = to_wide(cmd);
    let mut ret = [0u16; 128];
    let r = unsafe { mciSendStringW(PCWSTR(c.as_ptr()), Some(&mut ret), None) };
    (r, from_wide(&ret))
}

/// Mở link bằng trình duyệt mặc định (bỏ qua lỗi).
pub fn open_url(url: &str) {
    if !url.to_lowercase().starts_with("http") {
        return;
    }
    let u = to_wide(url);
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(u.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

// ---------------------------------------------------------------- registry + chạy cùng Windows

pub fn reg_get_string(root: HKEY, sub: &str, name: &str) -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        let sub = to_wide(sub);
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), None, KEY_READ, &mut key).is_err() {
            return None;
        }
        let nm = to_wide(name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        let q = RegQueryValueExW(key, PCWSTR(nm.as_ptr()), None, Some(&mut ty), None, Some(&mut size));
        let out = if q.is_ok() && size > 0 {
            let mut buf = vec![0u8; size as usize];
            let q2 = RegQueryValueExW(
                key, PCWSTR(nm.as_ptr()), None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut size),
            );
            if q2.is_ok() {
                let wide: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                Some(from_wide(&wide))
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(key);
        out
    }
}

pub fn reg_get_bytes(root: HKEY, sub: &str, name: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut key = HKEY::default();
        let sub = to_wide(sub);
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), None, KEY_READ, &mut key).is_err() {
            return None;
        }
        let nm = to_wide(name);
        let mut size = 0u32;
        let q = RegQueryValueExW(key, PCWSTR(nm.as_ptr()), None, None, None, Some(&mut size));
        let out = if q.is_ok() {
            let mut buf = vec![0u8; size as usize];
            RegQueryValueExW(key, PCWSTR(nm.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut size))
                .is_ok()
                .then_some(buf)
        } else {
            None
        };
        let _ = RegCloseKey(key);
        out
    }
}

fn reg_open_write(root: HKEY, sub: &str) -> Option<HKEY> {
    unsafe {
        let mut key = HKEY::default();
        let sub = to_wide(sub);
        RegCreateKeyExW(root, PCWSTR(sub.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut key, None)
            .is_ok()
            .then_some(key)
    }
}

pub fn reg_set_string(root: HKEY, sub: &str, name: &str, value: &str) -> bool {
    let Some(key) = reg_open_write(root, sub) else { return false };
    let nm = to_wide(name);
    let v = to_wide(value);
    let bytes: Vec<u8> = v.iter().flat_map(|c| c.to_le_bytes()).collect();
    let ok = unsafe { RegSetValueExW(key, PCWSTR(nm.as_ptr()), None, REG_SZ, Some(&bytes)).is_ok() };
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok
}

pub fn reg_set_dword(root: HKEY, sub: &str, name: &str, value: u32) -> bool {
    let Some(key) = reg_open_write(root, sub) else { return false };
    let nm = to_wide(name);
    let ok = unsafe { RegSetValueExW(key, PCWSTR(nm.as_ptr()), None, REG_DWORD, Some(&value.to_le_bytes())).is_ok() };
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok
}

pub fn reg_get_dword(root: HKEY, sub: &str, name: &str) -> Option<u32> {
    let b = reg_get_bytes(root, sub, name)?;
    (b.len() >= 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn reg_delete_value(root: HKEY, sub: &str, name: &str) {
    unsafe {
        let mut key = HKEY::default();
        let sub = to_wide(sub);
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), None, KEY_WRITE, &mut key).is_ok() {
            let nm = to_wide(name);
            let _ = RegDeleteValueW(key, PCWSTR(nm.as_ptr()));
            let _ = RegCloseKey(key);
        }
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APP_NAME: &str = "SngTrans";
const OLD_NAME: &str = "MiniTranslate";

pub fn exe_path() -> Option<String> {
    std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned())
}

/// Người dùng có thể tắt mục khởi động trong Task Manager/Cài đặt: Windows ghi byte lẻ (vd 0x03).
fn disabled_in_task_manager() -> bool {
    reg_get_bytes(HKEY_CURRENT_USER, APPROVED_KEY, APP_NAME).is_some_and(|d| !d.is_empty() && (d[0] & 1) == 1)
}

/// True khi app thật sự sẽ chạy cùng Windows (có mục khởi động và chưa bị tắt ở Task Manager).
pub fn is_autostart() -> bool {
    reg_get_string(HKEY_CURRENT_USER, RUN_KEY, APP_NAME).is_some() && !disabled_in_task_manager()
}

pub fn run_entry() -> Option<String> {
    reg_get_string(HKEY_CURRENT_USER, RUN_KEY, APP_NAME)
}

/// Dòng lệnh ghi vào mục "chạy cùng Windows". Kèm `--autostart` để lúc Windows tự mở app thì chỉ chạy ngầm ở khay;
/// còn người dùng tự bấm mở app (không có cờ này) thì hiện hộp Cài đặt như app thường.
pub fn autostart_command(path: &str) -> String {
    format!("\"{}\" --autostart", path)
}

pub fn set_autostart(enabled: bool) -> bool {
    reg_delete_value(HKEY_CURRENT_USER, RUN_KEY, OLD_NAME); // bỏ mục khởi động của tên cũ
    let ok = if enabled {
        match exe_path() {
            Some(p) => reg_set_string(HKEY_CURRENT_USER, RUN_KEY, APP_NAME, &autostart_command(&p)),
            None => false,
        }
    } else {
        reg_delete_value(HKEY_CURRENT_USER, RUN_KEY, APP_NAME);
        true
    };
    reg_delete_value(HKEY_CURRENT_USER, APPROVED_KEY, APP_NAME); // xoá cờ "đã tắt" cũ để lần bật lại có hiệu lực
    ok
}

// ---------------------------------------------------------------- tắt bản đang chạy

/// Kết thúc mọi tiến trình cùng tên exe (trừ chính nó). Trả về "ok" / "none" / "fail".
pub fn kill_others() -> &'static str {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
    let me = std::process::id();
    let my_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| "sngtrans.exe".into());
    let (mut any, mut fail) = (false, false);
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return "fail" };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if e.th32ProcessID != me && from_wide(&e.szExeFile).to_lowercase() == my_name {
                match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, e.th32ProcessID) {
                    Ok(h) => {
                        if TerminateProcess(h, 0).is_ok() {
                            WaitForSingleObject(h, 3000);
                            any = true;
                        } else {
                            fail = true;
                        }
                        let _ = CloseHandle(h);
                    }
                    Err(_) => fail = true,
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    if fail { "fail" } else if any { "ok" } else { "none" }
}

/// Có nút chuột nào đang giữ không (dùng để tự đóng menu khi bấm ra ngoài).
pub fn any_mouse_button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|vk| key_down(vk.0 as i32))
}

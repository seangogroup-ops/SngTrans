//! Theo dõi chuột/bàn phím toàn hệ thống trên một luồng riêng (để không làm giật chuột khi giao diện
//! bận): thấy bôi đen (kéo chuột, nhấp đúp/ba) thì lấy chữ đang chọn và báo ra ngoài.
//! Các callback chạy trên luồng nền: nơi nhận phải tự chuyển về luồng giao diện (`ui::post`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::native;
use crate::click::ClickDetector;
use crate::log;
use crate::settings::Settings;
use crate::translate;

/// Cửa sổ dòng lệnh: Ctrl+C ở đây là ngắt chương trình, không được gửi.
const BLOCK_CLASSES: [&str; 5] =
    ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "VirtualConsoleClass", "PuTTY"];
const MAX_CHARS: usize = 1500;

/// Trạng thái thẻ dịch mà luồng hook cần biết (chỉ gồm giá trị đơn giản, đọc không cần khoá).
#[derive(Default)]
pub struct CardProbe {
    pub open: AtomicBool,
    pub popup: AtomicBool,
    pub pinned: AtomicBool,
    pub hwnd: AtomicIsize,
}

pub struct Callbacks {
    /// (chữ đã chọn, tên file exe của app)
    pub text_selected: Box<dyn Fn(String, String) + Send + Sync>,
    pub outside_click: Box<dyn Fn() + Send + Sync>,
    pub escape: Box<dyn Fn() + Send + Sync>,
}

struct Inner {
    settings: Arc<Settings>,
    card: Arc<CardProbe>,
    cb: Callbacks,
    det: Mutex<ClickDetector>,
    press_in_card: AtomicBool,
    busy: AtomicBool,
    pending: AtomicU64,
    /// Bật khi đang đổi phím tắt trong cài đặt.
    hotkey_paused: AtomicBool,
}

static INNER: OnceLock<Arc<Inner>> = OnceLock::new();
static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// Id luồng hook, do chính luồng đó ghi vào (0 = chưa sẵn sàng). Không chờ nó lúc khởi động.
static HOOK_TID: AtomicU32 = AtomicU32::new(0);

pub fn set_hotkey_paused(p: bool) {
    if let Some(i) = INNER.get() {
        i.hotkey_paused.store(p, Ordering::SeqCst);
    }
}

pub fn start(settings: Arc<Settings>, card: Arc<CardProbe>, cb: Callbacks) {
    let inner = Arc::new(Inner {
        settings: settings.clone(),
        card,
        cb,
        det: Mutex::new(ClickDetector::default()),
        press_in_card: AtomicBool::new(false),
        busy: AtomicBool::new(false),
        pending: AtomicU64::new(0),
        hotkey_paused: AtomicBool::new(false),
    });
    if INNER.set(inner).is_err() {
        return; // đã chạy rồi
    }
    // Không chặn luồng giao diện chờ hook cài xong: lúc vừa đăng nhập máy bận, cài hook có thể mất vài giây.
    let h = std::thread::Builder::new()
        .name("SngTrans.Hooks".into())
        .spawn(hook_main)
        .expect("không tạo được luồng hook");
    *THREAD.lock().unwrap() = Some(h);
    log::info(&format!("đã bật theo dõi chuột/phím (phím tắt {})", settings.hotkey()));
}

pub fn stop() {
    let t = THREAD.lock().unwrap().take();
    if let Some(h) = t {
        // luồng hook có thể chưa kịp ghi id nếu vừa mở: chờ ngắn
        let mut tid = HOOK_TID.load(Ordering::SeqCst);
        for _ in 0..50 {
            if tid != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            tid = HOOK_TID.load(Ordering::SeqCst);
        }
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = h.join();
        }
    }
}

/// Gọi khi người dùng bấm phím tắt dịch ngay (từ luồng giao diện).
pub fn trigger_hotkey() {
    let Some(i) = INNER.get() else { return };
    if i.hotkey_paused.load(Ordering::SeqCst) {
        return;
    }
    log::info("bấm phím tắt");
    let i = i.clone();
    std::thread::spawn(move || capture(&i, "hotkey"));
}

fn hook_main() {
    unsafe {
        let tid = GetCurrentThreadId();
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // tạo hàng đợi tin nhắn cho luồng
        let hmod = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).ok();
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0);
        if let Err(e) = &mouse {
            log::error(&format!("không cài được hook chuột ({})", e), None);
        }
        let kbd = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), hmod, 0);
        if let Err(e) = &kbd {
            log::error(&format!("không cài được hook bàn phím ({})", e), None);
        }
        HOOK_TID.store(tid, Ordering::SeqCst);
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Ok(h) = mouse {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Ok(h) = kbd {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}

// ---------------------------------------------------------------- hook

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP {
            if let Some(i) = INNER.get() {
                let s = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                on_left(i, s.pt.x, s.pt.y, msg == WM_LBUTTONDOWN);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let s = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if s.vkCode == 0x1B {
                if let Some(i) = INNER.get() {
                    (i.cb.escape)();
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

// ---------------------------------------------------------------- chuột

fn in_card(i: &Inner, x: i32, y: i32) -> bool {
    if !i.card.open.load(Ordering::SeqCst) {
        return false;
    }
    if i.card.popup.load(Ordering::SeqCst) {
        return true; // đang mở danh sách ngôn ngữ: coi như bấm trong thẻ
    }
    let h = i.card.hwnd.load(Ordering::SeqCst);
    match native::window_rect(HWND(h as *mut c_void)) {
        Some((l, t, r, b)) => l <= x && x <= r && t <= y && y <= b,
        None => false,
    }
}

fn on_left(i: &Arc<Inner>, x: i32, y: i32, pressed: bool) {
    let t = native::tick_ms() as f64 / 1000.0;
    if pressed {
        let inside = in_card(i, x, y);
        i.press_in_card.store(inside, Ordering::SeqCst);
        if !inside && i.card.open.load(Ordering::SeqCst) && !i.card.pinned.load(Ordering::SeqCst) {
            (i.cb.outside_click)();
        }
        i.det.lock().unwrap().press(x as f64, y as f64, t);
        return;
    }
    let kind = i.det.lock().unwrap().release(x as f64, y as f64, t);
    if let Some(k) = kind {
        log::info(&format!(
            "phát hiện bôi đen ({:?}) tại {},{} tự_dịch={}",
            k, x, y, i.settings.auto()
        ));
    }
    if kind.is_none() || i.press_in_card.load(Ordering::SeqCst) || in_card(i, x, y) || !i.settings.auto() {
        return;
    }
    translate::prewarm(); // bắt tay TLS song song với lúc lấy chữ
    schedule_capture(i, "auto", 60);
}

fn schedule_capture(i: &Arc<Inner>, mode: &'static str, delay_ms: u64) {
    let gen = i.pending.fetch_add(1, Ordering::SeqCst) + 1; // đặt lịch mới thì lịch cũ tự huỷ
    let i = i.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        if i.pending.load(Ordering::SeqCst) == gen {
            capture(&i, mode);
        }
    });
}

// ---------------------------------------------------------------- lấy chữ

fn capture(i: &Arc<Inner>, mode: &str) {
    if i.busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _done = Done(&i.busy);

    let Some(fg) = native::foreground() else {
        log::info("bỏ qua: không có cửa sổ hoặc là chính app ()");
        return;
    };
    if fg.pid == std::process::id() {
        log::info(&format!("bỏ qua: không có cửa sổ hoặc là chính app ({})", fg.exe));
        return;
    }
    if BLOCK_CLASSES.contains(&fg.class.as_str()) {
        log::info(&format!("bỏ qua: app bị chặn {} / {}", fg.exe, fg.class));
        return;
    }
    if mode == "auto" {
        if i.settings.ibeam_only() && !native::cursor_is_ibeam() {
            log::info(&format!("bỏ qua: con trỏ không phải chữ I ({})", fg.exe));
            return;
        }
        if native::modifiers_down() {
            log::info("bỏ qua: đang giữ Ctrl/Shift/Alt");
            return;
        }
    } else {
        native::wait_modifiers_released(1000);
    }

    let text = native::copy_selection(500).trim().to_string();
    let n = text.chars().count();
    log::info(&format!("lấy chữ từ {}: {} ký tự", fg.exe, n));
    if n > 0 {
        let t: String = if n > MAX_CHARS { text.chars().take(MAX_CHARS).collect() } else { text };
        (i.cb.text_selected)(t, fg.exe);
    }
}

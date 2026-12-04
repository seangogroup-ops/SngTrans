//! Chương trình chạy ngầm ở khay hệ thống: nối hook, thẻ dịch, cài đặt, đọc to, cập nhật.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM, ERROR_ALREADY_EXISTS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::card::{self, Events as CardEvents};
use super::settings_ui::{self, Events as SettingsEvents};
use super::watcher::{self, Callbacks, CardProbe};
use super::popup::{self, MenuItem};
use super::{http, native, tts, ui, updater, welcome};
use crate::i18n::{self, tr};
use crate::settings::{Settings, VocabItem};
use crate::{hotkey, log, translate, update};

const WM_TRAY: u32 = WM_APP + 2;
const HK_TRANSLATE: i32 = 1;
const HK_TOGGLE: i32 = 2;
const HK_QUIT: i32 = 3;
const T_TRIM: usize = 10;
const T_IDLE: usize = 11;
const T_UPD: usize = 12;
const T_TOGGLE: usize = 13;
const T_FIRST_UPD: usize = 14;
const T_TRAY_RETRY: usize = 15;
const TRAY_ID: u32 = 1;
const SHOW_EVENT: PCWSTR = w!("Local\\SngTrans.ShowSettings");
const MUTEX_NAME: PCWSTR = w!("Local\\SngTrans.SingleInstance");
const VOCAB_PAGE: usize = 1;

static SETTINGS: OnceLock<Arc<Settings>> = OnceLock::new();
static PROBE: OnceLock<Arc<CardProbe>> = OnceLock::new();
static MAIN_HWND: AtomicU64 = AtomicU64::new(0);
static RID: AtomicU32 = AtomicU32::new(0);
static CURRENT: AtomicU32 = AtomicU32::new(0);
static CHECKING: AtomicBool = AtomicBool::new(false);
static SETTINGS_OPEN: AtomicBool = AtomicBool::new(false);
static FAILED_TAG: Mutex<String> = Mutex::new(String::new());
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static TRAY_TRIES: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct UiState {
    text: String,
    exe: String,
    shown_at: u64,
    hotkey_active: String,
    toggle_active: String,
}

thread_local! {
    static ST: RefCell<UiState> = RefCell::new(UiState::default());
}

fn settings() -> Arc<Settings> {
    SETTINGS.get().expect("chưa khởi tạo cài đặt").clone()
}
fn probe() -> Arc<CardProbe> {
    PROBE.get().expect("chưa khởi tạo thẻ").clone()
}
fn main_hwnd() -> HWND {
    HWND(MAIN_HWND.load(Ordering::SeqCst) as usize as *mut c_void)
}

fn in_use() -> bool {
    probe().open.load(Ordering::SeqCst) || SETTINGS_OPEN.load(Ordering::SeqCst)
}

fn msg_box(text: &str, title: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let t = native::to_wide(text);
    let c = native::to_wide(title);
    unsafe { MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), flags | MB_SETFOREGROUND) }
}

fn crash(msg: &str) {
    msg_box(
        &format!("{}\n\n{}\n{}", msg, tr("Chi tiết trong file:", "Details in the file:"), log::log_path().display()),
        tr("SngTrans gặp lỗi", "SngTrans ran into an error"),
        MB_OK | MB_ICONERROR,
    );
}

// ---------------------------------------------------------------- khởi động

pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--debug") {
        log::set_debug(true);
        native::attach_parent_console();
    }
    std::panic::set_hook(Box::new(|info| {
        log::error(&format!("lỗi nghiêm trọng: {}", info), None);
        crash(&info.to_string());
    }));

    if has("--quit") {
        let r = native::kill_others();
        log::info(&format!("--quit -> {}", r));
        return if r == "fail" { 1 } else { 0 };
    }

    i18n::set(&crate::settings::read_ui_lang()); // để hộp thoại "đang chạy rồi" đúng ngôn ngữ đã chọn (--quit không hiện hộp nên khỏi đọc)
    log::info("khởi động SngTrans");
    updater::cleanup_old();

    // chỉ một bản chạy ở một thời điểm
    let tries = if has("--after-update") { 40 } else { 1 }; // vừa cập nhật: chờ bản cũ thoát (~10 giây)
    let mut first = false;
    let mut mutex: Option<HANDLE> = None;
    for _ in 0..tries {
        if let Some(h) = mutex.take() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
        }
        unsafe {
            match CreateMutexW(None, true, MUTEX_NAME) {
                Ok(h) => {
                    first = GetLastError() != ERROR_ALREADY_EXISTS;
                    mutex = Some(h);
                }
                Err(_) => first = false,
            }
        }
        if first {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if !first {
        // bản đang chạy ngầm: bảo nó mở Cài đặt
        unsafe {
            if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, SHOW_EVENT) {
                let _ = SetEvent(ev);
                return 0;
            }
        }
        show_already_running();
        return 0;
    }

    std::thread::spawn(ensure_autostart);
    http::install();
    // Bấm mở app (exe, shortcut, menu Start) thì hiện Cài đặt như app thường. Chỉ chạy ngầm khi Windows tự mở lúc
    // đăng nhập (--autostart) hoặc khi vừa tự cập nhật xong (--after-update).
    let background = has("--autostart") || has("--after-update");
    let code = run_app(has("--settings") || !background);
    let _ = mutex;
    code
}

fn show_already_running() {
    let r = msg_box(
        tr(
            "SngTrans đang chạy rồi.\n\nTìm biểu tượng ở khay hệ thống (góc phải thanh taskbar, có thể nằm trong mũi tên ^).\n\nBấm “Yes” để tắt hẳn bản đang chạy.",
            "SngTrans is already running.\n\nLook for its icon in the system tray (bottom-right of the taskbar, it may be under the ^ arrow).\n\nClick “Yes” to shut down the running copy.",
        ),
        "SngTrans",
        MB_YESNO | MB_ICONINFORMATION,
    );
    if r == IDYES {
        let res = native::kill_others();
        msg_box(
            match res {
                "ok" => tr("Đã tắt SngTrans. Mở lại app để dùng tiếp.", "SngTrans has been shut down. Open the app again to keep using it."),
                "none" => tr("Không tìm thấy bản đang chạy (có thể đã tắt).", "No running copy was found (it may already be closed)."),
                _ => tr(
                    "Không tắt được. Mở Task Manager, tìm SngTrans và bấm Kết thúc tác vụ.",
                    "Couldn't shut it down. Open Task Manager, find SngTrans and click End task.",
                ),
            },
            "SngTrans",
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// Tự bật "Chạy cùng Windows" ở lần đầu, sửa lại đường dẫn nếu exe đã đổi chỗ, và bỏ độ trễ ~10 giây
/// mà Windows áp cho app khởi động cùng máy. Người dùng đã tắt thì không bật lại.
fn ensure_autostart() {
    let Some(path) = native::exe_path() else { return };
    let want = native::autostart_command(&path); // máy đã bật từ bản cũ (chưa có --autostart) tự được sửa lại ở dưới
    if native::reg_get_dword(HKEY_CURRENT_USER, r"Software\SngTrans", "BootInit").is_none() {
        native::set_autostart(true);
        native::reg_set_dword(HKEY_CURRENT_USER, r"Software\SngTrans", "BootInit", 1);
        log::info("tự bật chạy cùng Windows lần đầu");
    }
    let Some(cur) = native::run_entry() else { return }; // đã tắt: để yên
    if !cur.eq_ignore_ascii_case(&want) {
        native::reg_set_string(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", "SngTrans", &want);
        log::info("đã sửa đường dẫn chạy cùng Windows");
    }
    let ser = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
    if native::reg_get_dword(HKEY_CURRENT_USER, ser, "StartupDelayInMSec") != Some(0) {
        native::reg_set_dword(HKEY_CURRENT_USER, ser, "StartupDelayInMSec", 0);
    }
}

fn run_app(open_flag: bool) -> i32 {
    let settings = Settings::new(None);
    i18n::set(&settings.ui_lang());
    let probe = Arc::new(CardProbe::default());
    let _ = SETTINGS.set(settings.clone());
    let _ = PROBE.set(probe.clone());

    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("SngTransMain");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(main_proc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("SngTrans"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None)
    };
    let hwnd = match hwnd {
        Ok(h) => h,
        Err(e) => {
            log::error("không tạo được cửa sổ chính", Some(&e));
            crash(&e.to_string());
            return 1;
        }
    };
    MAIN_HWND.store(hwnd.0 as usize as u64, Ordering::SeqCst);
    ui::set_main(hwnd);
    unsafe {
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::SeqCst);
    }

    // Hiện icon khay NGAY (rẻ) rồi mới dựng phần nặng, để người dùng thấy app đã lên.
    tray_add(hwnd);

    // Mở sẵn kết nối để lần dịch đầu không chậm: làm ở luồng nền và chờ có mạng (lúc vừa đăng nhập mạng thường chưa sẵn sàng).
    std::thread::spawn(|| {
        use std::net::ToSocketAddrs;
        for _ in 0..30 {
            if "translate.googleapis.com:443".to_socket_addrs().map(|mut a| a.next().is_some()).unwrap_or(false) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        translate::warm_up();
    });

    card::create(
        settings.clone(),
        probe.clone(),
        CardEvents {
            translate: Box::new(run_translate),
            speak: Box::new(|t, l| tts::speak(&t, &l)),
            copy: Box::new(copy_text),
            add: Box::new(add_vocab),
            hidden: Box::new(|| unsafe {
                SetTimer(Some(main_hwnd()), T_TRIM, 4000, None);
            }),
        },
    );

    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.hotkey_active = settings.hotkey();
        s.toggle_active = settings.toggle_hotkey();
    });

    watcher::start(
        settings.clone(),
        probe,
        Callbacks {
            text_selected: Box::new(|t, e| ui::post(move || on_selected(t, e))),
            outside_click: Box::new(|| ui::post(card::hide)),
            escape: Box::new(|| {
                ui::post(|| {
                    if card::is_visible() && !card::is_pinned() {
                        card::hide();
                    }
                })
            }),
        },
    );
    tts::on_failed(|msg| ui::post(move || balloon("SngTrans", &msg, true)));
    register_hotkeys(true);

    let ver = update::Version::current().short();
    if settings.first_run() {
        settings.update(|d| d.first_run = false);
        enable_boot_by_default();
        // hướng dẫn trước, đóng xong mới mở hộp Cài đặt
        ui::post(|| {
            show_guide_if_new();
            open_settings(true, None);
        });
    } else if open_flag {
        // người dùng tự mở app: nếu là phiên bản mới thì hướng dẫn trước (đóng xong mới tiếp), rồi hiện Cài đặt
        ui::post(|| {
            show_guide_if_new();
            open_settings(false, None);
        });
    } else {
        let mut shown = false;
        if settings.data().seen_guide != ver {
            ui::post(|| {
                show_guide_if_new();
            });
            shown = true;
        }
        if !shown {
            balloon(
                tr("SngTrans đang chạy", "SngTrans is running"),
                tr("Bôi đen chữ ở bất kỳ đâu để dịch. Bấm vào biểu tượng khay để cài đặt.", "Select text anywhere to translate it. Click the tray icon for settings."),
                false,
            );
        }
    }

    unsafe {
        SetTimer(Some(hwnd), T_TRIM, 30_000, None); // lần dọn RAM đầu: chờ 30 giây cho máy hết bận lúc khởi động
        SetTimer(Some(hwnd), T_IDLE, 90_000, None);
        SetTimer(Some(hwnd), T_UPD, 6 * 3600 * 1000, None); // 6 giờ kiểm tra cập nhật một lần
        SetTimer(Some(hwnd), T_FIRST_UPD, 20_000, None); // và một lần sau 20 giây khi mở máy
    }

    // mở app lần nữa (bấm đúp exe/shortcut) khi đang chạy ngầm -> hiện hộp Cài đặt
    unsafe {
        if let Ok(ev) = CreateEventW(None, false, false, SHOW_EVENT) {
            let raw = ev.0 as usize;
            std::thread::spawn(move || {
                let h = HANDLE(raw as *mut c_void);
                while WaitForSingleObject(h, INFINITE).0 == 0 {
                    ui::post(|| open_settings(false, None));
                }
            });
        }
    }

    // vòng lặp tin nhắn
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    quit();
    0
}

// ---------------------------------------------------------------- cửa sổ chính

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        ui::WM_RUN => {
            ui::drain();
            return LRESULT(0);
        }
        WM_HOTKEY => {
            match wparam.0 as i32 {
                HK_TRANSLATE => watcher::trigger_hotkey(),
                HK_TOGGLE => toggle_auto(),
                HK_QUIT => force_quit(),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_TRAY => {
            match (lparam.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP => open_settings(false, None),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(hwnd),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            match wparam.0 {
                T_TRIM => {
                    let _ = KillTimer(Some(hwnd), T_TRIM);
                    if !card::is_visible() {
                        native::trim_memory();
                    }
                }
                T_IDLE => {
                    if !in_use() {
                        native::trim_memory(); // định kỳ trả RAM nhàn rỗi về cho Windows
                    }
                }
                T_TRAY_RETRY => {
                    let tries = TRAY_TRIES.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut n = tray_data(hwnd);
                    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                    n.uCallbackMessage = WM_TRAY;
                    n.hIcon = load_icon();
                    fill(&mut n.szTip, "SngTrans");
                    let ok = Shell_NotifyIconW(NIM_ADD, &n).as_bool();
                    if ok || tries >= 120 {
                        let _ = KillTimer(Some(hwnd), T_TRAY_RETRY);
                        log::info(&format!("icon khay: {} sau {} lần thử", if ok { "đã gắn" } else { "bỏ cuộc" }, tries));
                    }
                }
                T_UPD => check_update(false),
                T_FIRST_UPD => {
                    let _ = KillTimer(Some(hwnd), T_FIRST_UPD);
                    check_update(false);
                }
                T_TOGGLE => {
                    let _ = KillTimer(Some(hwnd), T_TOGGLE);
                    let on = settings().auto();
                    log::info(&format!("tự dịch khi bôi đen: {} (phím tắt)", if on { "bật" } else { "tắt" }));
                    balloon(
                        "SngTrans",
                        if on {
                            tr("Đã BẬT tự dịch khi bôi đen.", "Auto-translate on selection is ON.")
                        } else {
                            tr("Đã TẮT tự dịch khi bôi đen.", "Auto-translate on selection is OFF.")
                        },
                        false,
                    );
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            settings().flush();
            return LRESULT(0);
        }
        _ => {
            let tc = TASKBAR_CREATED.load(Ordering::SeqCst);
            if tc != 0 && msg == tc {
                tray_add(hwnd); // Explorer khởi động lại: gắn lại icon khay
                return LRESULT(0);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ---------------------------------------------------------------- khay

fn fill(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().collect();
    let n = w.len().min(dst.len() - 1);
    dst[..n].copy_from_slice(&w[..n]);
    dst[n] = 0;
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    }
}

fn load_icon() -> HICON {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        LoadImageW(
            Some(hinst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default()
    }
}

fn tray_add(hwnd: HWND) {
    let mut n = tray_data(hwnd);
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = load_icon();
    fill(&mut n.szTip, "SngTrans");
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &n).as_bool() };
    // Lúc vừa đăng nhập, Explorer có thể chưa dựng xong khay: thử lại mỗi giây (tối đa ~2 phút)
    // thay vì để app chạy mà không có icon.
    if !ok {
        TRAY_TRIES.store(0, Ordering::SeqCst);
        unsafe {
            SetTimer(Some(hwnd), T_TRAY_RETRY, 1000, None);
        }
    }
}

fn tray_remove() {
    let n = tray_data(main_hwnd());
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &n);
    }
}

fn balloon(title: &str, text: &str, warning: bool) {
    let mut n = tray_data(main_hwnd());
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
    fill(&mut n.szInfoTitle, title);
    fill(&mut n.szInfo, text);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}

fn show_tray_menu(_hwnd: HWND) {
    let item = |text: &str, checked: bool, danger: bool| MenuItem { text: text.to_string(), checked, separator: false, danger };
    let items = vec![
        item(tr("Tự dịch", "Auto-translate"), settings().auto(), false),
        item(tr("Ghi chú", "Notes"), false, false),
        item(tr("Cài đặt", "Settings"), false, false),
        MenuItem { text: String::new(), checked: false, separator: true, danger: false },
        item(&format!("{} (v{})", tr("Cập nhật", "Update"), update::Version::current().short()), false, false),
        item(tr("Thoát", "Quit"), false, true),
    ];
    popup::open_menu(items, native::cursor_pos(), |i| match i {
        0 => {
            settings().update(|d| d.auto = !d.auto);
            settings_ui::sync_from_settings();
        }
        1 => open_settings(false, Some(VOCAB_PAGE)),
        2 => open_settings(false, None),
        4 => check_update(true),
        5 => force_quit(),
        _ => {}
    });
}

// ---------------------------------------------------------------- phím tắt

fn reg_hotkey(id: i32, spec: &str) -> bool {
    let Some((mods, vk)) = hotkey::try_parse(spec) else { return false };
    unsafe {
        RegisterHotKey(Some(main_hwnd()), id, HOT_KEY_MODIFIERS(mods | hotkey::MOD_NOREPEAT), vk).is_ok()
    }
}

fn unregister_all() {
    for id in [HK_TRANSLATE, HK_TOGGLE, HK_QUIT] {
        unsafe {
            let _ = UnregisterHotKey(Some(main_hwnd()), id);
        }
    }
}

fn register_hotkeys(announce: bool) {
    unregister_all();
    let s = settings();
    let pretty = |spec: &str| hotkey::pretty(spec).replace("  ", "");
    if !reg_hotkey(HK_TRANSLATE, &s.hotkey()) {
        log::info(&format!("không đăng ký được phím tắt {} (có thể đang bị app khác dùng)", s.hotkey()));
        if announce {
            let k = pretty(&s.hotkey());
            let msg = if i18n::is_en() {
                format!("The shortcut {} is in use by another app. Pick a different key in Settings.", k)
            } else {
                format!("Phím tắt {} đang bị app khác dùng. Đổi phím khác trong Cài đặt.", k)
            };
            balloon("SngTrans", &msg, true);
        }
    }
    if !reg_hotkey(HK_TOGGLE, &s.toggle_hotkey()) {
        log::info(&format!("không đăng ký được phím tắt bật/tắt tự dịch {} (có thể đang bị app khác dùng)", s.toggle_hotkey()));
        if announce {
            let k = pretty(&s.toggle_hotkey());
            let msg = if i18n::is_en() {
                format!("The auto-translate on/off shortcut {} is in use by another app. Pick a different key in Settings.", k)
            } else {
                format!("Phím bật/tắt tự dịch {} đang bị app khác dùng. Đổi phím khác trong Cài đặt.", k)
            };
            balloon("SngTrans", &msg, true);
        }
    }
    if !reg_hotkey(HK_QUIT, hotkey::FORCE_QUIT) {
        log::info("không đăng ký được phím tắt tắt hẳn");
    }
}

/// Bật/tắt "Tự dịch khi bôi đen" (phím tắt, mặc định Alt+2).
fn toggle_auto() {
    let s = settings();
    let on = !s.auto();
    s.update_deferred(|d| d.auto = on); // đổi tức thì trong bộ nhớ; ghi file dồn lại sau
    settings_ui::sync_from_settings();
    if !on && !card::is_pinned() {
        card::hide();
    }
    unsafe {
        SetTimer(Some(main_hwnd()), T_TOGGLE, 350, None); // bấm dồn: chỉ báo trạng thái cuối, sau khi người dùng ngừng bấm
    }
}

fn set_capturing(capturing: bool) {
    watcher::set_hotkey_paused(capturing);
    if capturing {
        unregister_all(); // để bấm phím mới không kích hoạt phím cũ
    } else {
        register_hotkeys(false);
    }
}

fn on_settings_changed() {
    let s = settings();
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let ch = s.hotkey() != st.hotkey_active || s.toggle_hotkey() != st.toggle_active;
        if ch {
            st.hotkey_active = s.hotkey();
            st.toggle_active = s.toggle_hotkey();
        }
        ch
    });
    if changed {
        register_hotkeys(true); // chỉ nạp lại khi đổi phím tắt
    }
}

// ---------------------------------------------------------------- hộp Cài đặt / hướng dẫn

fn enable_boot_by_default() {
    let ok = native::set_autostart(true);
    log::info(&format!("bật chạy cùng Windows mặc định -> {}", if ok { "ok" } else { "lỗi" }));
}

/// Hiện màn hướng dẫn đúng một lần cho mỗi phiên bản: lần đầu tải về hoặc sau khi cập nhật.
/// Đánh dấu "đã xem" ngay lúc hiện nên có tắt đột ngột cũng không hiện lại.
fn show_guide_if_new() -> bool {
    let cur = update::Version::current().short();
    let s = settings();
    let prev = s.data().seen_guide;
    if prev == cur {
        log::info(&format!("bỏ qua màn hướng dẫn: phiên bản {} đã xem rồi", cur));
        return false;
    }
    s.update(|d| d.seen_guide = cur.clone());
    // màn chào mừng tự vẽ (thẻ hai cột phím tắt + nút Tiếp tục); đóng xong hàm mới trả về
    if !welcome::show(&s.hotkey(), &s.toggle_hotkey()) {
        // không dựng được cửa sổ: bỏ dấu "đã xem" để lần mở sau thử lại, đừng để người dùng không bao giờ thấy hướng dẫn
        log::error("không hiện được màn hướng dẫn, sẽ thử lại lần mở sau", None);
        s.update(|d| d.seen_guide = prev.clone());
        return false;
    }
    unsafe {
        SetTimer(Some(main_hwnd()), T_TRIM, 4000, None);
    }
    true
}

fn open_settings(welcome: bool, page: Option<usize>) {
    SETTINGS_OPEN.store(true, Ordering::SeqCst);
    settings_ui::open(
        settings(),
        SettingsEvents {
            changed: Box::new(on_settings_changed),
            speak: Box::new(|t, l| tts::speak(&t, &l)),
            capturing: Box::new(set_capturing),
            closed: Box::new(|| {
                SETTINGS_OPEN.store(false, Ordering::SeqCst);
                set_capturing(false);
                unsafe {
                    SetTimer(Some(main_hwnd()), T_TRIM, 4000, None);
                }
            }),
        },
        welcome,
        page,
    );
}

// ---------------------------------------------------------------- dịch

fn on_selected(text: String, exe: String) {
    let now = native::tick_ms();
    let repeat = ST.with(|s| {
        let s = s.borrow();
        card::is_visible() && s.text == text && s.exe == exe && now - s.shown_at < 1500
    });
    if repeat {
        card::bring_to_top(); // bấm lặp cùng đoạn chữ: chỉ đưa thẻ lên trên, khỏi dịch lại
        return;
    }
    log::info(&format!("hiện thẻ cho {} ký tự từ {}", text.chars().count(), exe));
    let anchor = native::cursor_pos();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.shown_at = now;
        s.text = text.clone();
        s.exe = exe;
    });
    run_translate(None); // gửi yêu cầu mạng trước, dựng thẻ trong lúc chờ
    card::present(&text, anchor);
}

fn run_translate(manual: Option<(String, String)>) {
    let rid = RID.fetch_add(1, Ordering::SeqCst) + 1;
    CURRENT.store(rid, Ordering::SeqCst);
    let text = ST.with(|s| s.borrow().text.clone());
    let s = settings().data();
    std::thread::spawn(move || {
        let m = manual.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
        match translate::translate(&text, &s.native, &s.foreign, s.smart, m) {
            Ok(r) => {
                log::info(&format!("dịch xong {} ký tự -> {}", text.chars().count(), r.tl));
                ui::post(move || {
                    if rid == CURRENT.load(Ordering::SeqCst) && card::is_visible() {
                        card::show_result(&r);
                    }
                });
            }
            Err(e) => {
                log::error(&format!("dịch lỗi: {}", e), None);
                let msg = translate::friendly_error(&e);
                ui::post(move || {
                    if rid == CURRENT.load(Ordering::SeqCst) && card::is_visible() {
                        card::show_error(&msg);
                    }
                });
            }
        }
    });
}

fn copy_text(t: String) {
    if !native::set_clipboard_text(&t) {
        log::error("không chép được vào clipboard", None);
    }
}

fn add_vocab() {
    let Some(r) = card::result() else { return };
    let text = ST.with(|s| s.borrow().text.clone());
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    settings().add_vocab(VocabItem { text, translation: r.translation, source: r.detected, ts });
    card::mark_added();
}

// ---------------------------------------------------------------- cập nhật

/// Tự cập nhật, không hỏi. manual = true khi bấm "Cập nhật" ở menu khay.
fn check_update(manual: bool) {
    if CHECKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let r = (|| {
            if update::repo().is_none() {
                if manual {
                    let p = crate::settings::data_dir().join("update-repo.txt");
                    ui::post(move || {
                        msg_box(
                            &if i18n::is_en() {
                                format!("No update source is configured.\n\nCreate this file:\n{}\nand write  owner/repo  in it (e.g. abc/SngTrans) or paste the project's GitHub link.", p.display())
                            } else {
                                format!("Chưa cấu hình nơi lấy bản cập nhật.\n\nTạo file:\n{}\nvà ghi vào đó  chủ/tên-kho  (ví dụ: abc/SngTrans) hoặc dán link GitHub của dự án.", p.display())
                            },
                            "SngTrans", MB_OK | MB_ICONINFORMATION,
                        );
                    });
                }
                return;
            }
            let info = match updater::check() {
                Ok(Some(i)) => i,
                Ok(None) => {
                    if manual {
                        ui::post(|| balloon("SngTrans", tr("Bạn đang dùng bản mới nhất.", "You're on the latest version."), false));
                    }
                    return;
                }
                Err(e) => {
                    log::info(&format!("kiểm tra cập nhật lỗi: {}", e));
                    if manual {
                        ui::post(|| balloon("SngTrans", tr("Không kiểm tra được cập nhật. Kiểm tra kết nối mạng.", "Couldn't check for updates. Check your internet connection."), true));
                    }
                    return;
                }
            };
            if !manual && *FAILED_TAG.lock().unwrap() == info.tag {
                return; // tự cài bản này đã lỗi một lần: đừng thử lại liên tục
            }
            if info.asset_url.is_some() {
                // Chờ lúc không dùng app rồi mới cài, tránh làm mất thẻ dịch hoặc cài đặt đang mở.
                while in_use() {
                    std::thread::sleep(Duration::from_secs(15));
                }
                log::info(&format!("tự cập nhật {} -> {}", update::Version::current().short(), info.version.short()));
                if updater::apply(&info) {
                    ui::post(|| {
                        watcher::stop();
                        tray_remove();
                        settings().flush();
                        std::process::exit(0); // bản mới đã được mở
                    });
                    return;
                }
                *FAILED_TAG.lock().unwrap() = info.tag.clone();
                log::info("tự cập nhật không thành công (tải lỗi, thiếu hoặc sai SHA256)");
                if !manual {
                    return; // chạy ngầm: im lặng, lần sau thử bản khác
                }
            }
            if manual {
                updater::open_url(&info.page_url); // chỉ mở trình duyệt khi người dùng tự bấm
            }
        })();
        let _ = r;
        CHECKING.store(false, Ordering::SeqCst);
    });
}

// ---------------------------------------------------------------- thoát

fn quit() {
    settings().flush();
    watcher::stop();
    unregister_all();
    tray_remove();
}

/// Kết thúc tác vụ: dừng ngay, không chờ đóng từng cửa sổ.
fn force_quit() {
    log::info("tắt hẳn (kết thúc tác vụ)");
    settings().flush();
    watcher::stop();
    tray_remove();
    std::process::exit(0);
}

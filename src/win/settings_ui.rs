//! Hộp Cài đặt kiểu Windows 11 nền sáng, vẽ tay giống bản cũ: thanh bên (Cài đặt / Ghi chú / Thông tin),
//! các thẻ trắng bo góc có biểu tượng, công tắc bật/tắt, ô phím tắt. Mọi thứ vẽ vào một cửa sổ (GDI + GDI+),
//! trừ ô gõ tìm kiếm là điều khiển EDIT thật để có sẵn con trỏ gõ, chọn, dán...

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_OVERWRITEPROMPT, OPENFILENAMEW};
use windows::Win32::UI::Controls::EM_SETCUEBANNER;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::gfx::{self, rect as rc};
use super::tips::Tips;
use super::{anim, native, popup};
use crate::i18n::{self, tr};
use crate::settings::{Settings, SettingsData, VocabItem, DEFAULT_HOTKEY, DEFAULT_TOGGLE_HOTKEY};
use crate::{hotkey, langs, update};

// ---------------------------------------------------------------- màu (bảng sáng kiểu Windows 11, 0xRRGGBB)
const BG: u32 = 0xF3F3F3;
const CARD: u32 = 0xFFFFFF;
const BORDER: u32 = 0xE3E3E3;
const NAV_SEL: u32 = 0xE6E6E6;
const NAV_HOVER: u32 = 0xEBEBEB;
const TEXT: u32 = 0x1B1B1B;
const SUB: u32 = 0x5F5F5F;
const MUTED: u32 = 0x8A8A8A;
const ACCENT: u32 = 0x0F6CBD;
const ACCENT_HOVER: u32 = 0x115EA3;
const FIELD: u32 = 0xFBFBFB;
const FIELD_HOVER: u32 = 0xF0F0F0;
const FIELD_BORDER: u32 = 0xD1D1D1;
const DANGER: u32 = 0xC42B1C;
const DANGER_BACK: u32 = 0xFDE7E9;
const INFO: u32 = 0xEAF3FC;
const INFO_BORDER: u32 = 0xC4DCF2;
const OK: u32 = 0x0F7B0F;

// ---------------------------------------------------------------- biểu tượng (Segoe Fluent Icons / MDL2)
const G_SETTINGS: &str = "\u{E713}";
const G_NOTE: &str = "\u{E736}";
const G_MAIL: &str = "\u{E715}";
const G_LINK: &str = "\u{E8A7}";
const G_GLOBE: &str = "\u{E774}";
const G_CURSOR: &str = "\u{E8B3}";
const G_SWAP: &str = "\u{E8AB}";
const G_KEYBOARD: &str = "\u{E765}";
const G_PLAY: &str = "\u{E768}";
const G_EDIT: &str = "\u{E70F}";
const G_INFO: &str = "\u{E946}";
const G_HELP: &str = "\u{E9CE}";
const G_VOLUME: &str = "\u{E767}";
const G_COPY: &str = "\u{E8C8}";
const G_CHECK: &str = "\u{E73E}";
const G_DELETE: &str = "\u{E74D}";
const G_CHEVRON: &str = "\u{E70D}";
const G_EXPORT: &str = "\u{E896}";
const G_THEME: &str = "\u{E706}";

fn page_title(i: usize) -> &'static str {
    match i {
        0 => tr("Cài đặt", "Settings"),
        1 => tr("Ghi chú", "Notes"),
        _ => tr("Thông tin", "About"),
    }
}
const SUPPORT_EMAIL: &str = "seangogroup@gmail.com";
const AUTHOR: &str = "H.N. Tấn Hải";
const WM_MOUSELEAVE: u32 = 0x02A3;
const ID_SEARCH: i32 = 160;
const T_VOCAB: usize = 1;
const T_COPY: usize = 2;
const EN_CHANGE: u32 = 0x0300;
const EN_SETFOCUS: u32 = 0x0100;
const EN_KILLFOCUS: u32 = 0x0200;

/// Sự kiện hộp Cài đặt gửi ra ngoài.
pub struct Events {
    pub changed: Box<dyn Fn()>,
    pub capturing: Box<dyn Fn(bool)>,
    pub closed: Box<dyn Fn()>,
    pub speak: Box<dyn Fn(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Nav(usize),
    Guide,
    GuideRow,  // hàng "Hướng dẫn sử dụng" trong trang Thông tin
    CopyEmail, // nút chép email hỗ trợ
    Done,
    Native,
    Foreign,
    Swap,
    ResetLang,
    Theme(u8), // 0 tối, 1 sáng, 2 tím, 3 xanh đêm
    UiLang(u8), // chỉ số trong `i18n::ALL` (0 Tiếng Việt, 1 English)
    Toggle(u8), // 0 tự dịch, 1 tự đảo chiều, 2 chỉ chữ I, 3 chạy cùng Windows
    Key(u8),    // 0 phím dịch, 1 phím bật/tắt
    Export,
    ClearAll,
    Speak(usize),
    Copy(usize),
    Del(usize),
    Search,
}

enum Act {
    PickLang(bool),
    Export,
    ClearAll,
    Changed(bool), // true = xoá bộ nhớ đệm dịch (đổi ngôn ngữ)
    Guide,
    Close,
    Speak(String, String),
    CopyText(String),
    BootFailed,
    Capture(bool),
}

struct Dlg {
    hwnd: HWND,
    settings: Arc<Settings>,
    s: f32,
    welcome: bool,
    page: usize,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    tracking: bool,
    hits: Vec<(Hit, RECT)>,
    scroll: [i32; 3],
    content_h: [i32; 3],
    capture: Option<u8>,
    hint: String,
    boot: bool,
    edit: HWND,
    edit_brush: HBRUSH,
    /// Tổng số ghi chú (chỉ giữ con số này; danh sách đầy đủ bị bỏ ngay sau khi lọc để không chiếm RAM lúc hộp còn mở).
    vocab_total: usize,
    shown: Vec<VocabItem>,
    vocab_stamp: (u128, u64),
    copied_ts: Option<i64>,
    email_copied: bool,
    min_outer: (i32, i32),
    tips: Tips,
}

thread_local! {
    static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Option<Rc<Events>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Dlg) -> R) -> Option<R> {
    DLG.with(|d| d.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn events() -> Option<Rc<Events>> {
    EVENTS.with(|e| e.borrow().clone())
}

pub fn is_open() -> bool {
    DLG.with(|d| d.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn hwnd() -> HWND {
    with(|d| d.hwnd).unwrap_or_default()
}

pub fn show_page(i: usize) {
    with(|d| d.show_page(i.min(2)));
}

/// Cập nhật các ô theo cài đặt hiện tại (khi đổi bằng phím tắt hoặc menu khay).
pub fn sync_from_settings() {
    with(|d| {
        d.boot = native::is_autostart();
        d.repaint();
    });
}

pub fn close() {
    let h = hwnd();
    if !h.0.is_null() {
        anim::destroy(h);
    }
}

/// Mở hộp Cài đặt (đang mở rồi thì đưa lên trước).
pub fn open(settings: Arc<Settings>, ev: Events, welcome: bool, page: Option<usize>) {
    if let Some(h) = with(|d| d.hwnd) {
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = ShowWindow(h, SW_SHOW);
        }
        if let Some(p) = page {
            show_page(p);
        }
        native::force_foreground(h);
        return;
    }
    EVENTS.with(|e| *e.borrow_mut() = Some(Rc::new(ev)));
    create(settings, welcome, page.unwrap_or(0));
}

fn client_for(s: f32, wa: (i32, i32, i32, i32)) -> (i32, i32) {
    let px = |v: f32| (v * s).round() as i32;
    let (ww, wh) = (wa.2 - wa.0, wa.3 - wa.1);
    (px(700.0).min(px(580.0).max(ww - px(60.0))), px(400.0).max(px(440.0).min(wh - px(100.0))))
}

fn create(settings: Arc<Settings>, welcome: bool, page: usize) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let (cx, cy) = native::cursor_pos();
        let dpi = native::dpi_at(cx, cy);
        let s = dpi as f32 / 96.0;
        let class = w!("SngTransSettings");
        let icon = LoadImageW(Some(hinst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: icon,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let wa = native::work_area_at(cx, cy);
        let (cw, ch) = client_for(s, wa);
        let outer = |w: i32, h: i32| {
            let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
            let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
            (r.right - r.left, r.bottom - r.top)
        };
        let (wx, wy) = outer(cw, ch);
        let min_outer = outer((580.0 * s).round() as i32, (400.0 * s).round() as i32);
        let x = wa.0 + ((wa.2 - wa.0) - wx) / 2;
        let y = wa.1 + ((wa.3 - wa.1) - wy) / 2;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0), class, w!("SngTrans"), style, x, y, wx, wy, None, None, Some(hinst.into()), None,
        )
        .expect("không tạo được hộp Cài đặt");
        native::set_light_titlebar(hwnd, gfx::bgr(BG), gfx::bgr(TEXT));

        // ô gõ tìm kiếm (chỉ hiện ở trang Ghi chú)
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_CHILD | WINDOW_STYLE(0x0080 /* ES_AUTOHSCROLL */),
            0, 0, 10, 10, Some(hwnd), Some(HMENU(ID_SEARCH as isize as *mut c_void)), Some(hinst.into()), None,
        )
        .unwrap_or_default();
        set_search_cue(edit);

        let mut d = Dlg {
            hwnd, settings, s, welcome, page: 0, hover: None, pressed: None, tracking: false, hits: Vec::new(),
            scroll: [0; 3], content_h: [0; 3], capture: None, hint: String::new(), boot: native::is_autostart(),
            edit, edit_brush: CreateSolidBrush(gfx::colorref(FIELD)), vocab_total: 0, shown: Vec::new(),
            vocab_stamp: (0, 0), copied_ts: None, email_copied: false, min_outer,
            tips: Tips::new(hwnd, (320.0 * s).round() as i32),
        };
        d.show_page(page.min(2)); // trang Ghi chú tự đọc danh sách trong show_page; các trang khác không cần đọc file ghi chú
        DLG.with(|x| *x.borrow_mut() = Some(d));
        with(|d| {
            d.place_edit();
            d.rebuild_tips();
        });
        SetTimer(Some(hwnd), T_VOCAB, 1000, None);
        anim::show(hwnd, SW_SHOW, (10.0 * s).round() as i32);
        native::force_foreground(hwnd);
    }
}

/// Chữ mờ trong ô tìm ghi chú (đặt lại khi đổi ngôn ngữ giao diện).
fn set_search_cue(edit: HWND) {
    let cue = native::to_wide(tr("Tìm trong ghi chú…", "Search notes…"));
    unsafe {
        SendMessageW(edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.as_ptr() as isize)));
    }
}

// ---------------------------------------------------------------- bố cục khung

struct Geo {
    logo: RECT,
    brand: RECT,
    nav: [RECT; 3],
    link: RECT,
    title: RECT,
    done: RECT,
    area: RECT,
    /// Vùng cuộn của trang hiện tại (trang Ghi chú chừa chỗ cho ô tìm kiếm và hàng công cụ).
    view: RECT,
    search: RECT,
    tools_y: i32,
}

impl Dlg {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn client(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        (r.right - r.left, r.bottom - r.top)
    }

    fn geo(&self, hdc: HDC, w: i32, h: i32) -> Geo {
        let px = |v: f32| self.px(v);
        let side_w = px(160.0);
        let logo = px(32.0);
        let brand_f = gfx::ui(px(16.0), true, false);
        let bh = gfx::line_height(hdc, brand_f) + 2;
        let nav_top = px(20.0) + logo + px(22.0);
        let item_h = px(36.0);
        let item = |i: i32| rc(px(10.0), nav_top + i * (item_h + px(2.0)), side_w - px(20.0), item_h);
        let cx = side_w + px(8.0);
        let right = px(20.0);
        let title_f = gfx::ui(px(22.0), true, false);
        let th = gfx::line_height(hdc, title_f) + 2;
        let (btn_w, btn_h) = (px(96.0), px(32.0));
        let by = h - px(16.0) - btn_h;
        let py = px(20.0) + th + px(16.0);
        let area = rc(cx, py, (w - cx - right).max(100), (by - px(14.0) - py).max(100));
        let search = rc(area.left, area.top, area.right - area.left, px(40.0));
        let tools_y = area.top + px(40.0) + px(8.0);
        let view = if self.page == 1 {
            let ly = px(40.0) + px(8.0) + px(30.0) + px(6.0);
            rc(area.left, area.top + ly, area.right - area.left, ((area.bottom - area.top) - ly).max(50))
        } else {
            area
        };
        Geo {
            logo: rc(px(20.0), px(20.0), logo, logo),
            brand: rc(px(20.0) + logo + px(10.0), px(20.0) + (logo - bh) / 2, (side_w - px(20.0) - logo - px(14.0)).max(10), bh),
            nav: [item(0), item(1), item(2)],
            link: item(3),
            title: rc(cx, px(20.0), (w - cx - right).max(10), th),
            done: rc(w - right - btn_w, by, btn_w, btn_h),
            area,
            view,
            search,
            tools_y,
        }
    }

    /// Chú thích cho mục "Hướng dẫn" ở thanh bên.
    fn rebuild_tips(&mut self) {
        let (w, h) = self.client();
        let hdc = unsafe { GetDC(Some(self.hwnd)) };
        let g = self.geo(hdc, w, h);
        unsafe {
            ReleaseDC(Some(self.hwnd), hdc);
        }
        self.tips.clear();
        self.tips.add(g.link, tr("Mở trang hướng dẫn sử dụng trên web.", "Open the user guide on the web."));
    }

    /// Đặt ô gõ tìm kiếm vào đúng chỗ trong khung tìm kiếm (hoặc ẩn đi nếu không ở trang Ghi chú).
    fn place_edit(&self) {
        unsafe {
            if self.page != 1 {
                let _ = ShowWindow(self.edit, SW_HIDE);
                return;
            }
            let (w, h) = self.client();
            let hdc = GetDC(Some(self.hwnd));
            let g = self.geo(hdc, w, h);
            let f = gfx::ui(self.px(14.0), false, false);
            let eh = gfx::line_height(hdc, f);
            ReleaseDC(Some(self.hwnd), hdc);
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
            let sr = g.search;
            let ex = sr.left + self.px(12.0);
            let ey = sr.top + ((sr.bottom - sr.top) - eh) / 2;
            let _ = SetWindowPos(self.edit, None, ex, ey, (sr.right - sr.left - self.px(24.0)).max(10), eh, SWP_NOZORDER | SWP_SHOWWINDOW);
        }
    }

    fn show_page(&mut self, i: usize) {
        self.page = i;
        self.hover = None;
        if i == 1 {
            self.refresh_vocab(true);
        }
        self.place_edit();
        self.repaint();
    }

    /// Làm mới những chữ không tự vẽ lại: chữ mờ của ô tìm và các chú thích; rồi vẽ lại cả hộp.
    fn apply_ui_lang(&mut self) {
        set_search_cue(self.edit);
        self.rebuild_tips();
        self.repaint();
    }

    fn read_search(&self) -> String {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(self.edit, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn refresh_vocab(&mut self, force: bool) {
        let stamp = self.settings.vocab_stamp();
        if !force && stamp == self.vocab_stamp {
            return;
        }
        self.vocab_stamp = stamp;
        let all = self.settings.vocab();
        self.vocab_total = all.len();
        let q = langs::plain(self.read_search().trim());
        self.shown = all
            .iter()
            .filter(|v| q.is_empty() || langs::plain(&v.text).contains(&q) || langs::plain(&v.translation).contains(&q))
            .take(150)
            .cloned()
            .collect();
        self.repaint();
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|(h, _)| *h)
    }

    fn max_scroll(&self, view_h: i32) -> i32 {
        (self.content_h[self.page] - view_h).max(0)
    }
}

// ---------------------------------------------------------------- vẽ

/// Bút vẽ có độ dời (để vẽ nội dung cuộn theo toạ độ nội dung) và ghi lại vùng bấm.
struct Ctx {
    hdc: HDC,
    s: f32,
    ox: i32,
    oy: i32,
    clip: Option<RECT>,
    hits: Vec<(Hit, RECT)>,
    hover: Option<Hit>,
}

impl Ctx {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    fn font(&self, px: f32, bold: bool, italic: bool) -> HFONT {
        gfx::ui(self.px(px), bold, italic)
    }
    fn fill(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        gfx::fill_round(self.hdc, x + self.ox, y + self.oy, w, h, r, color);
    }
    fn stroke(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32, width: f32) {
        gfx::stroke_round(self.hdc, x + self.ox, y + self.oy, w, h, r, color, width);
    }
    fn text(&self, t: &str, x: i32, y: i32, w: i32, h: i32, f: HFONT, color: u32, flags: DRAW_TEXT_FORMAT) {
        gfx::draw_text(self.hdc, t, rc(x + self.ox, y + self.oy, w, h), f, color, flags);
    }
    fn glyph(&self, g: &str, x: i32, y: i32, w: i32, h: i32, px: f32, color: u32) {
        gfx::draw_text(
            self.hdc, g, rc(x + self.ox, y + self.oy, w, h), gfx::icon(self.px(px)), color,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    fn text_h(&self, t: &str, px: f32, bold: bool, width: i32) -> i32 {
        let f = self.font(px, bold, false);
        gfx::measure(self.hdc, t, f, width.max(10)).1.max(gfx::line_height(self.hdc, f)) + 1
    }
    fn text_w(&self, t: &str, px: f32, bold: bool) -> i32 {
        gfx::measure(self.hdc, t, self.font(px, bold, false), 0).0
    }
    fn hovered(&self, h: Hit) -> bool {
        self.hover == Some(h)
    }
    /// Ghi vùng bấm (toạ độ nội dung), cắt theo vùng nhìn thấy.
    fn hit(&mut self, h: Hit, x: i32, y: i32, w: i32, hh: i32) {
        let mut r = rc(x + self.ox, y + self.oy, w, hh);
        if let Some(c) = self.clip {
            r.left = r.left.max(c.left);
            r.top = r.top.max(c.top);
            r.right = r.right.min(c.right);
            r.bottom = r.bottom.min(c.bottom);
        }
        if r.right > r.left && r.bottom > r.top {
            self.hits.push((h, r));
        }
    }
    fn card(&self, x: i32, y: i32, w: i32, h: i32) {
        self.fill(x, y, w, h, self.px(8.0), CARD);
        self.stroke(x, y, w, h, self.px(8.0), BORDER, 1.0);
    }
    fn card_icon(&self, g: &str, cy: i32) {
        self.glyph(g, self.px(16.0), cy - self.px(14.0), self.px(26.0), self.px(28.0), 18.0, ACCENT);
    }
    fn label(&self, t: &str, x: i32, y: i32, w: i32, h: i32, px: f32, bold: bool, color: u32) {
        self.text(t, x, y, w, h, self.font(px, bold, false), color, DRAW_TEXT_FORMAT(DT_LEFT.0 | DT_TOP.0 | DT_WORDBREAK.0 | DT_NOPREFIX.0));
    }
}

/// Một hàng cài đặt: thẻ + biểu tượng + tiêu đề/mô tả. Trả về (cao, x, y của vùng điều khiển bên phải).
fn setting_row(c: &Ctx, y: i32, cw: i32, glyph: &str, title: &str, sub: &str, rw: i32, rh: i32) -> (i32, i32, i32) {
    let (pad_l, pad_r, vpad) = (c.px(50.0), c.px(14.0), c.px(10.0));
    let text_w = (cw - pad_l - pad_r - rw - c.px(16.0)).max(c.px(80.0));
    let th = c.text_h(title, 14.0, false, text_w);
    let sh = if sub.is_empty() { 0 } else { c.text_h(sub, 12.0, false, text_w) };
    let text_h = th + if sh > 0 { sh + c.px(1.0) } else { 0 };
    let h = (text_h.max(rh) + 2 * vpad).max(c.px(52.0));
    c.card(0, y, cw, h);
    c.card_icon(glyph, y + h / 2);
    let ty = y + (h - text_h) / 2;
    c.label(title, pad_l, ty, text_w, th, 14.0, false, TEXT);
    if sh > 0 {
        c.label(sub, pad_l, ty + th + c.px(1.0), text_w, sh, 12.0, false, SUB);
    }
    (h, cw - pad_r - rw, y + (h - rh) / 2)
}

fn toggle(c: &mut Ctx, x: i32, y: i32, on: bool, id: Hit) {
    let (w, h) = (c.px(40.0), c.px(20.0));
    if on {
        c.fill(x, y, w, h, h / 2, ACCENT);
    } else {
        c.fill(x, y, w, h, h / 2, FIELD);
        c.stroke(x, y, w, h, h / 2, 0x8A8A8A, 1.0);
    }
    let m = c.px(4.0);
    let d = h - c.px(8.0);
    let kx = if on { x + w - d - m } else { x + m };
    gfx::fill_ellipse(c.hdc, kx + c.ox, y + m + c.oy, d, d, if on { 0xFFFFFF } else { 0x5C5C5C });
    c.hit(id, x, y, w, h);
}

fn hotkey_box(c: &mut Ctx, d: &Dlg, x: i32, y: i32, w: i32, h: i32, idx: u8, spec: &str) {
    let id = Hit::Key(idx);
    let cap = d.capture == Some(idx);
    c.fill(x, y, w, h, c.px(6.0), if c.hovered(id) { FIELD_HOVER } else { FIELD });
    c.stroke(x, y, w, h, c.px(6.0), if cap { ACCENT } else { FIELD_BORDER }, if cap { 1.5 } else { 1.0 });
    let text = if cap {
        if d.hint.is_empty() { tr("Nhấn phím mới… (Esc: huỷ)", "Press a new key… (Esc: cancel)").to_string() } else { d.hint.clone() }
    } else {
        hotkey::pretty(spec)
    };
    let bw = w - c.px(16.0);
    let mut px = 13.0f32;
    while px > 10.0 && gfx::measure(c.hdc, &text, c.font(px, false, false), 0).0 > bw {
        px -= 0.5;
    }
    let f = gfx::ui((px * c.s).round() as i32, false, false);
    c.text(&text, x + c.px(8.0), y, bw, h, f, if cap { ACCENT } else { TEXT },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    c.hit(id, x, y, w, h);
}

/// Công tắc nhiều ngăn (chọn một): `n` ngăn, nhãn ngăn i lấy từ `label(i)`, bấm ngăn i thì ghi vùng bấm `hit(i)`.
fn segmented(c: &mut Ctx, x: i32, y: i32, w: i32, h: i32, n: usize, label: impl Fn(usize) -> &'static str, current: usize, hit: fn(u8) -> Hit) {
    let r = c.px(6.0);
    c.fill(x, y, w, h, r, FIELD);
    c.stroke(x, y, w, h, r, FIELD_BORDER, 1.0);
    let seg = w / n.max(1) as i32;
    for i in 0..n {
        let sx = x + i as i32 * seg;
        let sel = current == i;
        let id = hit(i as u8);
        if sel {
            c.fill(sx + c.px(2.0), y + c.px(2.0), seg - c.px(4.0), h - c.px(4.0), r - c.px(1.0), ACCENT);
        } else if c.hovered(id) {
            c.fill(sx + c.px(2.0), y + c.px(2.0), seg - c.px(4.0), h - c.px(4.0), r - c.px(1.0), FIELD_HOVER);
        }
        c.text(label(i), sx, y, seg, h, c.font(13.0, false, false), if sel { 0xFFFFFF } else { TEXT },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        c.hit(id, sx, y, seg, h);
    }
}

/// Chọn giao diện thẻ: Tối | Sáng | Tím | Xanh.
fn theme_switch(c: &mut Ctx, x: i32, y: i32, w: i32, h: i32, current: u8) {
    let names = [tr("Tối", "Dark"), tr("Sáng", "Light"), tr("Tím", "Purple"), tr("Xanh", "Navy")];
    segmented(c, x, y, w, h, names.len(), |i| names[i], current as usize, Hit::Theme);
}

/// Chọn ngôn ngữ của app: Tiếng Việt | English (tên mỗi ngôn ngữ viết bằng chính nó).
fn ui_lang_switch(c: &mut Ctx, x: i32, y: i32, w: i32, h: i32, current: &str) {
    let cur = i18n::ALL.iter().position(|(code, _)| *code == current).unwrap_or(0);
    segmented(c, x, y, w, h, i18n::ALL.len(), |i| i18n::ALL[i].1, cur, Hit::UiLang);
}

fn pill(c: &mut Ctx, x: i32, y: i32, w: i32, h: i32, name: &str, id: Hit) {
    c.fill(x, y, w, h, c.px(6.0), if c.hovered(id) { FIELD_HOVER } else { FIELD });
    c.stroke(x, y, w, h, c.px(6.0), FIELD_BORDER, 1.0);
    c.text(name, x + c.px(12.0), y, (w - c.px(12.0) - c.px(28.0)).max(1), h, c.font(13.0, false, false), TEXT,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    c.glyph(G_CHEVRON, w + x - c.px(23.0), y, c.px(14.0), h, 11.0, SUB);
    c.hit(id, x, y, w, h);
}

fn icon_btn(c: &mut Ctx, x: i32, y: i32, size: i32, glyph: &str, px: f32, id: Hit, fore: u32, hover_fore: u32, hover_back: u32) {
    let hov = c.hovered(id);
    if hov {
        c.fill(x, y, size, size, c.px(6.0), hover_back);
    }
    c.glyph(glyph, x, y, size, size, px, if hov { hover_fore } else { fore });
    c.hit(id, x, y, size, size);
}

fn info_box(c: &Ctx, y: i32, cw: i32) -> i32 {
    let (pad_l, pad_r, v) = (c.px(54.0), c.px(16.0), c.px(12.0));
    let tw = cw - pad_l - pad_r;
    let sub = tr(
        "Chọn ngôn ngữ bên dưới (mặc định Việt ↔ Anh), rồi bôi đen chữ ở bất kỳ đâu để dịch.",
        "Pick your languages below (default Vietnamese ↔ English), then select text anywhere to translate it.",
    );
    let welcome = tr("Chào mừng bạn!", "Welcome!");
    let ah = c.text_h(welcome, 14.0, true, tw);
    let bh = c.text_h(sub, 13.0, false, tw);
    let h = v * 2 + ah + bh + c.px(2.0);
    c.fill(0, y, cw, h, c.px(8.0), INFO);
    c.stroke(0, y, cw, h, c.px(8.0), INFO_BORDER, 1.0);
    c.glyph(G_INFO, c.px(16.0), y + c.px(10.0), c.px(26.0), c.px(28.0), 18.0, ACCENT);
    c.label(welcome, pad_l, y + v, tw, ah, 14.0, true, TEXT);
    c.label(sub, pad_l, y + v + ah + c.px(2.0), tw, bh, 13.0, false, SUB);
    h
}

/// Tên ngôn ngữ để hiện trên viên chọn; mã lạ thì hiện mã viết hoa. Không cấp phát khi mã hợp lệ (hàm vẽ chạy mỗi lần rê chuột).
fn lang_label(code: &str) -> std::borrow::Cow<'static, str> {
    match langs::name_ref(code) {
        Some(n) => std::borrow::Cow::Borrowed(n),
        None => std::borrow::Cow::Owned(code.to_uppercase()),
    }
}

fn lang_row(c: &mut Ctx, data: &SettingsData, y: i32, cw: i32) -> i32 {
    let (pad_l, pad_r, vpad) = (c.px(50.0), c.px(14.0), c.px(10.0));
    let (pw, sw, ph, gap) = (c.px(108.0), c.px(28.0), c.px(30.0), c.px(4.0));
    let ctl_w = pw + gap + sw + gap + pw;
    let mut text_w = cw - pad_l - pad_r - ctl_w - c.px(16.0);
    let stacked = text_w < c.px(150.0);
    if stacked {
        text_w = cw - pad_l - pad_r;
    }
    let (title, sub) = (tr("Ngôn ngữ", "Languages"), tr("Tiếng mẹ đẻ và ngoại ngữ", "Native and foreign language"));
    let th = c.text_h(title, 14.0, false, text_w);
    let sh = c.text_h(sub, 12.0, false, text_w);
    let text_h = th + sh + c.px(1.0);
    let (mut h, ctl_y, ctl_x, icon_cy, title_y);
    if !stacked {
        let block = text_h.max(ph);
        title_y = y + vpad + (block - text_h) / 2;
        ctl_y = y + vpad + (block - ph) / 2;
        ctl_x = cw - pad_r - ctl_w;
        h = vpad + block + vpad;
        icon_cy = y + vpad + block / 2;
    } else {
        title_y = y + vpad;
        ctl_y = y + vpad + text_h + c.px(10.0);
        ctl_x = pad_l;
        h = ctl_y - y + ph + vpad;
        icon_cy = y + vpad + text_h / 2;
    }
    let custom = data.native != "vi" || data.foreign != "en";
    let reset_y = y + h - vpad + c.px(2.0);
    if custom {
        h = reset_y - y + c.px(22.0) + c.px(10.0);
    }
    c.card(0, y, cw, h);
    c.card_icon(G_GLOBE, icon_cy);
    c.label(title, pad_l, title_y, text_w, th, 14.0, false, TEXT);
    c.label(sub, pad_l, title_y + th + c.px(1.0), text_w, sh, 12.0, false, SUB);
    pill(c, ctl_x, ctl_y, pw, ph, &lang_label(&data.native), Hit::Native);
    let sx = ctl_x + pw + gap;
    icon_btn(c, sx, ctl_y + (ph - c.px(28.0)) / 2, sw, G_SWAP, 14.0, Hit::Swap, SUB, TEXT, FIELD_HOVER);
    pill(c, sx + sw + gap, ctl_y, pw, ph, &lang_label(&data.foreign), Hit::Foreign);
    if custom {
        let col = if c.hovered(Hit::ResetLang) { ACCENT_HOVER } else { ACCENT };
        c.text(tr("Khôi phục mặc định: Tiếng Việt ↔ English", "Reset to default: Vietnamese ↔ English"), pad_l, reset_y, cw - pad_l - pad_r, c.px(22.0),
            c.font(12.0, false, false), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        c.hit(Hit::ResetLang, pad_l, reset_y, cw - pad_l - pad_r, c.px(22.0));
    }
    h
}

fn page_general(c: &mut Ctx, d: &Dlg, cw: i32) -> i32 {
    let data = d.settings.data();
    let gap = c.px(6.0);
    let mut y = 0;
    if d.welcome {
        y += info_box(c, y, cw) + gap;
    }
    y += lang_row(c, &data, y, cw) + gap;

    // giao diện thẻ dịch: hàng thứ 2, ngay sau hàng Ngôn ngữ dịch
    let (sw, sh) = (c.px(232.0), c.px(30.0));
    let (h, rx, ry) = setting_row(c, y, cw, G_THEME, tr("Giao diện thẻ dịch", "Card theme"), tr("Tối, Sáng, Tím hoặc Xanh đêm", "Dark, Light, Purple or Midnight blue"), sw, sh);
    theme_switch(c, rx, ry, sw, sh, data.card_theme);
    y += h + gap;

    // ngôn ngữ của app (menu, cài đặt, thông báo), khác với ngôn ngữ dịch ở trên
    let (uw, uh) = (c.px(190.0), c.px(30.0));
    let (h, rx, ry) = setting_row(
        c, y, cw, G_GLOBE,
        tr("Ngôn ngữ", "Language"),
        tr("Ngôn ngữ của menu, cài đặt và thông báo", "Language of menus, settings and messages"),
        uw, uh,
    );
    ui_lang_switch(c, rx, ry, uw, uh, &data.ui_lang);
    y += h + gap;

    let (tw, th) = (c.px(40.0), c.px(20.0));
    let (h, rx, ry) = setting_row(c, y, cw, G_CURSOR, tr("Tự dịch khi bôi đen", "Auto-translate on selection"), tr("Bôi đen là hiện thẻ dịch", "Selecting text shows the translation card"), tw, th);
    toggle(c, rx, ry, data.auto, Hit::Toggle(0));
    y += h + gap;

    let (kw, kh) = (c.px(170.0), c.px(30.0));
    let (h, rx, ry) = setting_row(c, y, cw, G_KEYBOARD, tr("Dịch bằng phím tắt", "Translate shortcut"), tr("Dịch đoạn đang bôi đen · Backspace: mặc định", "Translate the selected text · Backspace: default"), kw, kh);
    hotkey_box(c, d, rx, ry, kw, kh, 0, &data.hotkey);
    y += h + gap;

    let (h, rx, ry) = setting_row(c, y, cw, G_KEYBOARD, tr("Phím bật/tắt tự dịch", "Auto-translate shortcut"), tr("Bật/tắt tự dịch · Backspace: mặc định", "Turn auto-translate on/off · Backspace: default"), kw, kh);
    hotkey_box(c, d, rx, ry, kw, kh, 1, &data.toggle_hotkey);
    y += h + gap;

    let (h, rx, ry) = setting_row(c, y, cw, G_SWAP, tr("Tự đảo chiều", "Auto-swap direction"), tr("Tiếng mẹ đẻ ⇄ ngoại ngữ", "Native language ⇄ foreign language"), tw, th);
    toggle(c, rx, ry, data.smart, Hit::Toggle(1));
    y += h + gap;

    let (h, rx, ry) = setting_row(c, y, cw, G_EDIT, tr("Chỉ khi con trỏ là chữ I", "Only when the cursor is an I-beam"), tr("Tránh dịch nhầm khi kéo thả file", "Avoids accidental translations when dragging files"), tw, th);
    toggle(c, rx, ry, data.ibeam_only, Hit::Toggle(2));
    y += h + gap;

    let (h, rx, ry) = setting_row(c, y, cw, G_PLAY, tr("Chạy cùng Windows", "Start with Windows"), tr("Tự chạy ngầm khi bật máy", "Runs in the background when the PC starts"), tw, th);
    toggle(c, rx, ry, d.boot, Hit::Toggle(3));
    y += h + gap;
    y
}

fn empty_note(c: &Ctx, text: &str, cw: i32) {
    c.text(text, 0, c.px(30.0), cw, c.px(80.0), c.font(13.0, false, false), MUTED,
        DT_CENTER | DT_VCENTER | DT_WORDBREAK | DT_NOPREFIX);
}

fn page_vocab(c: &mut Ctx, d: &Dlg, cw: i32) -> i32 {
    let mut y = 0;
    if d.shown.is_empty() {
        let q = d.read_search();
        empty_note(c, if q.trim().is_empty() {
            tr("Chưa có ghi chú nào.\nBấm “Ghi nhớ” trên thẻ dịch để lưu.", "No notes yet.\nClick “Save to notes” on a translation card to save one.")
        } else {
            tr("Không tìm thấy ghi chú nào.", "No notes found.")
        }, cw);
        y = c.px(120.0);
    }
    for (i, v) in d.shown.iter().enumerate() {
        let btn = c.px(30.0);
        let left = c.px(16.0);
        let tw = cw - left - 3 * btn - c.px(14.0);
        let wh = c.text_h(&v.text, 15.0, true, tw);
        let th = c.text_h(&v.translation, 13.0, false, tw);
        let h = (wh + th + c.px(2.0)).max(btn) + c.px(24.0);
        c.card(0, y, cw, h);
        c.label(&v.text, left, y + c.px(12.0), tw, wh, 15.0, true, TEXT);
        c.label(&v.translation, left, y + c.px(12.0) + wh + c.px(2.0), tw, th, 13.0, false, ACCENT);
        icon_btn(c, cw - 3 * btn - c.px(12.0), y + c.px(8.0), btn, G_VOLUME, 16.0, Hit::Speak(i), SUB, TEXT, FIELD_HOVER);
        if d.copied_ts == Some(v.ts) {
            c.glyph(G_CHECK, cw - 2 * btn - c.px(9.0), y + c.px(8.0), btn, btn, 16.0, OK);
            c.hit(Hit::Copy(i), cw - 2 * btn - c.px(9.0), y + c.px(8.0), btn, btn);
        } else {
            icon_btn(c, cw - 2 * btn - c.px(9.0), y + c.px(8.0), btn, G_COPY, 16.0, Hit::Copy(i), SUB, TEXT, FIELD_HOVER);
        }
        icon_btn(c, cw - btn - c.px(6.0), y + c.px(8.0), btn, G_DELETE, 16.0, Hit::Del(i), SUB, DANGER, DANGER_BACK);
        y += h + c.px(8.0);
    }
    y
}

/// Một hàng của nhóm "Liên hệ và hỗ trợ": biểu tượng + tiêu đề + mô tả. `hover` tô nền nhẹ khi rê chuột (hàng bấm được).
fn about_row(c: &Ctx, y: i32, cw: i32, rh: i32, glyph: &str, title: &str, sub: &str, hover: bool) {
    let (pad_l, pad_r) = (c.px(50.0), c.px(60.0));
    if hover {
        c.fill(c.px(4.0), y + c.px(3.0), cw - c.px(8.0), rh - c.px(6.0), c.px(6.0), FIELD_HOVER);
    }
    c.card_icon(glyph, y + rh / 2);
    let tw = (cw - pad_l - pad_r).max(c.px(80.0));
    let th = c.text_h(title, 14.0, false, tw);
    let sh = c.text_h(sub, 12.0, false, tw);
    let ty = y + (rh - (th + sh + c.px(1.0))) / 2;
    c.label(title, pad_l, ty, tw, th, 14.0, false, TEXT);
    c.label(sub, pad_l, ty + th + c.px(1.0), tw, sh, 12.0, false, SUB);
}

/// Trang Thông tin: tên + phiên bản, liên hệ/hỗ trợ (chép email, mở trang hướng dẫn), bản quyền.
fn page_about(c: &mut Ctx, d: &Dlg, cw: i32) -> i32 {
    let mut y = 0;

    // thẻ giới thiệu app
    let ch = c.px(84.0);
    c.card(0, y, cw, ch);
    let (lx, ls) = (c.px(16.0), c.px(48.0));
    let ly = y + (ch - ls) / 2;
    c.fill(lx, ly, ls, ls, c.px(10.0), ACCENT);
    c.text("A", lx, ly, ls, ls, c.font(26.0, true, false), 0xFFFFFF, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    let tx = lx + ls + c.px(16.0);
    let tw = (cw - tx - c.px(16.0)).max(c.px(80.0));
    let sub = format!("{} {} · {}", tr("Phiên bản", "Version"), update::Version::current().short(), tr("Bôi đen chữ là hiện thẻ dịch", "Select text to translate"));
    let t_h = c.text_h("SngTrans", 20.0, true, tw);
    let s_h = c.text_h(&sub, 13.0, false, tw);
    let ty = y + (ch - (t_h + s_h + c.px(2.0))) / 2;
    c.label("SngTrans", tx, ty, tw, t_h, 20.0, true, TEXT);
    c.label(&sub, tx, ty + t_h + c.px(2.0), tw, s_h, 13.0, false, SUB);
    y += ch + c.px(22.0);

    // nhóm "Liên hệ và hỗ trợ"
    let group = tr("Liên hệ và hỗ trợ", "Contact & support");
    let gh = c.text_h(group, 14.0, false, cw);
    c.label(group, c.px(6.0), y, cw, gh, 14.0, false, SUB);
    y += gh + c.px(8.0);

    let rh = c.px(66.0);
    c.card(0, y, cw, rh * 2);
    let btn = c.px(34.0);
    let bx = cw - btn - c.px(12.0);

    // hàng 1: email hỗ trợ + nút chép
    about_row(c, y, cw, rh, G_MAIL, tr("Email hỗ trợ", "Support email"), SUPPORT_EMAIL, false);
    let by = y + (rh - btn) / 2;
    if d.email_copied {
        c.glyph(G_CHECK, bx, by, btn, btn, 16.0, OK);
        c.hit(Hit::CopyEmail, bx, by, btn, btn);
    } else {
        icon_btn(c, bx, by, btn, G_COPY, 16.0, Hit::CopyEmail, ACCENT, ACCENT_HOVER, FIELD_HOVER);
    }
    // đường kẻ giữa hai hàng
    c.fill(c.px(50.0), y + rh, cw - c.px(50.0) - c.px(14.0), c.px(1.0).max(1), 0, BORDER);

    // hàng 2: hướng dẫn sử dụng (cả hàng bấm được, mở trang web)
    let y2 = y + rh;
    about_row(c, y2, cw, rh, G_HELP, tr("Hướng dẫn sử dụng", "User guide"), tr("Cách dùng, phím tắt và xử lý lỗi", "How to use it, shortcuts and troubleshooting"), c.hovered(Hit::GuideRow));
    c.glyph(G_LINK, bx, y2 + (rh - btn) / 2, btn, btn, 16.0, ACCENT);
    c.hit(Hit::GuideRow, 0, y2, cw, rh);
    y += rh * 2 + c.px(28.0);

    // bản quyền
    let fh = c.px(24.0);
    c.text(&format!("{} © 2026 {}", tr("Bản quyền", "Copyright"), AUTHOR), 0, y, cw, fh, c.font(13.0, false, false), SUB, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    y + fh + c.px(8.0)
}

fn nav_item(c: &mut Ctx, r: RECT, glyph: &str, text: &str, fore: u32, icon_fore: u32) {
    let (x, y, w, h) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    c.glyph(glyph, x + c.px(10.0), y, c.px(26.0), h, 15.0, icon_fore);
    c.text(text, x + c.px(44.0), y, (w - c.px(50.0)).max(1), h, c.font(14.0, false, false), fore,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

impl Dlg {
    fn paint(&mut self, hdc: HDC, w: i32, h: i32) {
        let (hits, content_h) = self.render(hdc, w, h);
        self.hits = hits;
        self.content_h[self.page] = content_h;
    }

    fn render(&self, hdc: HDC, w: i32, h: i32) -> (Vec<(Hit, RECT)>, i32) {
        let mut c = Ctx { hdc, s: self.s, ox: 0, oy: 0, clip: None, hits: Vec::new(), hover: self.hover };
        gfx::fill_rect(hdc, rc(0, 0, w, h), BG);
        let g = self.geo(hdc, w, h);
        let rect_of = |r: RECT| (r.left, r.top, r.right - r.left, r.bottom - r.top);

        // ---- thanh bên: logo + tên, menu, "Hướng dẫn"
        let (lx, ly, ls, _) = rect_of(g.logo);
        gfx::fill_round_gradient(hdc, lx, ly, ls, ls, (ls as f32 * 0.26) as i32, 0x60A5FA, 0x3B5BDB);
        gfx::draw_text(hdc, "A", rc(lx, ly + (ls as f32 * 0.03) as i32, ls, ls), gfx::ui((ls as f32 * 0.55) as i32, true, false), 0xFFFFFF,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        gfx::draw_text(hdc, "SngTrans", g.brand, gfx::ui(self.px(16.0), true, false), TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        let nav_glyphs = [G_SETTINGS, G_NOTE, G_INFO];
        for i in 0..3 {
            let r = g.nav[i];
            let sel = i == self.page;
            let hov = c.hover == Some(Hit::Nav(i));
            let (x, y, wd, ht) = rect_of(r);
            if sel {
                c.fill(x, y, wd, ht, self.px(6.0), NAV_SEL);
                c.fill(x, y + (ht - self.px(16.0)) / 2, self.px(3.0), self.px(16.0), self.px(2.0), ACCENT);
            } else if hov {
                c.fill(x, y, wd, ht, self.px(6.0), NAV_HOVER);
            }
            nav_item(&mut c, r, nav_glyphs[i], page_title(i), TEXT, if sel { TEXT } else { SUB });
            c.hit(Hit::Nav(i), x, y, wd, ht);
        }
        {
            let r = g.link;
            let (x, y, wd, ht) = rect_of(r);
            if c.hover == Some(Hit::Guide) {
                c.fill(x, y, wd, ht, self.px(6.0), NAV_HOVER);
            }
            nav_item(&mut c, r, G_HELP, tr("Hướng dẫn", "Guide"), TEXT, SUB);
            c.hit(Hit::Guide, x, y, wd, ht);
        }

        // ---- tiêu đề trang + nút Xong
        gfx::draw_text(hdc, page_title(self.page), g.title, gfx::ui(self.px(22.0), true, false), TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        {
            let (x, y, wd, ht) = rect_of(g.done);
            let bg = if c.hover == Some(Hit::Done) { ACCENT_HOVER } else { ACCENT };
            c.fill(x, y, wd, ht, self.px(6.0), bg);
            c.text(tr("Xong", "Done"), x, y, wd, ht, c.font(14.0, false, false), 0xFFFFFF, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            c.hit(Hit::Done, x, y, wd, ht);
        }

        // ---- trang Ghi chú: ô tìm kiếm + hàng công cụ nằm ngoài vùng cuộn
        if self.page == 1 {
            let (x, y, wd, ht) = rect_of(g.search);
            let focused = unsafe { GetFocus() } == self.edit;
            c.fill(x, y, wd, ht, self.px(10.0), FIELD);
            c.stroke(x, y, wd, ht, self.px(10.0), if focused { ACCENT } else { FIELD_BORDER }, if focused { 1.5 } else { 1.0 });
            c.hit(Hit::Search, x, y, wd, ht);

            let ry = g.tools_y;
            let rh = self.px(30.0);
            let total = self.vocab_total;
            let q = self.read_search();
            let unit = tr("ghi chú", "notes");
            let count = if q.trim().is_empty() { format!("{} {}", total, unit) } else { format!("{}/{} {}", self.shown.len(), total, unit) };
            c.text(&count, g.area.left + self.px(4.0), ry, (wd / 3).max(10), rh, c.font(12.0, false, false), SUB,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let btn_w = |t: &str| c.text_w(t, 12.0, false) + self.px(13.0 + 6.0 + 20.0);
            let (clear_txt, export_txt) = (tr("Xoá hết", "Delete all"), tr("Xuất CSV", "Export CSV"));
            let (cw_, ew_) = (btn_w(clear_txt), btn_w(export_txt));
            let right = g.area.right;
            let (cx, ex) = (right - cw_, right - cw_ - self.px(4.0) - ew_);
            for (hit, bx, bw, glyph, cap, fore, hfore, hback) in [
                (Hit::ClearAll, cx, cw_, G_DELETE, clear_txt, DANGER, DANGER, DANGER_BACK),
                (Hit::Export, ex, ew_, G_EXPORT, export_txt, ACCENT, ACCENT_HOVER, FIELD_HOVER),
            ] {
                let hov = c.hover == Some(hit);
                if hov {
                    c.fill(bx, ry, bw, rh, self.px(6.0), hback);
                }
                let col = if hov { hfore } else { fore };
                let gw = gfx::measure(hdc, glyph, gfx::icon(self.px(13.0)), 0).0;
                let tw = c.text_w(cap, 12.0, false);
                let total_w = gw + self.px(6.0) + tw;
                let x0 = bx + ((bw - total_w) / 2).max(0);
                gfx::draw_text(hdc, glyph, rc(x0, ry, gw + 2, rh), gfx::icon(self.px(13.0)), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                gfx::draw_text(hdc, cap, rc(x0 + gw + self.px(6.0), ry, tw + 4, rh), c.font(12.0, false, false), col,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                c.hit(hit, bx, ry, bw, rh);
            }
        }

        // ---- nội dung trang (cuộn)
        let view = g.view;
        let saved = gfx::push_clip(hdc, view);
        c.ox = view.left;
        c.oy = view.top - self.scroll[self.page];
        c.clip = Some(view);
        let cw = ((view.right - view.left) - self.px(8.0)).max(100);
        let content_h = match self.page {
            0 => page_general(&mut c, self, cw),
            1 => page_vocab(&mut c, self, cw),
            _ => page_about(&mut c, self, cw),
        };
        gfx::pop_clip(hdc, saved);

        // thanh cuộn mảnh khi nội dung dài hơn khung
        let vh = view.bottom - view.top;
        if content_h > vh {
            let th = (vh * vh / content_h).max(self.px(28.0));
            let ty = view.top + self.scroll[self.page] * (vh - th) / (content_h - vh).max(1);
            gfx::fill_round(hdc, view.right - self.px(4.0), ty, self.px(3.0), th, self.px(2.0), 0xC4C4C4);
        }
        (c.hits, content_h)
    }
}

// ---------------------------------------------------------------- hành động

impl Dlg {
    fn click(&mut self, hit: Hit) -> Vec<Act> {
        let mut acts = Vec::new();
        match hit {
            Hit::Nav(i) => self.show_page(i),
            Hit::Guide => acts.push(Act::Guide),
            Hit::GuideRow => acts.push(Act::Guide),
            Hit::CopyEmail => {
                self.email_copied = true;
                unsafe {
                    SetTimer(Some(self.hwnd), T_COPY, 1200, None);
                }
                acts.push(Act::CopyText(SUPPORT_EMAIL.to_string()));
                self.repaint();
            }
            Hit::Done => acts.push(Act::Close),
            Hit::Native => acts.push(Act::PickLang(true)),
            Hit::Foreign => acts.push(Act::PickLang(false)),
            Hit::Swap => {
                let d = self.settings.data();
                self.settings.update(|s| {
                    s.native = d.foreign.clone();
                    s.foreign = d.native.clone();
                });
                acts.push(Act::Changed(true));
                self.repaint();
            }
            Hit::ResetLang => {
                self.settings.update(|s| {
                    s.native = "vi".into();
                    s.foreign = "en".into();
                });
                acts.push(Act::Changed(true));
                self.repaint();
            }
            Hit::Theme(t) => {
                self.settings.update(|s| s.card_theme = t);
                acts.push(Act::Changed(false));
                self.repaint();
            }
            Hit::UiLang(i) => {
                let code = i18n::ALL.get(i as usize).map(|(c, _)| *c).unwrap_or(i18n::DEFAULT);
                if i18n::current().code() != code {
                    i18n::set(code); // đổi ngay để lần vẽ kế tiếp (và mọi chữ hiện sau đó) dùng ngôn ngữ mới
                    self.settings.update(|s| s.ui_lang = code.to_string());
                    self.apply_ui_lang();
                    acts.push(Act::Changed(false));
                }
            }
            Hit::Toggle(i) => {
                if i == 3 {
                    let want = !self.boot;
                    if !native::set_autostart(want) {
                        acts.push(Act::BootFailed);
                    }
                    self.boot = native::is_autostart(); // lấy lại trạng thái thật từ Windows
                } else {
                    self.settings.update(|s| match i {
                        0 => s.auto = !s.auto,
                        1 => s.smart = !s.smart,
                        _ => s.ibeam_only = !s.ibeam_only,
                    });
                }
                acts.push(Act::Changed(false));
                self.repaint();
            }
            Hit::Key(i) => {
                if self.capture != Some(i) {
                    let was = self.capture.is_some();
                    self.capture = Some(i);
                    self.hint.clear();
                    unsafe {
                        let _ = SetFocus(Some(self.hwnd));
                    }
                    if !was {
                        acts.push(Act::Capture(true));
                    }
                }
                self.repaint();
            }
            Hit::Export => acts.push(Act::Export),
            Hit::ClearAll => acts.push(Act::ClearAll),
            Hit::Speak(i) => {
                if let Some(v) = self.shown.get(i) {
                    let lang = if v.source.is_empty() { "en".to_string() } else { v.source.clone() };
                    acts.push(Act::Speak(v.text.clone(), lang));
                }
            }
            Hit::Copy(i) => {
                if let Some(v) = self.shown.get(i) {
                    self.copied_ts = Some(v.ts);
                    unsafe {
                        SetTimer(Some(self.hwnd), T_COPY, 1200, None);
                    }
                    acts.push(Act::CopyText(format!("{}\r\n{}", v.text, v.translation)));
                    self.repaint();
                }
            }
            Hit::Del(i) => {
                if let Some(v) = self.shown.get(i) {
                    self.settings.remove_vocab(v.ts);
                    self.refresh_vocab(true);
                }
            }
            Hit::Search => unsafe {
                let _ = SetFocus(Some(self.edit));
            },
        }
        acts
    }

    fn end_capture(&mut self) -> Option<Act> {
        if self.capture.take().is_some() {
            self.hint.clear();
            self.repaint();
            return Some(Act::Capture(false));
        }
        None
    }

    /// Phím bấm khi đang bắt phím tắt. Trả về hành động cần làm (nếu có).
    fn on_key(&mut self, vk: u32) -> Vec<Act> {
        let Some(idx) = self.capture else {
            if vk == 0x1B {
                return vec![Act::Close]; // Esc đóng hộp
            }
            return Vec::new();
        };
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return Vec::new(); // mới bấm phím bổ trợ: chờ phím chính
        }
        let mut acts = Vec::new();
        if vk == 0x1B {
            acts.extend(self.end_capture());
            return acts;
        }
        let key_down = |k: i32| unsafe { (GetKeyState(k) as u16 & 0x8000) != 0 };
        let mut mods = 0;
        if key_down(0x11) { mods |= hotkey::MOD_CONTROL; }
        if key_down(0x12) { mods |= hotkey::MOD_ALT; }
        if key_down(0x10) { mods |= hotkey::MOD_SHIFT; }
        if key_down(0x5B) || key_down(0x5C) { mods |= hotkey::MOD_WIN; }
        let spec = if vk == 0x08 || vk == 0x2E {
            Some(if idx == 0 { DEFAULT_HOTKEY } else { DEFAULT_TOGGLE_HOTKEY }.to_string())
        } else if mods & (hotkey::MOD_CONTROL | hotkey::MOD_ALT) == 0 && !(0x70..=0x7B).contains(&vk) {
            self.hint = tr("Cần kèm Ctrl hoặc Alt…", "Needs Ctrl or Alt…").into();
            self.repaint();
            return acts;
        } else {
            hotkey::format(mods, vk)
        };
        let Some(spec) = spec else {
            self.hint = tr("Phím này chưa hỗ trợ", "This key isn't supported").into();
            self.repaint();
            return acts;
        };
        let d = self.settings.data();
        let other = if idx == 0 { d.toggle_hotkey } else { d.hotkey };
        if other == spec {
            self.hint = tr("Trùng với phím còn lại", "Same as the other shortcut").into();
            self.repaint();
            return acts;
        }
        self.settings.update(|s| if idx == 0 { s.hotkey = spec.clone() } else { s.toggle_hotkey = spec.clone() });
        acts.extend(self.end_capture());
        acts.push(Act::Changed(false));
        acts
    }
}

fn run_acts(acts: Vec<Act>) {
    for a in acts {
        match a {
            Act::PickLang(native_side) => pick_language(native_side),
            Act::Export => export_csv(),
            Act::ClearAll => clear_all(),
            Act::Changed(clear) => {
                if clear {
                    crate::translate::clear_cache();
                }
                if let Some(e) = events() {
                    (e.changed)();
                }
            }
            Act::Guide => native::open_url(update::GUIDE_URL),
            Act::Close => close(),
            Act::Speak(t, l) => {
                if let Some(e) = events() {
                    (e.speak)(t, l);
                }
            }
            Act::CopyText(t) => {
                let _ = native::set_clipboard_text(&t);
            }
            Act::BootFailed => {
                let h = hwnd();
                msg_box(h, tr("Không đổi được cài đặt chạy cùng Windows.", "Couldn't change the start-with-Windows setting."), "SngTrans", MB_OK | MB_ICONWARNING);
            }
            Act::Capture(on) => {
                if let Some(e) = events() {
                    (e.capturing)(on); // để bấm phím mới không kích hoạt phím cũ
                }
            }
        }
    }
}

fn msg_box(hwnd: HWND, text: &str, title: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let t = native::to_wide(text);
    let c = native::to_wide(title);
    unsafe { MessageBoxW(Some(hwnd), PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), flags) }
}

/// Hộp chọn ngôn ngữ nổi (nền sáng): ô tìm + danh sách có cờ, mở ngay dưới ô đang bấm.
fn pick_language(native_side: bool) {
    let info = with(|d| {
        let data = d.settings.data();
        let cur = if native_side { data.native } else { data.foreign.clone() };
        let r = d.hits.iter().find(|(h, _)| *h == if native_side { Hit::Native } else { Hit::Foreign }).map(|(_, r)| *r)?;
        let mut pt = POINT { x: r.left, y: r.bottom + d.px(4.0) };
        unsafe {
            let _ = ClientToScreen(d.hwnd, &mut pt);
        }
        Some((cur, (pt.x, pt.y), d.s, d.px(300.0)))
    })
    .flatten();
    let Some((cur, pos, scale, width)) = info else { return };
    let entries: Vec<(String, String)> = langs::ALL.iter().map(|(c, n)| (c.to_string(), n.to_string())).collect();
    popup::open_lang_picker(
        entries, &cur, pos, scale, width, 1,
        move |code| {
            let changed = with(|d| {
                let old = d.settings.data();
                let (mut n, mut f) = (old.native.clone(), old.foreign.clone());
                if native_side { n = code.clone() } else { f = code.clone() }
                if langs::same(&n, &f) {
                    // hai ô trùng nhau: ô còn lại nhận giá trị cũ của ô vừa chọn
                    if native_side { f = old.native.clone() } else { n = old.foreign.clone() }
                }
                d.settings.update(|s| {
                    s.native = n.clone();
                    s.foreign = f.clone();
                });
                d.repaint();
            });
            if changed.is_some() {
                run_acts(vec![Act::Changed(true)]);
            }
        },
        || {},
    );
}

fn export_csv() {
    let Some((hwnd, settings)) = with(|d| (d.hwnd, d.settings.clone())) else { return };
    unsafe {
        let mut file = [0u16; 520];
        for (i, c) in tr("ghi_chu.csv", "notes.csv").encode_utf16().enumerate() {
            file[i] = c;
        }
        let filter: Vec<u16> = "CSV (*.csv)\0*.csv\0\0".encode_utf16().collect();
        let title = native::to_wide(tr("Xuất ghi chú", "Export notes"));
        let ext = native::to_wide("csv");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
            nMaxFile: file.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut ofn).as_bool() {
            let path = native::from_wide(&file);
            if let Err(e) = settings.export_csv(Some(std::path::Path::new(&path))) {
                msg_box(hwnd, &e.to_string(), "SngTrans", MB_OK | MB_ICONWARNING);
            }
        }
    }
}

fn clear_all() {
    let Some(hwnd) = with(|d| d.hwnd) else { return };
    if msg_box(hwnd, tr("Xoá toàn bộ ghi chú đã lưu?", "Delete all saved notes?"), tr("Xoá hết", "Delete all"), MB_YESNO | MB_ICONQUESTION) == IDYES {
        with(|d| {
            d.settings.clear_vocab();
            d.refresh_vocab(true);
        });
    }
}

// ---------------------------------------------------------------- cửa sổ

fn loword(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn hiword(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_GETMINMAXINFO => {
            if let Some((mw, mh)) = with(|d| d.min_outer) {
                let mi = &mut *(lparam.0 as *mut MINMAXINFO);
                mi.ptMinTrackSize.x = mw;
                mi.ptMinTrackSize.y = mh;
                return LRESULT(0);
            }
        }
        WM_SIZE => {
            with(|d| {
                d.rebuild_tips();
                d.place_edit();
                d.repaint();
            });
        }
        WM_PAINT => {
            gfx::paint_buffered(hwnd, |mem, w, h| {
                with(|d| d.paint(mem, w, h));
            });
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                let over = with(|d| {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(d.hwnd, &mut pt);
                    d.hit_at(pt.x, pt.y).is_some_and(|h| h != Hit::Search)
                });
                if over == Some(true) {
                    SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return LRESULT(1);
                }
            }
        }
        WM_MOUSEMOVE => {
            let (x, y) = (loword(lparam), hiword(lparam));
            with(|d| {
                let h = d.hit_at(x, y);
                if h != d.hover {
                    d.hover = h;
                    d.repaint();
                }
                if !d.tracking {
                    d.tracking = true;
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: d.hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut t);
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with(|d| {
                d.tracking = false;
                if d.hover.is_some() {
                    d.hover = None;
                    d.repaint();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = (loword(lparam), hiword(lparam));
            let act = with(|d| {
                d.pressed = d.hit_at(x, y);
                // bấm ra ngoài ô phím tắt đang bắt phím thì thôi bắt
                match (d.capture, d.pressed) {
                    (Some(i), p) if p != Some(Hit::Key(i)) => d.end_capture(),
                    _ => None,
                }
            })
            .flatten();
            let _ = SetCapture(hwnd);
            if let Some(a) = act {
                run_acts(vec![a]);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = (loword(lparam), hiword(lparam));
            let acts = with(|d| {
                let down = d.pressed.take();
                let up = d.hit_at(x, y);
                match (down, up) {
                    (Some(a), Some(b)) if a == b => d.click(a),
                    _ => Vec::new(),
                }
            })
            .unwrap_or_default();
            run_acts(acts);
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            with(|d| {
                let (w, h) = d.client();
                let hdc = GetDC(Some(d.hwnd));
                let g = d.geo(hdc, w, h);
                ReleaseDC(Some(d.hwnd), hdc);
                let max = d.max_scroll(g.view.bottom - g.view.top);
                if max > 0 {
                    let p = d.page;
                    d.scroll[p] = (d.scroll[p] - delta * d.px(48.0) / 120).clamp(0, max);
                    d.repaint();
                }
            });
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let acts = with(|d| d.on_key(wparam.0 as u32)).unwrap_or_default();
            let was_capture = !acts.is_empty() || with(|d| d.capture.is_some()).unwrap_or(false);
            run_acts(acts);
            if was_capture || wparam.0 as u32 == 0x1B {
                return LRESULT(0);
            }
        }
        WM_CHAR | WM_SYSCHAR | WM_SYSKEYUP => {
            if with(|d| d.capture.is_some()).unwrap_or(false) {
                return LRESULT(0); // nuốt phím để Alt không bật menu hệ thống và không kêu "bíp"
            }
        }
        WM_SYSCOMMAND => {
            if (wparam.0 & 0xFFF0) == 0xF100 && with(|d| d.capture.is_some()).unwrap_or(false) {
                return LRESULT(0); // SC_KEYMENU
            }
        }
        WM_KILLFOCUS => {
            let act = with(|d| d.end_capture()).flatten();
            if let Some(a) = act {
                run_acts(vec![a]);
            }
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_SEARCH {
                match code {
                    EN_CHANGE => {
                        with(|d| d.refresh_vocab(true));
                    }
                    EN_SETFOCUS | EN_KILLFOCUS => {
                        with(|d| d.repaint());
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, gfx::colorref(TEXT));
            SetBkColor(hdc, gfx::colorref(FIELD));
            if let Some(b) = with(|d| d.edit_brush) {
                return LRESULT(b.0 as isize);
            }
        }
        WM_TIMER => {
            match wparam.0 {
                T_VOCAB => {
                    with(|d| {
                        if d.page == 1 {
                            d.refresh_vocab(false); // tự làm mới khi có ghi chú mới từ thẻ dịch
                        }
                    });
                }
                T_COPY => {
                    let _ = KillTimer(Some(hwnd), T_COPY);
                    with(|d| {
                        d.copied_ts = None;
                        d.email_copied = false;
                        d.repaint();
                    });
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 & 0xFFFF) as u32;
            if dpi > 0 {
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                with(|d| {
                    d.s = dpi as f32 / 96.0;
                    d.place_edit();
                    d.repaint();
                });
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            anim::destroy(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            popup::close_picker();
            let _ = KillTimer(Some(hwnd), T_VOCAB);
            let (was_capturing, brush) = DLG.with(|d| match d.borrow_mut().take() {
                Some(x) => (x.capture.is_some(), Some(x.edit_brush)),
                None => (false, None),
            });
            if let Some(b) = brush {
                let _ = DeleteObject(b.into());
            }
            if let Some(e) = events() {
                if was_capturing {
                    (e.capturing)(false);
                }
                (e.closed)();
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

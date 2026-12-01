//! Hai cửa sổ nổi tự vẽ, giống bản cũ: hộp chọn ngôn ngữ (ô tìm + danh sách có cờ, mã bên phải, điều khiển bằng
//! bàn phím) và menu ở khay hệ thống (nền trắng). Cả hai tự đóng khi mất focus hoặc bấm ra ngoài.

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETCUEBANNER;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::gfx::{self, rect as rc};
use super::{anim, flags, native};
use crate::langs;

const WM_MOUSELEAVE: u32 = 0x02A3;
const T_WATCH: usize = 7;
const EN_CHANGE: u32 = 0x0300;
const ID_EDIT: i32 = 1;

// bảng màu sáng (menu khay, hộp chọn ở Cài đặt)
const L_CARD: u32 = 0xFFFFFF;
const L_BORDER: u32 = 0xE3E3E3;
const L_NAV_HOVER: u32 = 0xEBEBEB;
const L_TEXT: u32 = 0x1B1B1B;
const L_ACCENT: u32 = 0x0F6CBD;
const L_DANGER: u32 = 0xC42B1C;
const L_FIELD: u32 = 0xFBFBFB;
const L_MUTED: u32 = 0x8A8A8A;

fn hiword(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

fn register(class: windows::core::PCWSTR, proc: WNDPROC) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: proc,
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc); // đăng ký lại thì bị bỏ qua
    }
}

fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

fn outside_click(hwnd: HWND) -> bool {
    if !native::any_mouse_button_down() {
        return false;
    }
    let (x, y) = native::cursor_pos();
    match native::window_rect(hwnd) {
        Some((l, t, r, b)) => !(l <= x && x < r && t <= y && y < b),
        None => false,
    }
}

// ================================================================ MENU KHAY

pub struct MenuItem {
    pub text: String,
    pub checked: bool,
    pub separator: bool,
    pub danger: bool,
}

struct Menu {
    hwnd: HWND,
    items: Vec<MenuItem>,
    s: f32,
    hover: Option<usize>,
    tracking: bool,
    shown_at: u64,
    on_pick: Option<Box<dyn FnOnce(usize)>>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn with_menu<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Menu {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    fn row_h(&self, it: &MenuItem) -> i32 {
        if it.separator { self.px(7.0) } else { self.px(28.0) }
    }
    fn index_at(&self, y: i32) -> Option<usize> {
        let mut acc = self.px(4.0);
        for (i, it) in self.items.iter().enumerate() {
            let h = self.row_h(it);
            if y >= acc && y < acc + h {
                return if it.separator { None } else { Some(i) };
            }
            acc += h;
        }
        None
    }
    fn paint(&self, hdc: HDC, w: i32, h: i32) {
        gfx::fill_rect(hdc, rc(0, 0, w, h), L_CARD);
        if !native::is_win11() {
            gfx::stroke_round(hdc, 0, 0, w, h, self.px(12.0), L_BORDER, 1.0);
        }
        let pad = self.px(4.0);
        let font = gfx::ui((12.5 * self.s).round() as i32, false, false);
        let mut y = pad;
        for (i, it) in self.items.iter().enumerate() {
            let rh = self.row_h(it);
            if it.separator {
                gfx::fill_rect(hdc, rc(pad + self.px(8.0), y + rh / 2, w - 2 * pad - self.px(16.0), 1), L_BORDER);
            } else {
                if self.hover == Some(i) {
                    gfx::fill_round(hdc, pad, y + 1, w - 2 * pad, rh - 2, self.px(8.0), L_NAV_HOVER);
                }
                if it.checked {
                    gfx::draw_text(hdc, "\u{E73E}", rc(pad + self.px(6.0), y, self.px(18.0), rh), gfx::icon(self.px(11.0)), L_ACCENT,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                gfx::draw_text(hdc, &it.text, rc(pad + self.px(28.0), y, (w - 2 * pad - self.px(36.0)).max(1), rh), font,
                    if it.danger { L_DANGER } else { L_TEXT }, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            y += rh;
        }
    }
}

/// Mở menu tại điểm `anchor` (toạ độ màn hình). Bấm một mục thì gọi `on_pick(chỉ số)` rồi đóng menu.
pub fn open_menu(items: Vec<MenuItem>, anchor: (i32, i32), on_pick: impl FnOnce(usize) + 'static) {
    close_menu();
    let class = w!("SngTransMenu");
    register(class, Some(menu_proc));
    let dpi = native::dpi_at(anchor.0, anchor.1);
    let s = dpi as f32 / 96.0;
    let px = |v: f32| (v * s).round() as i32;
    unsafe {
        // đo bề rộng theo chữ dài nhất
        let hdc = GetDC(None);
        let f = gfx::ui((12.5 * s).round() as i32, false, false);
        let text_w = items.iter().filter(|i| !i.separator).map(|i| gfx::measure(hdc, &i.text, f, 0).0).max().unwrap_or(0);
        ReleaseDC(None, hdc);
        let pad = px(4.0);
        let w = px(150.0).max(text_w + px(28.0 + 10.0) + 2 * pad);
        let content: i32 = items.iter().map(|i| if i.separator { px(7.0) } else { px(28.0) }).sum();
        let h = content + 2 * pad;
        let (gl, gt, gr, gb) = native::work_area_at(anchor.0, anchor.1);
        let x = gl.max(anchor.0.min(gr - w));
        let y0 = if anchor.1 > gt + (gb - gt) / 2 { anchor.1 - h } else { anchor.1 }; // gần đáy màn hình thì mở lên trên
        let y = gt.max(y0.min(gb - h));
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hinst.into()), None) else {
            return;
        };
        native::set_rounded_border(hwnd, gfx::bgr(L_BORDER));
        if !native::is_win11() {
            let r = CreateRoundRectRgn(0, 0, w + 1, h + 1, px(24.0), px(24.0));
            SetWindowRgn(hwnd, Some(r), true);
        }
        MENU.with(|m| {
            *m.borrow_mut() = Some(Menu { hwnd, items, s, hover: None, tracking: false, shown_at: native::tick_ms(), on_pick: Some(Box::new(on_pick)) })
        });
        // mở lên trên thì trồi lên từ dưới, mở xuống dưới thì sa xuống từ trên
        let up = anchor.1 > gt + (gb - gt) / 2;
        anim::show(hwnd, SW_SHOW, if up { px(6.0) } else { -px(6.0) });
        native::force_foreground(hwnd);
        SetTimer(Some(hwnd), T_WATCH, 40, None);
    }
}

pub fn close_menu() {
    let hwnd = MENU.with(|m| m.try_borrow().ok().and_then(|g| g.as_ref().map(|x| x.hwnd)));
    if let Some(h) = hwnd {
        anim::destroy(h);
    }
}

unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(1),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            gfx::paint_buffered(hwnd, |hdc, w, h| {
                with_menu(|m| m.paint(hdc, w, h));
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let y = hiword(lparam);
            with_menu(|m| {
                let i = m.index_at(y);
                if i != m.hover {
                    m.hover = i;
                    let _ = InvalidateRect(Some(m.hwnd), None, false);
                }
                if !m.tracking {
                    m.tracking = true;
                    track_leave(m.hwnd);
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_menu(|m| {
                m.tracking = false;
                m.hover = None;
                let _ = InvalidateRect(Some(m.hwnd), None, false);
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let y = hiword(lparam);
            let pick = with_menu(|m| m.index_at(y)).flatten();
            if let Some(i) = pick {
                let cb = with_menu(|m| m.on_pick.take()).flatten();
                anim::destroy(hwnd);
                if let Some(cb) = cb {
                    cb(i);
                }
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if wparam.0 as u32 == 0x1B {
                anim::destroy(hwnd);
                return LRESULT(0);
            }
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 && with_menu(|m| native::tick_ms() - m.shown_at > 200).unwrap_or(false) {
                anim::destroy(hwnd);
                return LRESULT(0);
            }
        }
        WM_TIMER => {
            // phòng khi menu không giành được focus: bấm ra ngoài vẫn đóng
            if with_menu(|m| native::tick_ms() - m.shown_at > 250).unwrap_or(false) && outside_click(hwnd) {
                anim::destroy(hwnd);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), T_WATCH);
            MENU.with(|m| {
                if let Ok(mut g) = m.try_borrow_mut() {
                    *g = None;
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ================================================================ HỘP CHỌN NGÔN NGỮ

#[derive(Clone)]
struct Row {
    code: String,
    name: String,
    current: bool,
    sep: bool,
    info: bool,
}

struct Theme {
    bg: u32,
    sel: u32,
    hover: u32,
    fore: u32,
    muted: u32,
    sep: u32,
    thumb: u32,
    field: u32,
    focus: u32,
    edge: u32,
}

const DARK: Theme = Theme {
    bg: 0x1c1c1e, sel: 0x0a6cd6, hover: 0x2c2c2e, fore: 0xf2f2f7, muted: 0x8e8e93, sep: 0x2c2c2e, thumb: 0x48484a,
    field: 0x2c2c2e, focus: 0x0a84ff, edge: 0x2c2c2e,
};
const PURPLE: Theme = Theme {
    bg: 0x0f1226, sel: 0x2b3170, hover: 0x1d2148, fore: 0xeceeff, muted: 0x8b90cc, sep: 0x1c2048, thumb: 0x3a4080,
    field: 0x1a1e45, focus: 0x7c3aed, edge: 0x262b5c,
};
const NAVY: Theme = Theme {
    bg: 0x151c33, sel: 0x35437a, hover: 0x1f2848, fore: 0xeef1ff, muted: 0x8b95c4, sep: 0x242f53, thumb: 0x3b4a82,
    field: 0x1f2848, focus: 0x4c6ef5, edge: 0x2a3454,
};
const LIGHT: Theme = Theme {
    bg: L_CARD, sel: 0xe1ecf7, hover: 0xf0f0f0, fore: L_TEXT, muted: L_MUTED, sep: 0xe6e6e6, thumb: 0xc1c1c1,
    field: L_FIELD, focus: L_ACCENT, edge: 0xD1D1D1,
};

struct Picker {
    hwnd: HWND,
    edit: HWND,
    edit_brush: HBRUSH,
    s: f32,
    th: &'static Theme,
    items: Vec<(String, String)>,
    current: String,
    rows: Vec<Row>,
    scroll: i32,
    sel: Option<usize>,
    hover: Option<usize>,
    shown_at: u64,
    tracking: bool,
    on_pick: Rc<dyn Fn(String)>,
    on_dismiss: Rc<dyn Fn()>,
}

fn with_picker<R>(f: impl FnOnce(&mut Picker) -> R) -> Option<R> {
    PICKER.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Picker {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    fn row_h(&self, r: &Row) -> i32 {
        if r.sep { self.px(10.0) } else { self.px(40.0) }
    }
    fn list_rect(&self, w: i32) -> RECT {
        rc(self.px(10.0), self.px(58.0), w - self.px(20.0), self.px(250.0))
    }
    fn content_h(&self) -> i32 {
        self.rows.iter().map(|r| self.row_h(r)).sum()
    }
    fn max_scroll(&self) -> i32 {
        (self.content_h() - self.px(250.0)).max(0)
    }
    fn selectable(r: &Row) -> bool {
        !r.sep && !r.info
    }

    fn fill(&mut self, query: &str) {
        let q = langs::plain(query.trim());
        let mut items: Vec<&(String, String)> = self
            .items
            .iter()
            .filter(|(code, name)| {
                q.is_empty()
                    || langs::plain(name).contains(&q)
                    || code.to_lowercase().contains(&q)
                    || langs::aliases(code).contains(&q)
            })
            .collect();
        items.sort_by_key(|(c, _)| *c != self.current); // ngôn ngữ đang chọn lên đầu (sắp xếp ổn định)
        let mut rows = Vec::new();
        for (i, (code, name)) in items.iter().enumerate() {
            rows.push(Row { code: code.clone(), name: name.clone(), current: *code == self.current, sep: false, info: false });
            if i == 0 && items.len() > 1 && *code == self.current {
                rows.push(Row { code: String::new(), name: String::new(), current: false, sep: true, info: false });
            }
        }
        if rows.is_empty() {
            rows.push(Row { code: String::new(), name: crate::i18n::tr("Không tìm thấy ngôn ngữ", "No language found").into(), current: false, sep: false, info: true });
        }
        self.rows = rows;
        self.scroll = 0;
        self.hover = None;
        self.sel = self.rows.iter().position(Self::selectable);
        self.repaint();
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn move_sel(&mut self, step: i32) {
        let mut i = self.sel.map(|x| x as i32).unwrap_or(-1) + step;
        while i >= 0 && (i as usize) < self.rows.len() && !Self::selectable(&self.rows[i as usize]) {
            i += step;
        }
        if i < 0 || i as usize >= self.rows.len() {
            return;
        }
        let i = i as usize;
        self.sel = Some(i);
        let top: i32 = self.rows[..i].iter().map(|r| self.row_h(r)).sum();
        let bottom = top + self.row_h(&self.rows[i]);
        let view = self.px(250.0);
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + view {
            self.scroll = bottom - view;
        }
        self.repaint();
    }

    fn index_at(&self, y_in_list: i32) -> Option<usize> {
        let mut acc = -self.scroll;
        for (i, r) in self.rows.iter().enumerate() {
            let h = self.row_h(r);
            if y_in_list >= acc && y_in_list < acc + h {
                return Self::selectable(r).then_some(i);
            }
            acc += h;
        }
        None
    }

    fn paint(&self, hdc: HDC, w: i32, h: i32) {
        let t = self.th;
        gfx::fill_rect(hdc, rc(0, 0, w, h), t.bg);
        if !native::is_win11() {
            gfx::stroke_round(hdc, 0, 0, w, h, self.px(14.0), t.edge, 1.0);
        }
        // ô tìm kiếm
        let sb = rc(self.px(10.0), self.px(10.0), w - self.px(20.0), self.px(40.0));
        gfx::fill_round(hdc, sb.left, sb.top, sb.right - sb.left, sb.bottom - sb.top, self.px(10.0), t.field);
        gfx::stroke_round(hdc, sb.left, sb.top, sb.right - sb.left, sb.bottom - sb.top, self.px(10.0), t.focus, 1.5);

        // danh sách
        let lr = self.list_rect(w);
        let lw = lr.right - lr.left;
        let saved = gfx::push_clip(hdc, lr);
        let mut y = lr.top - self.scroll;
        let f_name = |bold: bool| gfx::ui(self.px(15.0), bold, false);
        for (i, r) in self.rows.iter().enumerate() {
            let rh = self.row_h(r);
            if y + rh >= lr.top && y <= lr.bottom {
                if r.info {
                    gfx::draw_text(hdc, &r.name, rc(lr.left + self.px(14.0), y, lw - self.px(28.0), rh), gfx::ui(self.px(14.0), false, false),
                        t.muted, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                } else if r.sep {
                    gfx::fill_rect(hdc, rc(lr.left + self.px(6.0), y + rh / 2, lw - self.px(12.0), 1), t.sep);
                } else {
                    if self.sel == Some(i) || self.hover == Some(i) {
                        let c = if self.sel == Some(i) { t.sel } else { t.hover };
                        gfx::fill_round(hdc, lr.left + self.px(2.0), y + 1, lw - self.px(4.0), rh - 2, self.px(10.0), c);
                    }
                    let (fw, fh) = (self.px(22.0), self.px(15.0));
                    flags::draw(hdc, Some(&r.code), lr.left + self.px(12.0), y + (rh - fh) / 2, fw, fh);
                    gfx::draw_text(hdc, &r.name, rc(lr.left + self.px(46.0), y, lw - self.px(46.0 + 70.0), rh), f_name(r.current), t.fore,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    gfx::draw_text(hdc, &r.code.to_uppercase(), rc(lr.left + lw - self.px(72.0), y, self.px(60.0), rh),
                        gfx::ui(self.px(12.0), false, false), t.muted, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
                }
            }
            y += rh;
        }
        gfx::pop_clip(hdc, saved);
        let ch = self.content_h();
        let vh = self.px(250.0);
        if ch > vh {
            let th = (vh * vh / ch).max(self.px(28.0));
            let ty = lr.top + (vh - th) * self.scroll / self.max_scroll().max(1);
            gfx::fill_round(hdc, lr.right - self.px(6.0), ty, self.px(4.0), th, self.px(2.0), t.thumb);
        }
    }

    fn place_edit(&self, w: i32) {
        unsafe {
            let f = gfx::ui(self.px(15.0), false, false);
            let hdc = GetDC(Some(self.hwnd));
            let eh = gfx::line_height(hdc, f);
            ReleaseDC(Some(self.hwnd), hdc);
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
            let (sx, sy, sh) = (self.px(10.0), self.px(10.0), self.px(40.0));
            let _ = SetWindowPos(self.edit, None, sx + self.px(12.0), sy + (sh - eh) / 2, (w - self.px(20.0) - self.px(24.0)).max(10), eh, SWP_NOZORDER | SWP_SHOWWINDOW);
        }
    }
}

/// Mở hộp chọn ngôn ngữ. `entries` = (mã, tên); `screen_pos` là góc trên trái mong muốn; `theme`: 0 tối, 1 sáng (cũng là nền hộp Cài đặt), 2 tím, 3 xanh đêm.
pub fn open_lang_picker(
    entries: Vec<(String, String)>,
    current: &str,
    screen_pos: (i32, i32),
    scale: f32,
    width: i32,
    theme: u8,
    on_pick: impl Fn(String) + 'static,
    on_dismiss: impl Fn() + 'static,
) {
    close_picker();
    let class = w!("SngTransPicker");
    register(class, Some(picker_proc));
    let s = scale;
    let px = |v: f32| (v * s).round() as i32;
    let th: &'static Theme = match theme {
        1 => &LIGHT,
        2 => &PURPLE,
        3 => &NAVY,
        _ => &DARK,
    };
    unsafe {
        let h = px(10.0 + 40.0 + 8.0 + 250.0 + 10.0);
        let (gl, gt, gr, gb) = native::work_area_at(screen_pos.0, screen_pos.1);
        let x = gl.max(screen_pos.0.min(gr - width));
        let y = gt.max(screen_pos.1.min(gb - h));
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP | WS_CLIPCHILDREN, x, y, width, h, None, None, Some(hinst.into()), None,
        ) else {
            on_dismiss();
            return;
        };
        native::set_rounded_border(hwnd, gfx::bgr(th.edge));
        if !native::is_win11() {
            let r = CreateRoundRectRgn(0, 0, width + 1, h + 1, px(28.0), px(28.0));
            SetWindowRgn(hwnd, Some(r), true);
        }
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_CHILD | WINDOW_STYLE(0x0080 /* ES_AUTOHSCROLL */), 0, 0, 10, 10, Some(hwnd),
            Some(HMENU(ID_EDIT as isize as *mut c_void)), Some(hinst.into()), None,
        )
        .unwrap_or_default();
        let cue = native::to_wide(crate::i18n::tr("Tìm ngôn ngữ…", "Search languages…"));
        SendMessageW(edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.as_ptr() as isize)));
        let _ = SetWindowSubclass(edit, Some(edit_subclass), 1, 0);
        let mut p = Picker {
            hwnd, edit, edit_brush: CreateSolidBrush(gfx::colorref(th.field)), s, th, items: entries, current: current.to_string(),
            rows: Vec::new(), scroll: 0, sel: None, hover: None, shown_at: native::tick_ms(), tracking: false,
            on_pick: Rc::new(on_pick), on_dismiss: Rc::new(on_dismiss),
        };
        p.fill("");
        p.place_edit(width);
        PICKER.with(|m| *m.borrow_mut() = Some(p));
        anim::show(hwnd, SW_SHOW, -px(6.0));
        native::force_foreground(hwnd);
        let _ = SetFocus(Some(edit));
        SetTimer(Some(hwnd), T_WATCH, 40, None);
    }
}

pub fn close_picker() {
    let hwnd = PICKER.with(|m| m.try_borrow().ok().and_then(|g| g.as_ref().map(|x| x.hwnd)));
    if let Some(h) = hwnd {
        anim::destroy(h);
    }
}

pub fn picker_open() -> bool {
    PICKER.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

fn activate_selected() {
    let pick = with_picker(|p| p.sel.and_then(|i| p.rows.get(i)).filter(|r| Picker::selectable(r)).map(|r| (r.code.clone(), p.on_pick.clone(), p.hwnd)));
    if let Some(Some((code, cb, hwnd))) = pick {
        anim::destroy(hwnd);
        cb(code);
    }
}

unsafe extern "system" fn edit_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_KEYDOWN {
        match wparam.0 as u32 {
            0x28 => {
                with_picker(|p| p.move_sel(1));
                return LRESULT(0);
            }
            0x26 => {
                with_picker(|p| p.move_sel(-1));
                return LRESULT(0);
            }
            0x0D => {
                activate_selected();
                return LRESULT(0);
            }
            0x1B => {
                close_picker();
                return LRESULT(0);
            }
            _ => {}
        }
    }
    if msg == WM_CHAR && (wparam.0 == 0x0D || wparam.0 == 0x1B) {
        return LRESULT(0); // không kêu "bíp"
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn picker_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            gfx::paint_buffered(hwnd, |hdc, w, h| {
                with_picker(|p| p.paint(hdc, w, h));
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let y = hiword(lparam);
            with_picker(|p| {
                let lr = p.list_rect(10_000);
                let i = if y >= lr.top && y < lr.bottom { p.index_at(y - lr.top) } else { None };
                if i != p.hover {
                    p.hover = i;
                    p.repaint();
                }
                if !p.tracking {
                    p.tracking = true;
                    track_leave(p.hwnd);
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_picker(|p| {
                p.tracking = false;
                p.hover = None;
                p.repaint();
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let y = hiword(lparam);
            let pick = with_picker(|p| {
                let lr = p.list_rect(10_000);
                if y < lr.top || y >= lr.bottom {
                    return None;
                }
                p.index_at(y - lr.top).and_then(|i| p.rows.get(i)).map(|r| (r.code.clone(), p.on_pick.clone()))
            })
            .flatten();
            if let Some((code, cb)) = pick {
                anim::destroy(hwnd);
                cb(code);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            with_picker(|p| {
                let max = p.max_scroll();
                p.scroll = (p.scroll - delta * p.px(60.0) / 120).clamp(0, max);
                p.repaint();
            });
            return LRESULT(0);
        }
        WM_COMMAND => {
            if (wparam.0 & 0xFFFF) as i32 == ID_EDIT && ((wparam.0 >> 16) & 0xFFFF) as u32 == EN_CHANGE {
                let mut buf = [0u16; 128];
                let n = GetWindowTextW(HWND(lparam.0 as *mut c_void), &mut buf);
                let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                with_picker(|p| p.fill(&q));
                return LRESULT(0);
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let r = with_picker(|p| (p.th.fore, p.th.field, p.edit_brush));
            if let Some((fore, field, brush)) = r {
                SetTextColor(hdc, gfx::colorref(fore));
                SetBkColor(hdc, gfx::colorref(field));
                return LRESULT(brush.0 as isize);
            }
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 && with_picker(|p| native::tick_ms() - p.shown_at > 300).unwrap_or(false) {
                anim::destroy(hwnd); // bỏ qua lần mất focus ngay lúc vừa mở
                return LRESULT(0);
            }
        }
        WM_TIMER => {
            if with_picker(|p| native::tick_ms() - p.shown_at > 300).unwrap_or(false) && outside_click(hwnd) {
                anim::destroy(hwnd);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), T_WATCH);
            let taken = PICKER.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(p) = taken {
                let _ = DeleteObject(p.edit_brush.into());
                (p.on_dismiss)();
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

//! Màn chào mừng / hướng dẫn nhanh: một thẻ trắng bo góc, hai cột phím tắt (mỗi cột một huy hiệu số,
//! một khung phím, một tiêu đề và một đoạn mô tả) và nút "Tiếp tục". Thay cho hộp thoại MessageBox cũ.
//!
//! Hiện theo kiểu chặn (modal) bằng một vòng lặp tin nhắn riêng, giống `MessageBox`: hàm `show` chỉ trả về
//! sau khi người dùng đóng thẻ, nên nơi gọi vẫn viết tuần tự ("hướng dẫn trước, đóng xong mới mở Cài đặt").
//! Phím hiện trên thẻ lấy từ phím tắt người dùng đã đặt, không cố định Alt+1 / Alt+2.
//!
//! Số đo (px ở 100%): thẻ khoảng 660 x 350, thu nhỏ khoảng 15% so với ảnh thiết kế "Hướng dẫn - trắng 1x" (772 x 422).
//! Vẫn là MỘT tấm duy nhất, hai phím tắt hiện cùng lúc, không chia bước.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::gfx::{self, rect as rc};
use super::{anim, native};
use crate::hotkey;
use crate::i18n::tr;
use crate::log;

const WM_MOUSELEAVE: u32 = 0x02A3; // crate windows không có sẵn; khai báo như settings_ui / card

// ---------------------------------------------------------------- màu (0xRRGGBB, theo ảnh thiết kế)
const CARD: u32 = 0xFFFFFF;
const BORDER: u32 = 0xE4E4E7;
const INK: u32 = 0x111111;
const SUB: u32 = 0x6B6B76;
const DIVIDER: u32 = 0xEDEDEF;
const ACCENT: u32 = 0x2563EB;
const ACCENT_HOVER: u32 = 0x1D4ED8;
const ACCENT_DOWN: u32 = 0x1E40AF;
const PANEL: u32 = 0xEEF3FD;
const KEY_EDGE: u32 = 0xC7CBD4; // viền và "chân" của phím
const KEY_FACE: u32 = 0xFFFFFF;

// ---------------------------------------------------------------- số đo (px ở 100%)
const CARD_W: f32 = 660.0;
const COL_DX: f32 = 152.0; // tâm mỗi cột cách đường kẻ giữa
const COL_W: f32 = 280.0; // bề rộng chữ tối đa của một cột
const TITLE_Y: f32 = 22.0;
const TITLE_H: f32 = 40.0;
const TITLE_PX: f32 = 26.0;
const BADGE_Y: f32 = 76.0;
const BADGE_D: f32 = 24.0;
const BADGE_PX: f32 = 14.0;
const PANEL_GAP: f32 = 12.0; // từ huy hiệu xuống khung phím
const PANEL_W: f32 = 180.0; // rộng tối thiểu của khung phím
const PANEL_H: f32 = 74.0;
const PANEL_R: f32 = 16.0;
const PANEL_PADX: f32 = 18.0;
const KEY_TOP: f32 = 14.0; // từ mép trên khung xuống mép trên phím
const KEY_H: f32 = 46.0;
const KEY_MIN_W: f32 = 54.0;
const KEY_GAP: f32 = 32.0; // khoảng giữa hai phím (có dấu +)
const KEY_EDGE_W: f32 = 2.0;
const KEY_DEPTH: f32 = 5.0; // độ dày "chân" phím
const KEY_R: f32 = 10.0;
const KEY_PX: f32 = 18.0;
const HEAD_GAP: f32 = 14.0; // từ khung phím xuống tiêu đề
const HEAD_PX: f32 = 16.0;
const DESC_GAP: f32 = 8.0;
const DESC_PX: f32 = 13.0;
const DESC_PITCH: f32 = 20.0; // khoảng cách giữa hai dòng mô tả
const BTN_GAP: f32 = 20.0;
const BTN_W: f32 = 150.0;
const BTN_H: f32 = 40.0;
const BTN_R: f32 = 12.0;
const BTN_PX: f32 = 15.0;
const BOTTOM: f32 = 22.0;

// ---------------------------------------------------------------- bố cục (đã quy ra pixel thật)

struct Col {
    badge: RECT,
    digit: &'static str,
    panel: RECT,
    keys: Vec<(RECT, String)>,
    /// Tâm các dấu "+" giữa hai phím.
    pluses: Vec<(i32, i32)>,
    head: RECT,
    head_text: &'static str,
    desc: Vec<(RECT, String)>,
}

struct Geo {
    w: i32,
    h: i32,
    title: RECT,
    divider: RECT,
    cols: [Col; 2],
    btn: RECT,
    btn_text: &'static str,
}

/// "<ctrl>+<alt>+t" -> ["Ctrl", "Alt", "T"].
fn keys_of(spec: &str) -> Vec<String> {
    let k: Vec<String> = hotkey::pretty(spec).split('+').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if k.is_empty() { vec![spec.to_string()] } else { k }
}

/// Ngắt dòng theo từ cho vừa bề rộng `max_w` (chữ có dấu tiếng Việt vẫn tách theo khoảng trắng).
fn wrap(hdc: HDC, text: &str, f: HFONT, max_w: i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || gfx::measure(hdc, &cand, f, 0).0 <= max_w {
            cur = cand;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

impl Geo {
    fn build(hdc: HDC, s: f32, keys: &[Vec<String>; 2]) -> Geo {
        let px = |v: f32| (v * s).round() as i32;
        let w = px(CARD_W);
        let cx = w / 2;
        let key_f = gfx::ui(px(KEY_PX), true, false);
        let head_f = gfx::ui(px(HEAD_PX), true, false);
        let desc_f = gfx::ui(px(DESC_PX), false, false);
        let btn_f = gfx::ui(px(BTN_PX), true, false);

        let heads = [
            tr("Dịch ngay phần đang bôi đen", "Translate the selection right away"),
            tr("Bật / tắt tự dịch khi bôi đen", "Turn auto-translate on / off"),
        ];
        let descs = [
            tr(
                "Bôi đen chữ ở app nào cũng được, bấm phím này là dịch ngay.",
                "Select text in any app, press this key and it is translated instantly.",
            ),
            tr(
                "Mỗi lần bấm là đổi giữa bật và tắt, app báo ngay ở góc màn hình.",
                "Each press switches between on and off, and the app tells you right away in the corner of the screen.",
            ),
        ];
        let col_w = px(COL_W);
        let pitch = px(DESC_PITCH);
        let wrapped: Vec<Vec<String>> = descs.iter().map(|d| wrap(hdc, d, desc_f, col_w)).collect();
        // hai cột dùng chung chiều cao mô tả (tối thiểu 2 dòng như ảnh) để nút nằm ngang hàng
        let desc_lines = wrapped.iter().map(|l| l.len() as i32).max().unwrap_or(1).max(2);

        let head_h = gfx::line_height(hdc, head_f);
        let badge_d = px(BADGE_D);
        let badge_y = px(BADGE_Y);
        let panel_top = badge_y + badge_d + px(PANEL_GAP);
        let panel_h = px(PANEL_H);
        let head_top = panel_top + panel_h + px(HEAD_GAP);
        let desc_top = head_top + head_h + px(DESC_GAP);
        let desc_end = desc_top + desc_lines * pitch;
        let btn_top = desc_end + px(BTN_GAP);

        let build_col = |i: usize| -> Col {
            let center = if i == 0 { cx - px(COL_DX) } else { cx + px(COL_DX) };
            let caps: Vec<i32> = keys[i]
                .iter()
                .map(|k| (gfx::measure(hdc, k, key_f, 0).0 + px(24.0)).max(px(KEY_MIN_W)))
                .collect();
            let n = caps.len() as i32;
            let gap = if n <= 2 { px(KEY_GAP) } else { px(18.0) };
            let total = caps.iter().sum::<i32>() + gap * (n - 1).max(0);
            let panel_w = px(PANEL_W).max(total + 2 * px(PANEL_PADX));
            let key_top = panel_top + px(KEY_TOP);
            let key_h = px(KEY_H);
            let mut x = center - total / 2;
            let mut ks = Vec::new();
            let mut pluses = Vec::new();
            for (j, label) in keys[i].iter().enumerate() {
                ks.push((rc(x, key_top, caps[j], key_h), label.clone()));
                if (j as i32) < n - 1 {
                    pluses.push((x + caps[j] + gap / 2, key_top + key_h / 2 + px(1.0)));
                }
                x += caps[j] + gap;
            }
            Col {
                badge: rc(center - badge_d / 2, badge_y, badge_d, badge_d),
                digit: if i == 0 { "1" } else { "2" },
                panel: rc(center - panel_w / 2, panel_top, panel_w, panel_h),
                keys: ks,
                pluses,
                head: rc(center - col_w / 2, head_top, col_w, head_h),
                head_text: heads[i],
                desc: wrapped[i]
                    .iter()
                    .enumerate()
                    .map(|(j, t)| (rc(center - col_w / 2, desc_top + j as i32 * pitch, col_w, pitch), t.clone()))
                    .collect(),
            }
        };

        let btn_text = tr("Tiếp tục", "Continue");
        let btn_w = px(BTN_W).max(gfx::measure(hdc, btn_text, btn_f, 0).0 + px(48.0));
        let btn_h = px(BTN_H);
        let line_w = px(1.0).max(1);
        Geo {
            w,
            h: btn_top + btn_h + px(BOTTOM),
            title: rc(0, px(TITLE_Y), w, px(TITLE_H)),
            divider: rc(cx - line_w / 2, badge_y, line_w, desc_end - badge_y), // đường kẻ dừng ở hết phần mô tả, không chạm nút
            cols: [build_col(0), build_col(1)],
            btn: rc(cx - btn_w / 2, btn_top, btn_w, btn_h),
            btn_text,
        }
    }
}

// ---------------------------------------------------------------- trạng thái cửa sổ

struct Win {
    geo: Geo,
    s: f32,
    /// Bán kính bo góc của thẻ (px thật).
    radius: i32,
    hover: Cell<bool>,
    pressed: Cell<bool>,
    tracking: Cell<bool>,
    done: Cell<bool>,
}

thread_local! {
    static WIN: RefCell<Option<Rc<Win>>> = const { RefCell::new(None) };
}

fn cur() -> Option<Rc<Win>> {
    WIN.with(|w| w.borrow().clone())
}

fn loword(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn hiword(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}
fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl Win {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }

    fn paint(&self, hdc: HDC, w: i32, h: i32) {
        let g = &self.geo;
        gfx::fill_rect(hdc, rc(0, 0, w, h), CARD);
        gfx::stroke_round(hdc, 0, 0, w, h, self.radius, BORDER, 1.0);

        let centered = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
        gfx::draw_text(hdc, "SngTrans", g.title, gfx::ui(self.px(TITLE_PX), true, false), INK, centered);
        gfx::fill_rect(hdc, g.divider, DIVIDER);

        let key_f = gfx::ui(self.px(KEY_PX), true, false);
        let bar = self.px(2.0).max(2);
        let arm = self.px(9.0) / 2;
        for col in &g.cols {
            // huy hiệu số
            let b = col.badge;
            gfx::fill_ellipse(hdc, b.left, b.top, b.right - b.left, b.bottom - b.top, ACCENT);
            gfx::draw_text(hdc, col.digit, b, gfx::ui(self.px(BADGE_PX), true, false), 0xFFFFFF, centered);

            // khung nền chứa phím
            let p = col.panel;
            gfx::fill_round(hdc, p.left, p.top, p.right - p.left, p.bottom - p.top, self.px(PANEL_R), PANEL);

            // phím: nền viền + mặt trắng chừa "chân" dày hơn ở dưới
            let edge = self.px(KEY_EDGE_W).max(1);
            let depth = self.px(KEY_DEPTH).max(2);
            for (r, label) in &col.keys {
                let (kw, kh) = (r.right - r.left, r.bottom - r.top);
                gfx::fill_round(hdc, r.left, r.top, kw, kh, self.px(KEY_R), KEY_EDGE);
                let face = rc(r.left + edge, r.top + edge, kw - 2 * edge, kh - edge - depth);
                gfx::fill_round(hdc, face.left, face.top, face.right - face.left, face.bottom - face.top, self.px(KEY_R - 2.0), KEY_FACE);
                gfx::draw_text(hdc, label, face, key_f, INK, centered);
            }
            for &(cx, cy) in &col.pluses {
                gfx::fill_rect(hdc, rc(cx - arm, cy - bar / 2, 2 * arm + 1, bar), ACCENT);
                gfx::fill_rect(hdc, rc(cx - bar / 2, cy - arm, bar, 2 * arm + 1), ACCENT);
            }

            // tiêu đề và mô tả
            gfx::draw_text(hdc, col.head_text, col.head, gfx::ui(self.px(HEAD_PX), true, false), INK, centered | DT_END_ELLIPSIS);
            let desc_f = gfx::ui(self.px(DESC_PX), false, false);
            for (r, line) in &col.desc {
                gfx::draw_text(hdc, line, *r, desc_f, SUB, centered);
            }
        }

        // nút Tiếp tục
        let bg = if self.pressed.get() && self.hover.get() {
            ACCENT_DOWN
        } else if self.hover.get() {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        let r = g.btn;
        gfx::fill_round(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, self.px(BTN_R), bg);
        gfx::draw_text(hdc, g.btn_text, r, gfx::ui(self.px(BTN_PX), true, false), 0xFFFFFF, centered);
    }
}

fn repaint(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

// ---------------------------------------------------------------- tạo và chạy

/// Hiện màn chào mừng và chờ đến khi người dùng đóng. `hotkey` / `toggle` là hai phím tắt hiện hành.
/// Trả về `true` nếu thẻ đã hiện (và đã được đóng), `false` nếu không dựng được cửa sổ (đã ghi nhật ký lý do).
pub fn show(hotkey: &str, toggle: &str) -> bool {
    if cur().is_some() {
        return true; // đang hiện rồi
    }
    unsafe {
        let Some(hwnd) = create(hotkey, toggle) else { return false };
        let Some(win) = cur() else { return false };
        log::info("đã hiện màn hướng dẫn");
        let mut msg = MSG::default();
        while !win.done.get() {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                if r.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32); // thoát app giữa chừng: chuyển tiếp cho vòng lặp ngoài
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    WIN.with(|w| *w.borrow_mut() = None);
    log::info("đã đóng màn hướng dẫn");
    true
}

unsafe fn create(hotkey: &str, toggle: &str) -> Option<HWND> {
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let (cx, cy) = native::cursor_pos();
    let dpi = native::dpi_at(cx, cy);
    let wa = native::work_area_at(cx, cy);
    let keys = [keys_of(hotkey), keys_of(toggle)];

    // dựng bố cục; màn nhỏ thì thu cả thẻ lại cho vừa
    let mut s = dpi as f32 / 96.0;
    let hdc = GetDC(None);
    let mut geo = Geo::build(hdc, s, &keys);
    let (aw, ah) = (wa.2 - wa.0 - 40, wa.3 - wa.1 - 40);
    if geo.w > aw || geo.h > ah {
        s *= (aw as f32 / geo.w as f32).min(ah as f32 / geo.h as f32).max(0.3);
        geo = Geo::build(hdc, s, &keys);
    }
    ReleaseDC(None, hdc);

    let class = w!("SngTransWelcome");
    let icon = LoadImageW(Some(hinst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED)
        .map(|h| HICON(h.0))
        .unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hIcon: icon,
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassExW(&wc); // đăng ký lại thì bị bỏ qua

    let x = wa.0 + ((wa.2 - wa.0) - geo.w) / 2;
    let y = wa.1 + ((wa.3 - wa.1) - geo.h) / 2;
    let title = native::to_wide(tr("Chào mừng đến với SngTrans", "Welcome to SngTrans"));
    let hwnd = match CreateWindowExW(
        WS_EX_APPWINDOW, class, PCWSTR(title.as_ptr()), WS_POPUP, x, y, geo.w, geo.h, None, None, Some(hinst.into()), None,
    ) {
        Ok(h) => h,
        Err(e) => {
            log::error("không tạo được cửa sổ hướng dẫn", Some(&e));
            return None;
        }
    };

    // Win11: DWM tự bo góc (8px) và vẽ viền; Win10: cắt vùng bo góc lớn hơn
    let win11 = native::is_win11();
    native::set_rounded_border(hwnd, gfx::bgr(BORDER));
    let radius = if win11 { (8.0 * dpi as f32 / 96.0).round() as i32 } else { (14.0 * s).round() as i32 };
    if !win11 {
        let rgn = CreateRoundRectRgn(0, 0, geo.w + 1, geo.h + 1, radius * 2, radius * 2);
        SetWindowRgn(hwnd, Some(rgn), true); // hệ thống giữ và tự giải phóng vùng này
    }

    let win = Win { geo, s, radius, hover: Cell::new(false), pressed: Cell::new(false), tracking: Cell::new(false), done: Cell::new(false) };
    WIN.with(|w| *w.borrow_mut() = Some(Rc::new(win)));
    anim::show(hwnd, SW_SHOW, (12.0 * s).round() as i32);
    native::force_foreground(hwnd);
    Some(hwnd)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(win) = cur() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam); // đang tạo cửa sổ
    };
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            gfx::paint_buffered(hwnd, |mem, w, h| win.paint(mem, w, h));
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(hwnd, &mut pt);
                if inside(&win.geo.btn, pt.x, pt.y) {
                    SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return LRESULT(1);
                }
            }
        }
        WM_MOUSEMOVE => {
            let over = inside(&win.geo.btn, loword(lparam), hiword(lparam));
            if over != win.hover.get() {
                win.hover.set(over);
                repaint(hwnd);
            }
            if !win.tracking.get() {
                win.tracking.set(true);
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            win.tracking.set(false);
            if win.hover.get() {
                win.hover.set(false);
                repaint(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            if inside(&win.geo.btn, loword(lparam), hiword(lparam)) {
                win.pressed.set(true);
                let _ = SetCapture(hwnd);
                repaint(hwnd);
            } else {
                // thẻ không có thanh tiêu đề: kéo ở chỗ trống để di chuyển
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if win.pressed.get() {
                win.pressed.set(false);
                let _ = ReleaseCapture();
                if inside(&win.geo.btn, loword(lparam), hiword(lparam)) {
                    anim::destroy(hwnd);
                } else {
                    repaint(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            // Esc / Enter / Space = Tiếp tục; Alt+F4 cũng đóng (cửa sổ không có menu hệ thống)
            let vk = wparam.0 as u32;
            if matches!(vk, 0x1B | 0x0D | 0x20) || (msg == WM_SYSKEYDOWN && vk == 0x73) {
                anim::destroy(hwnd);
                return LRESULT(0);
            }
        }
        WM_DESTROY => win.done.set(true),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

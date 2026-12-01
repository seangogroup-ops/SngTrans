//! Hoạt ảnh mở / đóng dùng chung cho mọi cửa sổ tự vẽ (menu, danh sách ngôn ngữ, Cài đặt, màn chào).
//!
//! * Mở: `show` hiện cửa sổ trong suốt rồi mờ rõ dần và trượt nhẹ về chỗ (ease-out).
//! * Đóng: `destroy` chụp nguyên cửa sổ vào một \"bóng\" (cửa sổ phân lớp, click xuyên qua), huỷ cửa sổ thật ngay,
//!   rồi cho bóng mờ dần và trượt nhẹ. Cửa sổ thật huỷ như cũ nên mọi trạng thái, callback, thứ tự đóng của code gọi
//!   không đổi; hoạt ảnh nằm hoàn toàn bên ngoài.
//!
//! Hẹn giờ dùng `SetTimer` có hàm gọi lại nên không phải sửa `wndproc` của cửa sổ nào. Tắt \"Animation effects\"
//! trong Windows thì mọi hàm ở đây quay về hiện / đóng tức thì.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Once;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::native;

/// Nhịp khung hình. `SetTimer` bám nhịp đồng hồ hệ thống (thường ~15,6 ms): đặt 16 ms thì hay phải chờ 2 nhịp
/// (~31 ms, chừng 32 khung/giây, lúc đóng 110 ms chỉ còn 3 – 4 khung), đặt 15 ms thì mỗi nhịp một khung (~64 khung/giây).
/// Máy có app khác hạ độ phân giải đồng hồ xuống 1 ms thì 15 ms cũng chỉ ~66 khung/giây. Hoạt ảnh tính theo thời gian
/// thật nên đổi nhịp không làm lệch tổng thời lượng.
pub const FRAME_MS: u32 = 15;
const SHOW_MS: f32 = 170.0;
const HIDE_MS: f32 = 110.0;
/// Quãng trượt khi đóng (đơn vị 96 dpi).
const HIDE_SLIDE: f32 = 6.0;

const T_SHOW: usize = 0x5A01;
const T_GHOST: usize = 0x5A02;

static GHOST_CLASS: Once = Once::new();

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_quad(t: f32) -> f32 {
    t * t
}

/// Người dùng tắt \"Animation effects\" trong Windows thì không chạy hoạt ảnh.
pub fn enabled() -> bool {
    unsafe {
        let mut on: i32 = 1;
        let ok = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut i32 as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();
        !ok || on != 0
    }
}

unsafe fn set_layered(hwnd: HWND, on: bool) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let flag = WS_EX_LAYERED.0 as isize;
    let new = if on { ex | flag } else { ex & !flag };
    if new != ex {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
    }
}

unsafe fn dwm_set(hwnd: HWND, attr: i32, v: i32) {
    let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(attr), &v as *const i32 as *const c_void, 4);
}

/// Trả lại DC bộ nhớ và bitmap của một bóng (hoặc của lần chụp hỏng).
unsafe fn free_capture(mem: HDC, bmp: HBITMAP, old: HGDIOBJ) {
    SelectObject(mem, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
}

// ---------------------------------------------------------------- mở

struct Show {
    start: Instant,
    rest: (i32, i32),
    dy: i32,
    last_a: i32,
    last_y: i32,
}

thread_local! {
    static SHOWS: RefCell<HashMap<isize, Show>> = RefCell::new(HashMap::new());
    static GHOSTS: RefCell<Vec<Ghost>> = const { RefCell::new(Vec::new()) };
}

/// Thay cho `ShowWindow(hwnd, cmd)`: hiện cửa sổ bằng hiệu ứng mờ dần + trượt `dy` px (dương: trồi lên từ dưới,
/// âm: sa xuống từ trên) về đúng chỗ đã đặt. Cửa sổ nên đã được đặt vị trí và kích thước cuối trước khi gọi.
pub fn show(hwnd: HWND, cmd: SHOW_WINDOW_CMD, dy: i32) {
    unsafe {
        if !enabled() {
            let _ = ShowWindow(hwnd, cmd);
            return;
        }
        // Cửa sổ có khung đã có hiệu ứng riêng của hệ thống; tắt đi để không chồng hai hiệu ứng lên nhau.
        dwm_set(hwnd, 3, 1); // DWMWA_TRANSITIONS_FORCEDISABLED
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        set_layered(hwnd, true);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = SetWindowPos(hwnd, None, r.left, r.top + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, cmd);
        // Vẽ nội dung lần đầu ngay bây giờ (cửa sổ còn trong suốt) để thời gian vẽ không ăn vào 170 ms của hoạt ảnh,
        // nếu không hộp nặng như Cài đặt sẽ nhảy cóc mấy khung đầu.
        let _ = UpdateWindow(hwnd);
        SHOWS.with(|s| {
            if let Ok(mut m) = s.try_borrow_mut() {
                m.retain(|k, _| IsWindow(Some(HWND(*k as *mut c_void))).as_bool()); // dọn mục của cửa sổ đã mất
                m.insert(hwnd.0 as isize, Show { start: Instant::now(), rest: (r.left, r.top), dy, last_a: 0, last_y: r.top + dy });
            }
        });
        SetTimer(Some(hwnd), T_SHOW, FRAME_MS, Some(show_tick));
    }
}

unsafe extern "system" fn show_tick(hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    let key = hwnd.0 as isize;
    // Lấy số liệu ra rồi nhả mượn trước khi gọi hệ thống: SetWindowPos có thể gọi ngược vào wndproc của cửa sổ.
    let step = SHOWS.with(|s| {
        let mut m = s.try_borrow_mut().ok()?;
        let a = m.get_mut(&key)?;
        let t = (a.start.elapsed().as_secs_f32() * 1000.0 / SHOW_MS).clamp(0.0, 1.0);
        let e = ease_out_cubic(t);
        let alpha = (255.0 * e).round() as i32;
        let y = a.rest.1 + (a.dy as f32 * (1.0 - e)).round() as i32;
        let out = (alpha != a.last_a, alpha, y != a.last_y, y, a.rest, t >= 1.0);
        a.last_a = alpha;
        a.last_y = y;
        Some(out)
    });
    let Some((a_changed, alpha, y_changed, y, rest, done)) = step else {
        let _ = KillTimer(Some(hwnd), id);
        return;
    };
    if done {
        let _ = KillTimer(Some(hwnd), id);
        SHOWS.with(|s| {
            if let Ok(mut m) = s.try_borrow_mut() {
                m.remove(&key);
            }
        });
        let _ = SetWindowPos(hwnd, None, rest.0, rest.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        set_layered(hwnd, false); // trả về cửa sổ thường để giữ bóng đổ của hệ thống
        let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
        return;
    }
    if a_changed {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha.clamp(0, 255) as u8, LWA_ALPHA);
    }
    if y_changed {
        let _ = SetWindowPos(hwnd, None, rest.0, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

// ---------------------------------------------------------------- đóng

struct Ghost {
    hwnd: HWND,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    dy: i32,
    start: Instant,
    last_a: i32,
    last_y: i32,
}

unsafe extern "system" fn ghost_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Thay cho `DestroyWindow(hwnd)`: cửa sổ thật bị huỷ ngay như cũ, còn người dùng thấy nó mờ dần rồi mới biến mất.
pub fn destroy(hwnd: HWND) {
    SHOWS.with(|s| {
        if let Ok(mut m) = s.try_borrow_mut() {
            m.remove(&(hwnd.0 as isize));
        }
    });
    ghost_out(hwnd); // phải dựng bóng trước khi huỷ để không có khung hình nào bị hở
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Phần nhìn thấy của cửa sổ (không tính viền co giãn vô hình của cửa sổ có khung).
unsafe fn visible_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let ok = DwmGetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(9), &mut r as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32).is_ok();
    if !ok || r.right <= r.left || r.bottom <= r.top {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

fn ghost_out(src: HWND) {
    if !enabled() {
        return;
    }
    unsafe {
        if src.0.is_null() || !IsWindowVisible(src).as_bool() || IsIconic(src).as_bool() {
            return;
        }
        let r = visible_rect(src);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        // chụp phần màn hình mà cửa sổ đang che
        let scr = GetDC(None);
        let mem = CreateCompatibleDC(Some(scr));
        let bmp = CreateCompatibleBitmap(scr, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(scr), r.left, r.top, SRCCOPY | CAPTUREBLT).is_ok();
        ReleaseDC(None, scr);
        if !ok {
            free_capture(mem, bmp, old);
            return;
        }

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("SngTransGhost");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(ghost_proc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        GHOST_CLASS.call_once(|| {
            RegisterClassExW(&wc);
        });
        let Ok(g) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class, w!(""), WS_POPUP, r.left, r.top, w, h, None, None, Some(hinst.into()), None,
        ) else {
            free_capture(mem, bmp, old);
            return;
        };
        // Bóng tự mờ dần; không để DWM chạy thêm hiệu ứng hiện / đóng mặc định của nó chồng lên.
        dwm_set(g, 3, 1); // DWMWA_TRANSITIONS_FORCEDISABLED
        // Giữ đúng dáng bo góc: Win11 để hệ thống bo (viền nằm sẵn trong ảnh chụp), Win10 chép vùng cắt của cửa sổ gốc.
        if native::is_win11() {
            dwm_set(g, 33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
            dwm_set(g, 34, 0xFFFF_FFFEu32 as i32); // DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE
        } else {
            let rgn = CreateRectRgn(0, 0, 0, 0);
            if GetWindowRgn(src, rgn).0 != 0 {
                SetWindowRgn(g, Some(rgn), false); // hệ thống giữ và tự giải phóng vùng này
            } else {
                let _ = DeleteObject(rgn.into());
            }
        }
        let dy = (HIDE_SLIDE * native::dpi_of_window(src) as f32 / 96.0).round() as i32;
        paint_ghost(g, mem, w, h, r.left, r.top, 255);
        let _ = ShowWindow(g, SW_SHOWNOACTIVATE);
        GHOSTS.with(|v| {
            if let Ok(mut v) = v.try_borrow_mut() {
                v.push(Ghost { hwnd: g, mem, bmp, old, w, h, x: r.left, y: r.top, dy, start: Instant::now(), last_a: 255, last_y: r.top });
            }
        });
        SetTimer(Some(g), T_GHOST, FRAME_MS, Some(ghost_tick));
    }
}

unsafe fn paint_ghost(g: HWND, mem: HDC, w: i32, h: i32, x: i32, y: i32, alpha: i32) {
    let pos = POINT { x, y };
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha.clamp(0, 255) as u8, AlphaFormat: 0 };
    let _ = UpdateLayeredWindow(g, None, Some(&pos), Some(&size), Some(mem), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
}

unsafe extern "system" fn ghost_tick(hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    // số liệu của khung này; nhả mượn trước khi gọi hệ thống
    let step = GHOSTS.with(|v| {
        let mut v = v.try_borrow_mut().ok()?;
        let g = v.iter_mut().find(|g| g.hwnd == hwnd)?;
        let t = (g.start.elapsed().as_secs_f32() * 1000.0 / HIDE_MS).clamp(0.0, 1.0);
        let e = ease_in_quad(t);
        let alpha = (255.0 * (1.0 - e)).round() as i32;
        let y = g.y + (g.dy as f32 * e).round() as i32;
        let changed = alpha != g.last_a || y != g.last_y;
        g.last_a = alpha;
        g.last_y = y;
        Some((changed, g.mem, g.w, g.h, g.x, y, alpha, t >= 1.0))
    });
    let Some((changed, mem, w, h, x, y, alpha, done)) = step else {
        let _ = KillTimer(Some(hwnd), id);
        let _ = DestroyWindow(hwnd);
        return;
    };
    if done {
        let _ = KillTimer(Some(hwnd), id);
        let _ = DestroyWindow(hwnd);
        let gone = GHOSTS.with(|v| {
            let mut v = v.try_borrow_mut().ok()?;
            let i = v.iter().position(|g| g.hwnd == hwnd)?;
            Some(v.remove(i))
        });
        if let Some(g) = gone {
            free_capture(g.mem, g.bmp, g.old);
        }
        return;
    }
    if changed {
        paint_ghost(hwnd, mem, w, h, x, y, alpha);
    }
}

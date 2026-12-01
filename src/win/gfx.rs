//! Vẽ bằng GDI (chữ) + GDI+ (hình bo góc khử răng cưa). Màu viết dạng 0xRRGGBB cho dễ đọc.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Once;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use super::native::to_wide;

pub const UI_FONT: &str = "Segoe UI";
pub const ICON_FONT: &str = "Segoe MDL2 Assets";

pub fn colorref(c: u32) -> COLORREF {
    COLORREF(((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF))
}
/// 0xRRGGBB -> 0xBBGGRR dùng cho DWM.
pub fn bgr(c: u32) -> i32 {
    (((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)) as i32
}
pub(crate) fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | (c & 0xFFFFFF)
}

/// Trộn hai màu theo tỉ lệ t (0..1).
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| -> f32 { ((a >> s) & 0xFF) as f32 * (1.0 - t) + ((b >> s) & 0xFF) as f32 * t };
    ((ch(16) as u32) << 16) | ((ch(8) as u32) << 8) | (ch(0) as u32)
}

// ---------------------------------------------------------------- phông

thread_local! {
    static FONTS: RefCell<HashMap<(&'static str, i32, i32, bool), HFONT>> = RefCell::new(HashMap::new());
}

/// Phông theo chiều cao pixel (đã nhân tỉ lệ). weight: 400 thường, 600 đậm vừa.
pub fn font(name: &'static str, px: i32, weight: i32, italic: bool) -> HFONT {
    FONTS.with(|f| {
        let key = (name, px, weight, italic);
        if let Some(h) = f.borrow().get(&key) {
            return *h;
        }
        let face = to_wide(name);
        let h = unsafe {
            CreateFontW(
                -px, 0, 0, 0, weight, italic as u32, 0, 0, DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32, PCWSTR(face.as_ptr()),
            )
        };
        f.borrow_mut().insert(key, h);
        h
    })
}

pub fn ui(px: i32, bold: bool, italic: bool) -> HFONT {
    font(UI_FONT, px, if bold { 600 } else { 400 }, italic)
}
/// Segoe Fluent Icons (Win11) nếu máy có, không thì Segoe MDL2 Assets (Win10).
fn icon_family() -> &'static str {
    static FAM: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FAM.get_or_init(|| unsafe {
        let hdc = CreateCompatibleDC(None);
        let face = to_wide("Segoe Fluent Icons");
        let f = CreateFontW(
            -16, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32, PCWSTR(face.as_ptr()),
        );
        let old = SelectObject(hdc, f.into());
        let mut buf = [0u16; 64];
        let n = GetTextFaceW(hdc, Some(&mut buf));
        let got = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        SelectObject(hdc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(hdc);
        if got.eq_ignore_ascii_case("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { ICON_FONT }
    })
}

pub fn icon(px: i32) -> HFONT {
    font(icon_family(), px, 400, false)
}

// ---------------------------------------------------------------- chữ

pub const TEXT_FLAGS: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_NOPREFIX.0 | DT_WORDBREAK.0);

pub fn draw_text(hdc: HDC, text: &str, rect: RECT, f: HFONT, color: u32, flags: DRAW_TEXT_FORMAT) {
    unsafe {
        let old = SelectObject(hdc, f.into());
        SetTextColor(hdc, colorref(color));
        SetBkMode(hdc, TRANSPARENT);
        let mut w: Vec<u16> = text.encode_utf16().collect();
        let mut r = rect;
        DrawTextW(hdc, &mut w, &mut r, flags | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

/// Đo chữ: (rộng, cao). max_w > 0 thì tự xuống dòng theo bề rộng đó.
pub fn measure(hdc: HDC, text: &str, f: HFONT, max_w: i32) -> (i32, i32) {
    unsafe {
        let old = SelectObject(hdc, f.into());
        let mut w: Vec<u16> = text.encode_utf16().collect();
        if w.is_empty() {
            w.push(b' ' as u16);
        }
        let mut r = RECT { left: 0, top: 0, right: if max_w > 0 { max_w } else { 0 }, bottom: 0 };
        let flags = if max_w > 0 { DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX } else { DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX };
        DrawTextW(hdc, &mut w, &mut r, flags);
        SelectObject(hdc, old);
        (r.right - r.left, r.bottom - r.top)
    }
}

pub fn line_height(hdc: HDC, f: HFONT) -> i32 {
    measure(hdc, "Ag", f, 0).1
}

/// (số dòng, cao một dòng): số dòng tối đa `max_lines` để hiện `text` trong bề rộng `w`;
/// chữ dài hơn sẽ bị cắt bằng "…" khi vẽ. Trả cả cao một dòng để nơi gọi khỏi đo lại.
pub fn fit_lines(hdc: HDC, text: &str, f: HFONT, w: i32, max_lines: i32) -> (i32, i32) {
    let lh = line_height(hdc, f).max(1);
    let (_, h) = measure(hdc, text, f, w);
    (((h + lh / 2) / lh).clamp(1, max_lines), lh)
}

// ---------------------------------------------------------------- GDI+

static GDIP: Once = Once::new();

pub fn init_gdiplus() {
    GDIP.call_once(|| unsafe {
        let mut token = 0usize;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut out = GdiplusStartupOutput::default();
        GdiplusStartup(&mut token, &input, &mut out);
    });
}

pub(crate) unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut path: *mut GpPath = std::ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let r = r.min(w / 2.0).min(h / 2.0).max(0.1);
    let d = r * 2.0;
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

thread_local! {
    /// Vùng cắt áp cho các hình GDI+ (GDI+ không tự theo vùng cắt của HDC).
    static GP_CLIP: std::cell::Cell<Option<RECT>> = const { std::cell::Cell::new(None) };
}

/// Cắt mọi thứ vẽ sau đó (cả chữ GDI lẫn hình GDI+) vào hình chữ nhật r. Trả về mã để `pop_clip` khôi phục.
pub fn push_clip(hdc: HDC, r: RECT) -> i32 {
    unsafe {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, r.left, r.top, r.right, r.bottom);
        GP_CLIP.with(|c| c.set(Some(r)));
        saved
    }
}

pub fn pop_clip(hdc: HDC, saved: i32) {
    unsafe {
        let _ = RestoreDC(hdc, saved);
    }
    GP_CLIP.with(|c| c.set(None));
}

thread_local! {
    /// Đối tượng GDI+ dùng chung trong một lượt `paint_buffered` (tạo một lần thay vì mỗi hình một lần).
    static GP_CACHE: std::cell::Cell<(isize, *mut GpGraphics)> = const { std::cell::Cell::new((0, std::ptr::null_mut())) };
}

/// Tạo đối tượng GDI+ cho `hdc` với khử răng cưa; None nếu GDI+ không tạo được.
unsafe fn new_graphics(hdc: HDC) -> Option<*mut GpGraphics> {
    init_gdiplus();
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if GdipCreateFromHDC(hdc, &mut g).0 != 0 || g.is_null() {
        return None;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    Some(g)
}

/// Áp vùng cắt hiện hành (`push_clip`) lên đối tượng GDI+, hoặc bỏ vùng cắt nếu không có.
unsafe fn apply_clip(g: *mut GpGraphics) {
    match GP_CLIP.with(|c| c.get()) {
        Some(c) => {
            GdipSetClipRectI(g, c.left, c.top, c.right - c.left, c.bottom - c.top, CombineModeReplace);
        }
        None => {
            GdipResetClip(g);
        }
    }
}

fn begin_graphics(hdc: HDC) {
    if let Some(g) = unsafe { new_graphics(hdc) } {
        GP_CACHE.with(|c| c.set((hdc.0 as isize, g)));
    }
}

fn end_graphics() {
    let (_, g) = GP_CACHE.with(|c| c.replace((0, std::ptr::null_mut())));
    if !g.is_null() {
        unsafe {
            GdipDeleteGraphics(g);
        }
    }
}

pub(crate) fn with_graphics(hdc: HDC, f: impl FnOnce(*mut GpGraphics)) {
    let (key, cached) = GP_CACHE.with(|c| c.get());
    unsafe {
        if !cached.is_null() && key == hdc.0 as isize {
            apply_clip(cached); // đối tượng dùng chung cả lượt vẽ nên phải áp lại vùng cắt cho từng hình
            f(cached);
        } else if let Some(g) = new_graphics(hdc) {
            apply_clip(g);
            f(g);
            GdipDeleteGraphics(g);
        }
    }
}

/// Vẽ qua bitmap đệm rồi chép một lần ra cửa sổ (không nhấp nháy). `f(hdc, rộng, cao)` vẽ vào bộ đệm.
/// Dùng trong `WM_PAINT` của mọi cửa sổ tự vẽ.
pub fn paint_buffered(hwnd: HWND, f: impl FnOnce(HDC, i32, i32)) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let (w, h) = (cr.right - cr.left, cr.bottom - cr.top);
        if w > 0 && h > 0 {
            let mem = CreateCompatibleDC(Some(hdc));
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp.into());
            begin_graphics(mem);
            f(mem, w, h);
            end_graphics();
            let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Tô hình chữ nhật bo góc. (x, y, w, h) theo pixel.
pub fn fill_round(hdc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
    with_graphics(hdc, |g| unsafe {
        let path = round_path(x as f32, y as f32, w as f32, h as f32, radius as f32);
        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(color, 255), &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
        GdipDeletePath(path);
    });
}

/// Viền hình chữ nhật bo góc (nét 1px nằm gọn bên trong khung).
pub fn stroke_round(hdc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32, width: f32) {
    with_graphics(hdc, |g| unsafe {
        let half = width / 2.0;
        let path = round_path(x as f32 + half, y as f32 + half, w as f32 - width, h as f32 - width, radius as f32);
        let mut pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(color, 255), width, UnitPixel, &mut pen);
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
        GdipDeletePath(path);
    });
}

pub fn fill_rect(hdc: HDC, r: RECT, color: u32) {
    unsafe {
        let b = CreateSolidBrush(colorref(color));
        FillRect(hdc, &r, b);
        let _ = DeleteObject(b.into());
    }
}

pub fn rect(l: i32, t: i32, w: i32, h: i32) -> RECT {
    RECT { left: l, top: t, right: l + w, bottom: t + h }
}

/// Tô hình tròn/elip (núm công tắc).
pub fn fill_ellipse(hdc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
    with_graphics(hdc, |g| unsafe {
        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(color, 255), &mut brush);
        GdipFillEllipseI(g, brush as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(brush as *mut GpBrush);
    });
}

/// Hình chữ nhật bo góc tô chuyển màu chéo từ góc trên trái sang góc dưới phải (logo).
pub fn fill_round_gradient(hdc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32, c1: u32, c2: u32) {
    with_graphics(hdc, |g| unsafe {
        let path = round_path(x as f32, y as f32, w as f32, h as f32, radius as f32);
        let mut brush: *mut GpLineGradient = std::ptr::null_mut();
        let p1 = Point { X: x, Y: y };
        let p2 = Point { X: x + w, Y: y + h };
        GdipCreateLineBrushI(&p1, &p2, argb(c1, 255), argb(c2, 255), WrapModeTile, &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
        GdipDeletePath(path);
    });
}

/// Các hình bo góc tô bằng dải chuyển màu lặp (c1 -> c2 -> c1) bắt đầu tại x = wave_x0, mỗi chu kỳ dài wave_w px:
/// dịch wave_x0 theo thời gian sẽ ra vệt sáng chạy ngang (khung chờ dịch). Mọi khối dùng chung một brush
/// (tạo một lần cho cả lượt, không phải một brush mỗi khối). `shapes` là (x, y, rộng, cao, bo góc) theo pixel.
pub fn fill_round_wave_all(hdc: HDC, shapes: &[(i32, i32, i32, i32, i32)], wave_x0: f32, wave_w: f32, c1: u32, c2: u32) {
    with_graphics(hdc, |g| unsafe {
        let mut brush: *mut GpLineGradient = std::ptr::null_mut();
        let p1 = PointF { X: wave_x0, Y: 0.0 };
        let p2 = PointF { X: wave_x0 + wave_w, Y: 0.0 };
        GdipCreateLineBrush(&p1, &p2, argb(c1, 255), argb(c2, 255), WrapModeTile, &mut brush);
        if brush.is_null() {
            return; // không tạo được brush thì bỏ qua lượt vẽ này, không làm sập app
        }
        let colors = [argb(c1, 255), argb(c2, 255), argb(c1, 255)];
        let pos = [0.0f32, 0.5, 1.0];
        GdipSetLinePresetBlend(brush, colors.as_ptr(), pos.as_ptr(), 3);
        for &(x, y, w, h, r) in shapes {
            let path = round_path(x as f32, y as f32, w as f32, h as f32, r as f32);
            GdipFillPath(g, brush as *mut GpBrush, path);
            GdipDeletePath(path);
        }
        GdipDeleteBrush(brush as *mut GpBrush);
    });
}

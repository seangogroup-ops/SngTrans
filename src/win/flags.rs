//! Cờ quốc gia vẽ bằng GDI+ (không cần ảnh). Toạ độ cờ theo khung 30x20, vẽ thẳng vào HDC.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::GdiPlus::*;

use super::gfx::{argb, round_path, with_graphics};

const KNOWN: &[&str] = &[
    "vi", "en", "ja", "ko", "zh", "zh-CN", "zh-TW", "fr", "de", "es", "pt", "it", "ru", "th", "id", "ar", "hi",
    "tr", "nl", "pl", "uk", "sv", "ms", "tl", "el", "cs", "he",
    "ro", "hu", "da", "no", "fi", "bg", "hr", "sr", "sk", "sl", "lt", "lv", "et", "be", "mk", "bs", "sq", "ca", "eu",
    "gl", "is", "ga", "cy", "la", "eo", "fa", "ur", "bn", "ta", "te", "mr", "gu", "kn", "ml", "pa", "ne", "si", "km",
    "lo", "my", "mn", "kk", "uz", "az", "ka", "hy", "af", "sw", "zu", "am",
];

fn resolve(code: Option<&str>) -> &'static str {
    let Some(code) = code.filter(|c| !c.is_empty() && *c != "auto") else { return "globe" };
    if let Some(k) = KNOWN.iter().find(|k| **k == code) {
        return k;
    }
    let mut b = crate::langs::base(code);
    if b == "iw" {
        b = "he".into();
    }
    KNOWN.iter().find(|k| **k == b).copied().unwrap_or("globe")
}

struct P(*mut GpGraphics);

impl P {
    unsafe fn rect(&self, c: u32, x: f32, y: f32, w: f32, h: f32) {
        let mut b: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(c, 255), &mut b);
        GdipFillRectangle(self.0, b as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    unsafe fn circle(&self, c: u32, cx: f32, cy: f32, r: f32) {
        let mut b: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(c, 255), &mut b);
        GdipFillEllipse(self.0, b as *mut GpBrush, cx - r, cy - r, 2.0 * r, 2.0 * r);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    unsafe fn pen(&self, c: u32, w: f32) -> *mut GpPen {
        let mut p: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(c, 255), w, UnitWorld, &mut p);
        p
    }
    unsafe fn ring(&self, c: u32, cx: f32, cy: f32, r: f32, w: f32) {
        let p = self.pen(c, w);
        GdipDrawEllipse(self.0, p, cx - r, cy - r, 2.0 * r, 2.0 * r);
        GdipDeletePen(p);
    }
    unsafe fn line(&self, c: u32, w: f32, x1: f32, y1: f32, x2: f32, y2: f32) {
        let p = self.pen(c, w);
        GdipDrawLine(self.0, p, x1, y1, x2, y2);
        GdipDeletePen(p);
    }
    unsafe fn poly(&self, c: u32, xy: &[f32]) {
        let pts: Vec<PointF> = xy.chunks_exact(2).map(|p| PointF { X: p[0], Y: p[1] }).collect();
        let mut b: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(c, 255), &mut b);
        GdipFillPolygon(self.0, b as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    unsafe fn pie(&self, c: u32, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) {
        let mut b: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(c, 255), &mut b);
        GdipFillPie(self.0, b as *mut GpBrush, x, y, w, h, start, sweep);
        GdipDeleteBrush(b as *mut GpBrush);
    }
    unsafe fn pill(&self, c: u32, x: f32, y: f32, w: f32, h: f32) {
        let path = round_path(x, y, w, h, h / 2.0);
        let mut b: *mut GpSolidFill = std::ptr::null_mut();
        GdipCreateSolidFill(argb(c, 255), &mut b);
        GdipFillPath(self.0, b as *mut GpBrush, path);
        GdipDeleteBrush(b as *mut GpBrush);
        GdipDeletePath(path);
    }
}

thread_local! {
    /// Cờ đã vẽ sẵn thành ảnh GDI+ theo (cờ, rộng, cao) pixel: lần sau chỉ chép ra, khỏi dựng lại hình vector.
    /// Cờ chỉ có ~28 loại và vài cỡ nên bảng nhỏ; `CACHE_MAX` chỉ là chốt an toàn khi đổi DPI nhiều lần.
    static CACHE: RefCell<HashMap<(&'static str, i32, i32), *mut GpBitmap>> = RefCell::new(HashMap::new());
}
const CACHE_MAX: usize = 256;

/// PixelFormat32bppPARGB (crate `windows` không có hằng số này): 11 | 32 bit << 8 | cờ alpha, alpha nhân sẵn, GDI.
const PARGB: i32 = (11 | (32 << 8) | PixelFormatAlpha | PixelFormatPAlpha | PixelFormatGDI) as i32;

/// Vẽ cờ vector (bo góc) thẳng vào `g` tại ô (x, y, w, h).
unsafe fn paint_vector(g: *mut GpGraphics, which: &str, x: i32, y: i32, w: i32, h: i32) {
    GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    let clip = round_path(x as f32, y as f32, w as f32, h as f32, (h as f32 * 0.2).max(2.0));
    GdipSetClipPath(g, clip, CombineModeIntersect);
    GdipDeletePath(clip);
    GdipTranslateWorldTransform(g, x as f32, y as f32, MatrixOrderPrepend);
    GdipScaleWorldTransform(g, w as f32 / 30.0, h as f32 / 20.0, MatrixOrderPrepend);
    paint(&P(g), which);
}

/// Dựng cờ thành ảnh w×h nền trong suốt. None nếu GDI+ không tạo được ảnh (khi đó vẽ vector trực tiếp).
unsafe fn render(which: &str, w: i32, h: i32) -> Option<*mut GpBitmap> {
    let mut bmp: *mut GpBitmap = std::ptr::null_mut();
    if GdipCreateBitmapFromScan0(w, h, 0, PARGB, None, &mut bmp).0 != 0 || bmp.is_null() {
        return None;
    }
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g).0 != 0 || g.is_null() {
        GdipDisposeImage(bmp as *mut GpImage);
        return None;
    }
    GdipSetPageUnit(g, UnitPixel);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    paint_vector(g, which, 0, 0, w, h);
    GdipDeleteGraphics(g);
    Some(bmp)
}

/// Ảnh cờ trong bảng (dựng lần đầu nếu chưa có).
unsafe fn cached(which: &'static str, w: i32, h: i32) -> Option<*mut GpBitmap> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(b) = c.get(&(which, w, h)) {
            return Some(*b);
        }
        let b = render(which, w, h)?;
        if c.len() >= CACHE_MAX {
            for (_, old) in c.drain() {
                GdipDisposeImage(old as *mut GpImage);
            }
        }
        c.insert((which, w, h), b);
        Some(b)
    })
}

/// Vẽ cờ của ngôn ngữ `code` (None/"auto" = quả địa cầu) vào ô (x, y, w, h) tính bằng pixel.
pub fn draw(hdc: HDC, code: Option<&str>, x: i32, y: i32, w: i32, h: i32) {
    let which = resolve(code);
    with_graphics(hdc, |g| unsafe {
        if w > 0 && h > 0 {
            if let Some(b) = cached(which, w, h) {
                // chép 1:1 từng pixel (không co giãn nên không mờ)
                GdipSetInterpolationMode(g, InterpolationModeNearestNeighbor);
                GdipDrawImageRectRectI(g, b as *mut GpImage, x, y, w, h, 0, 0, w, h, UnitPixel, std::ptr::null(), 0, std::ptr::null_mut());
                return;
            }
        }
        paint_vector(g, which, x, y, w, h);
    });
}

/// Ba sọc ngang bằng nhau, từ trên xuống.
unsafe fn stripes(p: &P, c: [u32; 3]) {
    p.rect(c[0], 0.0, 0.0, 30.0, 20.0 / 3.0 + 0.2);
    p.rect(c[1], 0.0, 20.0 / 3.0, 30.0, 20.0 / 3.0 + 0.2);
    p.rect(c[2], 0.0, 40.0 / 3.0, 30.0, 20.0 / 3.0);
}

/// Ngôi sao năm cánh (cùng hình với ngôi sao cờ Việt Nam), tâm (cx, cy), hệ số phóng `s`.
fn star(cx: f32, cy: f32, s: f32) -> [f32; 20] {
    const BASE: [f32; 20] = [15.0, 4.0, 16.53, 8.4, 21.18, 8.49, 17.47, 11.3, 18.82, 15.76, 15.0, 13.1, 11.18, 15.76, 12.53, 11.3, 8.82, 8.49, 13.47, 8.4];
    let mut o = [0.0f32; 20];
    for i in 0..10 {
        o[2 * i] = cx + (BASE[2 * i] - 15.0) * s;
        o[2 * i + 1] = cy + (BASE[2 * i + 1] - 10.4) * s;
    }
    o
}

unsafe fn paint(p: &P, which: &str) {
    match which {
        "vi" => {
            p.rect(0xda251d, 0.0, 0.0, 30.0, 20.0);
            p.poly(0xffeb00, &[15.0, 4.0, 16.53, 8.4, 21.18, 8.49, 17.47, 11.3, 18.82, 15.76, 15.0, 13.1, 11.18, 15.76, 12.53, 11.3, 8.82, 8.49, 13.47, 8.4]);
        }
        "en" => {
            p.rect(0x012169, 0.0, 0.0, 30.0, 20.0);
            p.line(0xffffff, 4.0, 0.0, 0.0, 30.0, 20.0);
            p.line(0xffffff, 4.0, 30.0, 0.0, 0.0, 20.0);
            p.line(0xc8102e, 1.6, 0.0, 0.0, 30.0, 20.0);
            p.line(0xc8102e, 1.6, 30.0, 0.0, 0.0, 20.0);
            p.line(0xffffff, 6.0, 15.0, 0.0, 15.0, 20.0);
            p.line(0xffffff, 6.0, 0.0, 10.0, 30.0, 10.0);
            p.line(0xc8102e, 3.4, 15.0, 0.0, 15.0, 20.0);
            p.line(0xc8102e, 3.4, 0.0, 10.0, 30.0, 10.0);
        }
        "ja" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.circle(0xbc002d, 15.0, 10.0, 6.0);
        }
        "ko" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.circle(0xcd2e3a, 15.0, 10.0, 5.0);
            p.pie(0x0047a0, 10.0, 5.0, 10.0, 10.0, 0.0, 180.0);
            for (x1, y1, x2, y2) in [
                (4.0, 4.0, 7.0, 6.0), (4.8, 2.8, 7.8, 4.8), (26.0, 4.0, 23.0, 6.0), (25.2, 2.8, 22.2, 4.8),
                (4.0, 16.0, 7.0, 14.0), (4.8, 17.2, 7.8, 15.2), (26.0, 16.0, 23.0, 14.0), (25.2, 17.2, 22.2, 15.2),
            ] {
                p.line(0x000000, 1.0, x1, y1, x2, y2);
            }
        }
        "zh" | "zh-CN" => {
            p.rect(0xde2910, 0.0, 0.0, 30.0, 20.0);
            p.poly(0xffde00, &[6.0, 2.4, 6.85, 4.83, 9.42, 4.89, 7.38, 6.45, 8.91, 6.0, 7.45, 3.88, 8.91, 4.62, 6.45, 2.58, 4.89, 5.15, 4.83]);
            for (cx, cy) in [(11.0, 2.5), (13.0, 5.0), (13.0, 8.0), (11.0, 10.5)] {
                p.circle(0xffde00, cx, cy, 0.9);
            }
        }
        "zh-TW" => {
            p.rect(0xfe0000, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x000095, 0.0, 0.0, 15.0, 10.0);
            p.circle(0xffffff, 7.5, 5.0, 3.2);
            p.circle(0x000095, 7.5, 5.0, 2.2);
            p.circle(0xffffff, 7.5, 5.0, 1.8);
        }
        "fr" => {
            p.rect(0x0055a4, 0.0, 0.0, 10.0, 20.0);
            p.rect(0xffffff, 10.0, 0.0, 10.0, 20.0);
            p.rect(0xef4135, 20.0, 0.0, 10.0, 20.0);
        }
        "de" => {
            p.rect(0x000000, 0.0, 0.0, 30.0, 7.0);
            p.rect(0xdd0000, 0.0, 6.67, 30.0, 6.67);
            p.rect(0xffce00, 0.0, 13.33, 30.0, 6.67);
        }
        "es" => {
            p.rect(0xaa151b, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xf1bf00, 0.0, 5.0, 30.0, 10.0);
        }
        "pt" => {
            p.rect(0xff0000, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x006600, 0.0, 0.0, 12.0, 20.0);
            p.circle(0xffe000, 12.0, 10.0, 3.4);
            p.circle(0xffffff, 12.0, 10.0, 2.0);
        }
        "it" => {
            p.rect(0x009246, 0.0, 0.0, 10.0, 20.0);
            p.rect(0xffffff, 10.0, 0.0, 10.0, 20.0);
            p.rect(0xce2b37, 20.0, 0.0, 10.0, 20.0);
        }
        "ru" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x0039a6, 0.0, 6.67, 30.0, 6.67);
            p.rect(0xd52b1e, 0.0, 13.33, 30.0, 6.67);
        }
        "th" => {
            p.rect(0xa51931, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xf4f5f8, 0.0, 3.3, 30.0, 13.4);
            p.rect(0x2d2a4a, 0.0, 6.6, 30.0, 6.8);
        }
        "id" => {
            p.rect(0xff0000, 0.0, 0.0, 30.0, 10.0);
            p.rect(0xffffff, 0.0, 10.0, 30.0, 10.0);
        }
        "ar" => {
            p.rect(0x006c35, 0.0, 0.0, 30.0, 20.0);
            p.pill(0xffffff, 7.0, 7.0, 16.0, 1.6);
            p.pill(0xffffff, 8.0, 11.0, 14.0, 1.4);
        }
        "hi" => {
            p.rect(0xff9933, 0.0, 0.0, 30.0, 7.0);
            p.rect(0xffffff, 0.0, 6.67, 30.0, 6.67);
            p.rect(0x138808, 0.0, 13.33, 30.0, 6.67);
            p.ring(0x000080, 15.0, 10.0, 2.2, 0.8);
        }
        "tr" => {
            p.rect(0xe30a17, 0.0, 0.0, 30.0, 20.0);
            p.circle(0xffffff, 11.0, 10.0, 5.0);
            p.circle(0xe30a17, 12.4, 10.0, 4.0);
            p.circle(0xffffff, 17.5, 10.0, 1.7);
        }
        "nl" => {
            p.rect(0xae1c28, 0.0, 0.0, 30.0, 7.0);
            p.rect(0xffffff, 0.0, 6.67, 30.0, 6.67);
            p.rect(0x21468b, 0.0, 13.33, 30.0, 6.67);
        }
        "pl" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 10.0);
            p.rect(0xdc143c, 0.0, 10.0, 30.0, 10.0);
        }
        "uk" => {
            p.rect(0x0057b7, 0.0, 0.0, 30.0, 10.0);
            p.rect(0xffd700, 0.0, 10.0, 30.0, 10.0);
        }
        "sv" => {
            p.rect(0x006aa7, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xfecc02, 9.0, 0.0, 3.6, 20.0);
            p.rect(0xfecc02, 0.0, 8.2, 30.0, 3.6);
        }
        "ms" => {
            p.rect(0xcc0001, 0.0, 0.0, 30.0, 20.0);
            let mut i = 1;
            while i < 14 {
                p.rect(0xffffff, 0.0, i as f32 * 20.0 / 14.0, 30.0, 20.0 / 14.0);
                i += 2;
            }
            p.rect(0x010066, 0.0, 0.0, 15.0, 10.7);
            p.circle(0xffcc00, 7.0, 5.3, 3.2);
            p.circle(0x010066, 8.0, 5.3, 2.6);
        }
        "tl" => {
            p.rect(0x0038a8, 0.0, 0.0, 30.0, 10.0);
            p.rect(0xce1126, 0.0, 10.0, 30.0, 10.0);
            p.poly(0xffffff, &[0.0, 0.0, 13.0, 10.0, 0.0, 20.0]);
            p.circle(0xfcd116, 4.0, 10.0, 1.9);
        }
        "el" => {
            p.rect(0x0d5eaf, 0.0, 0.0, 30.0, 20.0);
            let mut i = 1;
            while i < 9 {
                p.rect(0xffffff, 0.0, i as f32 * 20.0 / 9.0, 30.0, 20.0 / 9.0);
                i += 2;
            }
            p.rect(0x0d5eaf, 0.0, 0.0, 11.1, 11.1);
            p.rect(0xffffff, 4.4, 0.0, 2.3, 11.1);
            p.rect(0xffffff, 0.0, 4.4, 11.1, 2.3);
        }
        "cs" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 10.0);
            p.rect(0xd7141a, 0.0, 10.0, 30.0, 10.0);
            p.poly(0x11457e, &[0.0, 0.0, 14.0, 10.0, 0.0, 20.0]);
        }
        "he" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x0038b8, 0.0, 2.5, 30.0, 2.8);
            p.rect(0x0038b8, 0.0, 14.7, 30.0, 2.8);
            p.ring(0x0038b8, 15.0, 10.0, 2.8, 0.9);
        }
        // ---- cờ cho các ngôn ngữ mở rộng (vẽ đơn giản, đủ nhận ra)
        "ro" => {
            p.rect(0x002b7f, 0.0, 0.0, 10.0, 20.0);
            p.rect(0xfcd116, 10.0, 0.0, 10.0, 20.0);
            p.rect(0xce1126, 20.0, 0.0, 10.0, 20.0);
        }
        "hu" => stripes(p, [0xce2939, 0xffffff, 0x477050]),
        "bg" => stripes(p, [0xffffff, 0x00966e, 0xd62612]),
        "hr" => stripes(p, [0xff0000, 0xffffff, 0x171796]),
        "sr" => stripes(p, [0xc6363c, 0x0c4076, 0xffffff]),
        "sk" => stripes(p, [0xffffff, 0x0b4ea2, 0xee1c25]),
        "sl" => stripes(p, [0xffffff, 0x005da4, 0xed1c24]),
        "lt" => stripes(p, [0xfdb913, 0x006a44, 0xc1272d]),
        "et" => stripes(p, [0x0072ce, 0x000000, 0xffffff]),
        "fa" => stripes(p, [0x239f40, 0xffffff, 0xda0000]),
        "hy" => stripes(p, [0xd90012, 0x0033a0, 0xf2a800]),
        "mn" => {
            p.rect(0xc4272f, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x015197, 10.0, 0.0, 10.0, 20.0);
            p.rect(0xf9cf02, 3.2, 5.0, 2.0, 10.0);
            p.circle(0xf9cf02, 4.2, 4.0, 1.3);
        }
        "da" => {
            p.rect(0xc8102e, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 9.0, 0.0, 3.6, 20.0);
            p.rect(0xffffff, 0.0, 8.2, 30.0, 3.6);
        }
        "no" => {
            p.rect(0xba0c2f, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 8.0, 0.0, 4.6, 20.0);
            p.rect(0xffffff, 0.0, 7.7, 30.0, 4.6);
            p.rect(0x00205b, 9.3, 0.0, 2.0, 20.0);
            p.rect(0x00205b, 0.0, 9.0, 30.0, 2.0);
        }
        "fi" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x003580, 9.0, 0.0, 4.0, 20.0);
            p.rect(0x003580, 0.0, 8.0, 30.0, 4.0);
        }
        "is" => {
            p.rect(0x02529c, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 8.0, 0.0, 5.0, 20.0);
            p.rect(0xffffff, 0.0, 7.5, 30.0, 5.0);
            p.rect(0xdc1e35, 9.2, 0.0, 2.6, 20.0);
            p.rect(0xdc1e35, 0.0, 8.7, 30.0, 2.6);
        }
        "lv" => {
            p.rect(0x9e3039, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 0.0, 8.0, 30.0, 4.0);
        }
        "be" => {
            p.rect(0xc8313e, 0.0, 0.0, 30.0, 13.4);
            p.rect(0x4aa657, 0.0, 13.4, 30.0, 6.6);
            p.rect(0xffffff, 0.0, 0.0, 3.6, 20.0);
            let mut i = 0;
            while i < 5 {
                p.rect(0xc8313e, 0.9, 1.0 + i as f32 * 3.8, 1.8, 1.8);
                i += 1;
            }
        }
        "mk" => {
            p.rect(0xd20000, 0.0, 0.0, 30.0, 20.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 0.0, 0.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 30.0, 0.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 0.0, 20.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 30.0, 20.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 15.0, 0.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 15.0, 20.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 0.0, 10.0);
            p.line(0xffe600, 1.6, 15.0, 10.0, 30.0, 10.0);
            p.circle(0xffe600, 15.0, 10.0, 3.6);
            p.circle(0xd20000, 15.0, 10.0, 2.4);
        }
        "bs" => {
            p.rect(0x002395, 0.0, 0.0, 30.0, 20.0);
            p.poly(0xfecb00, &[9.0, 0.0, 25.0, 0.0, 25.0, 20.0]);
            let mut i = 0;
            while i < 5 {
                p.circle(0xffffff, 10.5 + i as f32 * 3.1, 1.6 + i as f32 * 3.6, 0.9);
                i += 1;
            }
        }
        "sq" => {
            p.rect(0xe41e20, 0.0, 0.0, 30.0, 20.0);
            p.circle(0x000000, 15.0, 10.0, 4.2);
            p.rect(0x000000, 10.0, 9.0, 10.0, 2.0);
            p.circle(0xe41e20, 15.0, 10.0, 1.4);
        }
        "ca" => {
            p.rect(0xfcdd09, 0.0, 0.0, 30.0, 20.0);
            let mut i = 1;
            while i < 9 {
                p.rect(0xda121a, 0.0, i as f32 * 20.0 / 9.0, 30.0, 20.0 / 9.0);
                i += 2;
            }
        }
        "eu" => {
            p.rect(0xd52b1e, 0.0, 0.0, 30.0, 20.0);
            p.line(0x009b48, 3.4, 0.0, 0.0, 30.0, 20.0);
            p.line(0x009b48, 3.4, 30.0, 0.0, 0.0, 20.0);
            p.rect(0xffffff, 13.0, 0.0, 4.0, 20.0);
            p.rect(0xffffff, 0.0, 8.0, 30.0, 4.0);
        }
        "gl" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.poly(0x0099cc, &[0.0, 0.0, 6.0, 0.0, 30.0, 16.0, 30.0, 20.0, 24.0, 20.0, 0.0, 4.0]);
        }
        "ga" => {
            p.rect(0x169b62, 0.0, 0.0, 10.0, 20.0);
            p.rect(0xffffff, 10.0, 0.0, 10.0, 20.0);
            p.rect(0xff883e, 20.0, 0.0, 10.0, 20.0);
        }
        "cy" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 10.0);
            p.rect(0x00b140, 0.0, 10.0, 30.0, 10.0);
            p.circle(0xd30731, 15.0, 10.0, 4.2);
        }
        "la" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffe000, 0.0, 0.0, 15.0, 20.0);
        }
        "eo" => {
            p.rect(0x009900, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 0.0, 0.0, 11.0, 11.0);
            p.poly(0x009900, &star(5.5, 5.6, 0.62));
        }
        "bn" => {
            p.rect(0x006a4e, 0.0, 0.0, 30.0, 20.0);
            p.circle(0xf42a41, 13.5, 10.0, 5.2);
        }
        "ur" => {
            p.rect(0x01411c, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xffffff, 0.0, 0.0, 7.5, 20.0);
            p.circle(0xffffff, 18.0, 10.0, 4.6);
            p.circle(0x01411c, 19.6, 9.0, 4.0);
            p.poly(0xffffff, &star(22.0, 6.8, 0.28));
        }
        // các ngôn ngữ chính của Ấn Độ dùng chung cờ Ấn Độ
        "ta" | "te" | "mr" | "gu" | "kn" | "ml" | "pa" => {
            p.rect(0xff9933, 0.0, 0.0, 30.0, 7.0);
            p.rect(0xffffff, 0.0, 6.67, 30.0, 6.67);
            p.rect(0x138808, 0.0, 13.33, 30.0, 6.67);
            p.ring(0x000080, 15.0, 10.0, 2.2, 0.8);
        }
        "ne" => {
            p.rect(0x003893, 0.0, 0.0, 30.0, 20.0);
            p.poly(0xdc143c, &[4.0, 1.5, 4.0, 10.3, 17.0, 10.3]);
            p.poly(0xdc143c, &[4.0, 9.7, 4.0, 18.5, 20.5, 18.5]);
            p.circle(0xffffff, 7.2, 7.2, 1.2);
            p.circle(0xffffff, 7.2, 14.6, 1.5);
        }
        "si" => {
            p.rect(0xffbe29, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x00534e, 1.0, 1.0, 4.0, 18.0);
            p.rect(0xeb7400, 5.0, 1.0, 4.0, 18.0);
            p.rect(0x8d153a, 9.5, 1.0, 19.5, 18.0);
        }
        "km" => {
            p.rect(0x032ea1, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xe00025, 0.0, 5.0, 30.0, 10.0);
            p.rect(0xffffff, 10.0, 11.0, 10.0, 1.8);
            p.rect(0xffffff, 12.0, 8.4, 6.0, 2.6);
            p.rect(0xffffff, 13.8, 6.4, 2.4, 2.0);
        }
        "lo" => {
            p.rect(0xce1126, 0.0, 0.0, 30.0, 20.0);
            p.rect(0x002868, 0.0, 5.0, 30.0, 10.0);
            p.circle(0xffffff, 15.0, 10.0, 3.8);
        }
        "my" => {
            stripes(p, [0xfecb00, 0x34b233, 0xea2839]);
            p.poly(0xffffff, &star(15.0, 10.4, 1.15));
        }
        "kk" => {
            p.rect(0x00afca, 0.0, 0.0, 30.0, 20.0);
            p.circle(0xfec50c, 15.0, 9.0, 3.8);
            p.rect(0xfec50c, 6.0, 15.4, 18.0, 1.4);
        }
        "uz" => {
            p.rect(0x0099b5, 0.0, 0.0, 30.0, 7.0);
            p.rect(0xffffff, 0.0, 7.0, 30.0, 6.0);
            p.rect(0x1eb53a, 0.0, 13.0, 30.0, 7.0);
            p.rect(0xce1126, 0.0, 6.6, 30.0, 0.6);
            p.rect(0xce1126, 0.0, 12.8, 30.0, 0.6);
            p.circle(0xffffff, 5.0, 3.5, 2.4);
            p.circle(0x0099b5, 5.9, 3.5, 2.0);
        }
        "az" => {
            stripes(p, [0x00b5e2, 0xef3340, 0x509e2f]);
            p.circle(0xffffff, 14.0, 10.0, 3.2);
            p.circle(0xef3340, 14.9, 10.0, 2.6);
            p.poly(0xffffff, &star(18.6, 10.0, 0.28));
        }
        "ka" => {
            p.rect(0xffffff, 0.0, 0.0, 30.0, 20.0);
            p.rect(0xff0000, 13.0, 0.0, 4.0, 20.0);
            p.rect(0xff0000, 0.0, 8.0, 30.0, 4.0);
            for (cx, cy) in [(6.5, 4.0), (23.5, 4.0), (6.5, 16.0), (23.5, 16.0)] {
                p.rect(0xff0000, cx - 0.7, cy - 2.0, 1.4, 4.0);
                p.rect(0xff0000, cx - 2.0, cy - 0.7, 4.0, 1.4);
            }
        }
        "af" | "zu" => {
            p.rect(0xe03c31, 0.0, 0.0, 30.0, 10.0);
            p.rect(0x001489, 0.0, 10.0, 30.0, 10.0);
            p.poly(0xffffff, &[0.0, 0.0, 15.0, 10.0, 0.0, 20.0]);
            p.poly(0x007749, &[0.0, 2.6, 11.5, 10.0, 0.0, 17.4]);
            p.poly(0x000000, &[0.0, 6.0, 4.6, 10.0, 0.0, 14.0]);
            p.rect(0x007749, 11.0, 8.4, 19.0, 3.2);
        }
        "sw" => {
            p.rect(0x00a3dd, 0.0, 0.0, 30.0, 20.0);
            p.poly(0x1eb53a, &[0.0, 0.0, 30.0, 0.0, 0.0, 20.0]);
            p.line(0xfcd116, 8.0, 0.0, 20.0, 30.0, 0.0);
            p.line(0x000000, 5.4, 0.0, 20.0, 30.0, 0.0);
        }
        "am" => {
            stripes(p, [0x078930, 0xfcdd09, 0xda121a]);
            p.circle(0x0f47af, 15.0, 10.0, 3.8);
            p.poly(0xfcdd09, &star(15.0, 10.4, 0.5));
        }
        _ => {
            // địa cầu (Tự động)
            p.rect(0x2a3a6b, 0.0, 0.0, 30.0, 20.0);
            p.ring(0xc7d2fe, 15.0, 10.0, 6.0, 1.4);
            let pen = p.pen(0xc7d2fe, 1.1);
            GdipDrawEllipse(p.0, pen, 15.0 - 2.6, 10.0 - 6.0, 5.2, 12.0);
            GdipDrawLine(p.0, pen, 9.0, 10.0, 21.0, 10.0);
            GdipDeletePen(pen);
        }
    }
}

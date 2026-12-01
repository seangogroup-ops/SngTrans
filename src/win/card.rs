//! Thẻ dịch nổi: không giành focus của app đang bôi đen, kéo được, ghim được.
//! Vẽ tay bằng GDI/GDI+ trên một cửa sổ nhẹ (không dùng bộ điều khiển có sẵn) nên khởi động tức thì.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::anim;
use super::gfx::{self, rect as rc};
use super::native;
use super::tips::Tips;
use super::watcher::CardProbe;
use super::popup;
use crate::langs;
use crate::settings::Settings;
use crate::translate::TranslationResult;

// ---------------------------------------------------------------- bảng màu (0xRRGGBB)
// Bốn giao diện chọn trong Cài đặt: tối và sáng kiểu iOS, tím "đêm tím", xanh đêm.
struct Pal {
    bg: u32,
    border: u32,
    txt: u32,     // bản dịch
    body: u32,
    muted: u32,   // câu gốc, ví dụ
    dim: u32,
    hover: u32,
    err: u32,
    divider: u32, // đường kẻ giữa câu gốc và bản dịch
    circle: u32,  // nút tròn (loa, ghim, sao chép)
    pill: u32,    // khung chứa hai ngôn ngữ
    seg: u32,     // ô ngôn ngữ nguồn (nổi lên)
    seg_hover: u32,
    src_hover: u32, // ô ngôn ngữ đích khi rê chuột
    fore: u32,
    primary: u32, // nút "+" Ghi nhớ, ghim đang bật
    primary_hover: u32,
    skel1: u32,
    skel2: u32,
    link: u32,
    icon: u32,    // loa, ghim, sao chép
    icon_hover: u32,
    green: u32,
    add_off: u32,
    add_done: u32,
}

static DARK: Pal = Pal {
    bg: 0x1c1c1e, border: 0x2c2c2e, txt: 0xffffff, body: 0xe5e5ea, muted: 0x8e8e93, dim: 0x636366,
    hover: 0x3a3a3c, err: 0xff6961, divider: 0x3a3a3c, circle: 0x2c2c2e, pill: 0x2c2c2e, seg: 0x48484a, seg_hover: 0x58585b,
    src_hover: 0x3a3a3c, fore: 0xf2f2f7, primary: 0x0a84ff, primary_hover: 0x409cff, skel1: 0x2c2c2e, skel2: 0x3a3a3c,
    link: 0x409cff, icon: 0x0a84ff, icon_hover: 0x5eb0ff, green: 0x30d158, add_off: 0x2c2c2e, add_done: 0x30d158,
};

static LIGHT: Pal = Pal {
    bg: 0xffffff, border: 0xe5e5ea, txt: 0x000000, body: 0x3a3a3c, muted: 0x8e8e93, dim: 0xaeaeb2,
    hover: 0xe5e5ea, err: 0xff3b30, divider: 0xe5e5ea, circle: 0xf2f2f7, pill: 0xeeeef0, seg: 0xffffff, seg_hover: 0xf7f7fa,
    src_hover: 0xe2e2e7, fore: 0x000000, primary: 0x007aff, primary_hover: 0x3395ff, skel1: 0xf2f2f7, skel2: 0xe5e5ea,
    link: 0x007aff, icon: 0x007aff, icon_hover: 0x0062cc, green: 0x34c759, add_off: 0xe5e5ea, add_done: 0x34c759,
};

/// Tím "đêm tím": nền xanh đen, chữ gốc tím nhạt, nút chính tím.
static PURPLE: Pal = Pal {
    bg: 0x0f1226, border: 0x262b5c, txt: 0xffffff, body: 0xd9dcf5, muted: 0x8b90cc, dim: 0x6f75ad,
    hover: 0x2b3170, err: 0xfca5a5, divider: 0x262b5c, circle: 0x1d2148, pill: 0x1a1f45, seg: 0x31377a, seg_hover: 0x3d4490,
    src_hover: 0x262b5c, fore: 0xeceeff, primary: 0x7c3aed, primary_hover: 0x6d28d9, skel1: 0x1a1f45, skel2: 0x2a3066,
    link: 0xc4b5fd, icon: 0xa78bfa, icon_hover: 0xc4b5fd, green: 0x4ade80, add_off: 0x23284f, add_done: 0x22c55e,
};

/// Xanh đêm: nền xanh navy (màu khung chờ trong ảnh mẫu), nút chính xanh chàm.
static NAVY: Pal = Pal {
    bg: 0x151c33, border: 0x2a3454, txt: 0xffffff, body: 0xdde3f7, muted: 0x8b95c4, dim: 0x66709f,
    hover: 0x2e3b69, err: 0xfca5a5, divider: 0x2a3454, circle: 0x1f2848, pill: 0x1f2848, seg: 0x35437a, seg_hover: 0x42528f,
    src_hover: 0x2a3560, fore: 0xeef1ff, primary: 0x4c6ef5, primary_hover: 0x3b5bdb, skel1: 0x242f53, skel2: 0x2e3b69,
    link: 0x91a7ff, icon: 0x748ffc, icon_hover: 0xa5b4fc, green: 0x4ade80, add_off: 0x242f53, add_done: 0x22c55e,
};

/// 0 tối, 1 sáng, 2 tím, 3 xanh đêm.
fn pal_for(theme: u8) -> &'static Pal {
    match theme {
        1 => &LIGHT,
        2 => &PURPLE,
        3 => &NAVY,
        _ => &DARK,
    }
}

// ---------------------------------------------------------------- kích thước (đơn vị 96 dpi, trước khi nhân tỉ lệ)
// Lấy từ ảnh mẫu (thẻ ngoài 931 x 486 px, rộng:cao = 1,92:1): mọi số đo trong ảnh nhân 360/931 = 0,387 ra số dưới đây.
const BODY_W: f32 = 360.0;
const PAD: f32 = 14.0; // lề trên / dưới / trái / phải đều bằng nhau (3,9% bề rộng thẻ)
const INNER_W: f32 = BODY_W - 2.0 * PAD;
/// Thu nhỏ cả thẻ so với kích thước chuẩn (0.8 = nhỏ hơn 20%). Đặt 1.0 để thẻ to bằng ảnh mẫu.
const SHRINK: f32 = 0.8;
const ADD_INSET: f32 = 92.0; // chỗ chừa bên phải bản dịch cho nút "Ghi nhớ"
const BTN: f32 = 32.0; // đường kính mọi nút tròn, cũng là chiều cao khung ngôn ngữ (ảnh mẫu: ô ngôn ngữ 30, nút Ghi nhớ 32)
const GAP: f32 = 6.0; // khoảng cách đều giữa các nút
const SECTION: f32 = 16.0; // khoảng cách đều giữa các hàng (trên đường kẻ, dưới đường kẻ, trên hàng cuối)
const PILL_INSET: f32 = 3.0; // lề trong khung ngôn ngữ
const ARROW_W: f32 = 30.0; // chỗ cho mũi tên giữa hai ngôn ngữ (đủ rộng để mũi tên không dính sát ô nguồn và còn chỗ dịch nhẹ)
const CARD_R: f32 = 8.0; // bo góc thẻ (ảnh mẫu bo nhỏ, chỉ khoảng 2% bề rộng)
const PILL_R: f32 = 10.0; // bo góc khung ngôn ngữ
const SEG_R: f32 = 7.0; // bo góc ô ngôn ngữ nguồn / đích bên trong khung
// Khung chờ theo ảnh mẫu (thẻ 825 x 305 px): hai viên ở trên, một thanh vừa, hai dòng mảnh.
// Số đo dưới đây là px trong ảnh mẫu; nhân SK_K để quy về đơn vị 96 dpi của thẻ. Khung chờ rộng đúng BODY_W
// (bằng thẻ có kết quả) nên khi bản dịch về thẻ không bị nhảy ngang.
const SK_W: f32 = 825.0;
const SK_H: f32 = 305.0;
const SK_K: f32 = BODY_W / SK_W;
/// (x, y, rộng, cao, bo góc) của từng khối, tính từ góc trên trái của thẻ.
const SK_SHAPES: [(f32, f32, f32, f32, f32); 5] = [
    (32.0, 30.0, 240.0, 70.0, 23.0),  // viên 1
    (292.0, 30.0, 240.0, 70.0, 23.0), // viên 2
    (32.0, 137.0, 395.0, 43.0, 16.0), // thanh vừa
    (32.0, 202.0, 736.0, 28.0, 14.0), // dòng dài
    (32.0, 244.0, 517.0, 29.0, 14.5), // dòng ngắn
];

const G_PIN: &str = "\u{E718}";
const G_VOLUME: &str = "\u{E767}";
const G_COPY: &str = "\u{E8C8}";
const G_CHECK: &str = "\u{E73E}";
const G_ADD: &str = "\u{E710}";
const G_FORWARD: &str = "\u{E72A}";

const WM_MOUSELEAVE: u32 = 0x02A3;
const T_SKEL: usize = 1;
const T_COPY: usize = 2;
const T_ANIM: usize = 3;

// ---------------------------------------------------------------- hoạt ảnh mở / đóng thẻ (kiểu macOS: mờ dần + trượt nhẹ, easing mượt)
const ANIM_IN_MS: f32 = 190.0; // hiện: bắt đầu nhanh rồi chậm dần (ease-out)
const ANIM_OUT_MS: f32 = 120.0; // ẩn: ngắn hơn hiện, tăng tốc dần (ease-in)
const ANIM_SLIDE: f32 = 10.0; // quãng trượt (đơn vị 96 dpi, trước khi nhân tỉ lệ)

/// Một đoạn chuyển động: độ trong suốt (0..255) và độ lệch dọc (px) đi từ giá trị đầu tới giá trị cuối.
struct Anim {
    start: Instant,
    ms: f32,
    a0: f32,
    a1: f32,
    d0: f32,
    d1: f32,
    hide_at_end: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Id {
    Orig, Src, Swap, Tgt, Pin, Spk1, Spk2, Copy, Add, Retry,
}

#[derive(Clone)]
struct Block {
    text: String,
    lead: String,
    px: i32,
    bold: bool,
    italic: bool,
    color: u32,
    lead_color: u32,
    before: i32,
    after: i32,
    inset: bool,
}

impl Block {
    fn new(text: &str, px: i32, color: u32) -> Block {
        Block { text: text.into(), lead: String::new(), px, bold: false, italic: false, color, lead_color: 0, before: 0, after: 0, inset: false }
    }
}

#[derive(Default)]
struct Layout {
    w: i32,
    h: i32,
    hits: Vec<(Id, RECT)>,
    src_label: String,
    tgt_label: String,
    orig: RECT,
    orig_lines: i32,
    orig_px: i32,
    orig_bold: bool,
    orig_color: u32,
    body: RECT,
    content_h: i32,
    skel: Option<RECT>,
    divider: RECT,
    pill: Option<RECT>,
    /// Kết quả đo từng khối (y đầu, cao, rộng phần dẫn), đo một lần lúc dựng bố cục để lúc vẽ khỏi đo lại.
    rows: Vec<(i32, i32, i32)>,
}

/// Các sự kiện thẻ gửi ra ngoài (chạy trên luồng giao diện, sau khi đã nhả trạng thái nội bộ).
pub struct Events {
    pub translate: Box<dyn Fn(Option<(String, String)>)>,
    pub speak: Box<dyn Fn(String, String)>,
    pub copy: Box<dyn Fn(String)>,
    pub add: Box<dyn Fn()>,
    pub hidden: Box<dyn Fn()>,
}

enum Effect {
    Translate(Option<(String, String)>),
    Speak(String, String),
    Copy(String),
    Add,
    Hidden,
    PickLang(bool),
}

struct Card {
    hwnd: HWND,
    settings: Arc<Settings>,
    probe: Arc<CardProbe>,
    // trạng thái
    text: String,
    /// `text` cắt còn tối đa 600 ký tự để đo, vẽ và làm chú thích (tính một lần ở `present`).
    shown: String,
    detected: String,
    src_code: String,
    tgt_code: String,
    res: Option<TranslationResult>,
    manual: Option<(String, String)>,
    anchor: (i32, i32),
    above: Option<bool>,
    user_moved: bool,
    loading: bool,
    error: Option<String>,
    pinned: bool,
    noted: bool,
    copied: bool,
    orig_word: bool,
    show_spk1: bool,
    copied_src: bool,
    blocks: Vec<Block>,
    scale: f32,
    scroll: i32,
    hover: Option<Id>,
    pressed: Option<Id>,
    phase: f32,
    tracking: bool,
    layout: Layout,
    rgn_size: (i32, i32),
    tips: Tips,
    pal: &'static Pal,
    // hoạt ảnh
    anim: Option<Anim>,
    alpha: f32,
    dy: f32,
    rest: (i32, i32),
    layered: bool,
    fading_out: bool,
    /// Giá trị đã gửi cho hệ thống ở khung trước, để khung sau không gọi lại khi không đổi (đuôi easing gần như đứng yên).
    last_alpha: i32,
    last_pos: (i32, i32),
}

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Option<Rc<Events>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Card) -> R) -> Option<R> {
    CARD.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn emit(e: Effect) {
    let ev = EVENTS.with(|x| x.borrow().clone());
    let Some(ev) = ev else { return };
    match e {
        Effect::Translate(m) => (ev.translate)(m),
        Effect::Speak(t, l) => (ev.speak)(t, l),
        Effect::Copy(t) => (ev.copy)(t),
        Effect::Add => (ev.add)(),
        Effect::Hidden => (ev.hidden)(),
        Effect::PickLang(is_src) => pick_language(is_src),
    }
}

// ---------------------------------------------------------------- API công khai

pub fn create(settings: Arc<Settings>, probe: Arc<CardProbe>, events: Events) {
    // GDI+ và tooltip được dựng ở lần vẽ/hiển thị đầu tiên, không phải lúc mở app: app nằm khay không tốn RAM cho chúng.
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("SngTransCard");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class, w!(""), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst.into()), None,
        )
        .expect("không tạo được cửa sổ thẻ dịch");
        probe.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        let tgt = settings.native();
        let theme = settings.card_theme();
        let card = Card {
            hwnd, settings, probe,
            text: String::new(), shown: String::new(), detected: "en".into(), src_code: "auto".into(), tgt_code: tgt,
            res: None, manual: None, anchor: (0, 0), above: None, user_moved: false,
            loading: true, error: None, pinned: false, noted: false, copied: false,
            orig_word: false, show_spk1: false, copied_src: false, blocks: Vec::new(),
            scale: SHRINK, scroll: 0, hover: None, pressed: None, phase: 0.0, tracking: false,
            layout: Layout::default(), rgn_size: (0, 0), pal: pal_for(theme), tips: Tips::new(hwnd, 360), // chưa tạo cửa sổ tooltip cho tới khi có chú thích đầu tiên
            anim: None, alpha: 255.0, dy: 0.0, rest: (0, 0), layered: false, fading_out: false, last_alpha: -1, last_pos: (i32::MIN, i32::MIN),
        };
        CARD.with(|c| *c.borrow_mut() = Some(card));
        EVENTS.with(|e| *e.borrow_mut() = Some(Rc::new(events)));
    }
}

pub fn hwnd() -> HWND {
    with(|c| c.hwnd).unwrap_or_default()
}
pub fn is_visible() -> bool {
    // thẻ đang mờ dần để ẩn thì coi như đã ẩn
    with(|c| !c.fading_out && unsafe { IsWindowVisible(c.hwnd).as_bool() }).unwrap_or(false)
}
pub fn is_pinned() -> bool {
    with(|c| c.pinned).unwrap_or(false)
}
pub fn result() -> Option<TranslationResult> {
    with(|c| c.res.clone()).flatten()
}

/// Hiện thẻ (trạng thái đang tải) ngay phía trên con trỏ.
pub fn present(text: &str, anchor: (i32, i32)) {
    let eff = with(|c| {
        c.text = text.to_string();
        c.shown = text.chars().take(600).collect();
        c.anchor = anchor;
        c.manual = None;
        c.res = None;
        if !c.pinned {
            c.user_moved = false;
            c.above = None;
        }
        c.src_code = "auto".into();
        c.tgt_code = c.settings.native();
        c.pal = pal_for(c.settings.card_theme());
        c.scale = native::dpi_at(anchor.0, anchor.1) as f32 / 96.0 * SHRINK;
        c.scroll = 0;
        let was_visible = !c.fading_out && unsafe { IsWindowVisible(c.hwnd).as_bool() };
        c.show_loading();
        if was_visible {
            // thẻ đang hiện (hoặc đang trượt vào): chỉ đổi nội dung, không chạy lại hoạt ảnh
        } else if c.fading_out {
            // đang mờ dần để ẩn mà có lượt bôi mới: kéo ngược lại từ độ mờ hiện tại
            c.fading_out = false;
            c.start_anim(255.0, 0.0, ANIM_IN_MS, false);
        } else {
            c.show_animated();
        }
        native::topmost_no_activate(c.hwnd);
        c.probe.open.store(true, Ordering::SeqCst);
    });
    let _ = eff;
}

pub fn show_result(res: &TranslationResult) {
    with(|c| c.show_result(res));
}

pub fn show_error(msg: &str) {
    with(|c| c.show_error(msg));
}

pub fn mark_added() {
    with(|c| {
        c.noted = true;
        c.repaint();
    });
}

pub fn bring_to_top() {
    with(|c| native::topmost_no_activate(c.hwnd));
}

pub fn hide() {
    popup::close_picker();
    let was = with(|c| c.hide_inner()).unwrap_or(false);
    if was {
        emit(Effect::Hidden);
    }
}

// ---------------------------------------------------------------- logic

fn is_short(t: &str) -> bool {
    t.chars().count() <= 40 && !t.contains('\n')
}

/// Bản dịch đủ ngắn để hiện chữ đậm cỡ lớn (như ảnh mẫu).
fn is_headline(t: &str) -> bool {
    t.chars().count() <= 60 && !t.contains('\n')
}

impl Card {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn hide_inner(&mut self) -> bool {
        let vis = unsafe { IsWindowVisible(self.hwnd).as_bool() };
        if !vis {
            return false;
        }
        if self.fading_out {
            return false; // đang ẩn dở rồi
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_SKEL);
            let _ = KillTimer(Some(self.hwnd), T_COPY);
        }
        self.probe.open.store(false, Ordering::SeqCst);
        self.probe.popup.store(false, Ordering::SeqCst);
        self.hide_animated();
        true
    }

    // ---- hoạt ảnh

    /// Hướng trượt: thẻ nằm trên con trỏ thì trồi lên từ dưới, nằm dưới con trỏ thì trồi xuống từ trên.
    fn slide_px(&self) -> f32 {
        let d = ANIM_SLIDE * self.scale;
        if self.above == Some(false) { -d } else { d }
    }

    /// Bật / tắt kiểu cửa sổ phân lớp. Chỉ bật trong lúc chạy hoạt ảnh để lúc nghỉ thẻ vẫn giữ bóng đổ của hệ thống.
    fn set_layered(&mut self, on: bool) {
        if self.layered == on {
            return;
        }
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_LAYERED.0 as isize;
            let new = if on { ex | flag } else { ex & !flag };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new);
        }
        self.layered = on;
        self.last_alpha = -1; // kiểu cửa sổ đổi thì độ trong suốt cũ không còn hiệu lực
    }

    fn apply_alpha(&mut self) {
        if !self.layered {
            return;
        }
        let a = self.alpha.round().clamp(0.0, 255.0) as i32;
        if a == self.last_alpha {
            return;
        }
        self.last_alpha = a;
        unsafe {
            let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), a as u8, LWA_ALPHA);
        }
    }

    fn window_pos(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        (r.left, r.top)
    }

    fn move_to(&self, x: i32, y: i32) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn start_anim(&mut self, a1: f32, d1: f32, ms: f32, hide_at_end: bool) {
        self.anim = Some(Anim { start: Instant::now(), ms, a0: self.alpha, a1, d0: self.dy, d1, hide_at_end });
        self.last_pos = (i32::MIN, i32::MIN); // vị trí cửa sổ có thể đã bị nơi khác đổi (relayout, kéo thẻ)
        unsafe {
            SetTimer(Some(self.hwnd), T_ANIM, anim::FRAME_MS, None);
        }
    }

    /// Hiện thẻ đang ẩn: bắt đầu trong suốt và lệch một đoạn, rồi mờ rõ dần và trượt về chỗ.
    fn show_animated(&mut self) {
        if !anim::enabled() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            return;
        }
        self.rest = self.window_pos(); // đã được relayout đặt đúng chỗ trong lúc còn ẩn
        self.alpha = 0.0;
        self.dy = self.slide_px();
        self.set_layered(true);
        self.apply_alpha();
        self.move_to(self.rest.0, self.rest.1 + self.dy.round() as i32);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.start_anim(255.0, 0.0, ANIM_IN_MS, false);
    }

    /// Ẩn thẻ: mờ dần và trượt nhẹ về phía cũ, xong mới ẩn hẳn.
    fn hide_animated(&mut self) {
        if !anim::enabled() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return;
        }
        if self.anim.is_none() {
            self.rest = self.window_pos(); // thẻ đang nằm yên (có thể đã bị kéo đi chỗ khác)
            self.alpha = 255.0;
            self.dy = 0.0;
        }
        self.set_layered(true);
        self.apply_alpha();
        self.fading_out = true;
        let d = self.slide_px() * 0.5;
        self.start_anim(0.0, d, ANIM_OUT_MS, true);
    }

    fn tick_anim(&mut self) {
        let Some(an) = &self.anim else {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_ANIM);
            }
            return;
        };
        let t = (an.start.elapsed().as_secs_f32() * 1000.0 / an.ms).clamp(0.0, 1.0);
        let e = if an.a1 > an.a0 { anim::ease_out_cubic(t) } else { anim::ease_in_quad(t) };
        let (a1, d1, hide) = (an.a1, an.d1, an.hide_at_end);
        self.alpha = an.a0 + (an.a1 - an.a0) * e;
        self.dy = an.d0 + (an.d1 - an.d0) * e;
        self.apply_alpha();
        let pos = (self.rest.0, self.rest.1 + self.dy.round() as i32);
        if pos != self.last_pos {
            self.last_pos = pos;
            self.move_to(pos.0, pos.1);
        }
        if t < 1.0 {
            return;
        }
        // xong
        self.anim = None;
        self.alpha = a1;
        self.dy = if hide { 0.0 } else { d1 };
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_ANIM);
            if hide {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.move_to(self.rest.0, self.rest.1);
        self.set_layered(false); // trả về cửa sổ thường để có lại bóng đổ
        if hide {
            self.fading_out = false;
        }
    }

    fn show_loading(&mut self) {
        self.loading = true;
        self.error = None;
        self.noted = false;
        self.copied = false;
        self.copied_src = false;
        self.relayout();
        unsafe {
            SetTimer(Some(self.hwnd), T_SKEL, 30, None);
        }
    }

    fn src_label(&self) -> String {
        if self.loading || self.res.is_none() {
            return crate::i18n::tr("Tự động", "Auto").into();
        }
        if self.src_code == "auto" { langs::name(&self.detected) } else { langs::name(&self.src_code) }
    }

    fn show_result(&mut self, res: &TranslationResult) {
        self.res = Some(res.clone());
        self.detected = res.detected.clone();
        self.tgt_code = res.tl.clone();
        self.src_code = match &self.manual {
            Some((s, _)) if s != "auto" => s.clone(),
            _ => "auto".into(),
        };
        let src_native = langs::same(&self.detected, &self.settings.native());
        self.orig_word = is_short(&self.text) && !src_native;
        self.loading = false;
        self.error = None;
        self.show_spk1 = true; // luôn có nút nghe câu gốc
        self.copied = false;
        self.copied_src = false;
        self.noted = false;
        self.scroll = 0;
        self.blocks = self.build_blocks(res);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_SKEL);
        }
        self.relayout();
    }

    fn show_error(&mut self, msg: &str) {
        self.loading = false;
        self.error = Some(msg.to_string());
        self.show_spk1 = false;
        self.orig_word = false;
        self.noted = false;
        self.scroll = 0;
        self.blocks = vec![Block::new(msg, 14, self.pal.err)];
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_SKEL);
        }
        self.relayout();
    }

    fn build_blocks(&self, res: &TranslationResult) -> Vec<Block> {
        let short_tr = is_headline(&res.translation);
        let word = self.orig_word;
        let mut bl = Vec::new();
        // bản dịch cỡ gần bằng câu gốc (như ảnh mẫu): từ đơn 16, câu ngắn / vừa 15, đoạn dài 14; chữ thường, không đậm
        let medium = res.translation.chars().count() <= 160 && !res.translation.contains('\n');
        let px = if word { 16 } else if short_tr || medium { 15 } else { 14 };
        bl.push(Block::new(&res.translation, px, self.pal.txt));
        let title = |t: &str| {
            let mut b = Block::new(&t.to_uppercase(), 10, self.pal.dim);
            b.bold = true;
            b.before = 14;
            b.after = 3;
            b
        };
        if !res.meanings.is_empty() {
            bl.push(title(crate::i18n::tr("Nghĩa", "Meanings")));
            for m in &res.meanings {
                let mut b = Block::new(&m.words.join(" · "), 13, self.pal.body);
                b.lead = m.pos.clone();
                b.italic = true;
                b.before = 3;
                b.after = 3;
                bl.push(b);
            }
        }
        if !res.synonyms.is_empty() {
            bl.push(title(crate::i18n::tr("Từ đồng nghĩa", "Synonyms")));
            let mut b = Block::new(&res.synonyms.join(" · "), 13, self.pal.body);
            b.before = 3;
            b.after = 3;
            bl.push(b);
        }
        if !res.examples.is_empty() {
            bl.push(title(crate::i18n::tr("Ví dụ", "Examples")));
            for x in &res.examples {
                let mut b = Block::new(x, 13, self.pal.muted);
                b.lead = "•".into();
                b.before = 4;
                b.after = 4;
                bl.push(b);
            }
        }
        for b in &mut bl {
            b.lead_color = self.pal.dim;
        }
        bl
    }

    /// Đo từng khối: trả về (cao tổng, danh sách (y đầu, cao chữ, rộng phần dẫn)).
    fn measure_blocks(&self, hdc: HDC, width: i32) -> (i32, Vec<(i32, i32, i32)>) {
        let mut y = 0;
        let mut out = Vec::new();
        for b in &self.blocks {
            y += self.px(b.before as f32);
            let f = gfx::ui(self.px(b.px as f32), b.bold, b.italic);
            let (lead_w0, lead_h) = if b.lead.is_empty() { (0, 0) } else { gfx::measure(hdc, &b.lead, f, 0) };
            let lead_w = if b.lead.is_empty() { 0 } else { lead_w0 + self.px(6.0) };
            let inset = if b.inset { self.px(ADD_INSET) } else { 0 };
            let tw = (width - lead_w - inset).max(self.px(40.0));
            let (_, h) = gfx::measure(hdc, &b.text, f, tw);
            let bh = h.max(lead_h);
            out.push((y, bh, lead_w));
            y += bh + self.px(b.after as f32);
        }
        (y, out)
    }

    fn relayout(&mut self) {
        unsafe {
            let hdc = GetDC(Some(self.hwnd));
            let l = self.compute_layout(hdc);
            ReleaseDC(Some(self.hwnd), hdc);
            self.layout = l;
            self.rebuild_tips();
            let max_scroll = (self.layout.content_h - (self.layout.body.bottom - self.layout.body.top)).max(0);
            self.scroll = self.scroll.clamp(0, max_scroll);
            self.apply_size_and_position();
        }
    }

    fn compute_layout(&self, hdc: HDC) -> Layout {
        let mut l = Layout::default();
        let pad = self.px(PAD);
        let inner = self.px(INNER_W);
        let w = self.px(BODY_W);
        let btn = self.px(BTN);
        let gap = self.px(GAP);
        let section = self.px(SECTION);
        let mut y = pad;
        l.w = w;
        l.src_label = self.src_label();
        l.tgt_label = langs::name(&self.tgt_code);

        if self.loading {
            // khung chờ phủ kín cả thẻ, tỉ lệ 825:305 như ảnh mẫu
            let h = self.px(SK_H * SK_K);
            l.skel = Some(rc(0, 0, w, h));
            l.h = h;
            return l;
        }

        // ---- hàng đầu: câu gốc (chữ xám) bên trái; loa và ghim là hai nút tròn ở góc phải.
        // Nhấp đúp vào câu gốc = sao chép câu gốc.
        let word = self.orig_word;
        let opx = self.px(if word { 17.0 } else { 14.0 });
        let of = gfx::ui(opx, word, false);
        let pin_x = w - pad - btn;
        let spk1_x = pin_x - gap - btn;
        let ow = (spk1_x - gap - pad).max(self.px(60.0));
        let (lines, lh) = gfx::fit_lines(hdc, &self.shown, of, ow, 2);
        let text_h = lh * lines + 2;
        let row_h = btn.max(text_h);
        let by = y + (row_h - btn) / 2; // nút và chữ cùng căn giữa theo chiều dọc của hàng
        let pin = rc(pin_x, by, btn, btn);
        let spk1 = rc(spk1_x, by, btn, btn);
        l.orig = rc(pad, y + (row_h - text_h) / 2, ow, text_h);
        l.orig_lines = lines;
        l.orig_px = opx;
        l.orig_bold = word;
        l.orig_color = if word { self.pal.txt } else { self.pal.muted };
        l.hits.push((Id::Orig, l.orig));
        if self.show_spk1 {
            l.hits.push((Id::Spk1, spk1));
        }
        l.hits.push((Id::Pin, pin));
        y += row_h + section;

        // ---- đường kẻ ngăn
        let th = self.px(1.0).max(1);
        l.divider = rc(pad, y, inner, th);
        y += th + section;

        // ---- bản dịch (chữ to, màu trắng)
        let (g_l, g_t, g_r, g_b) = native::work_area_at(self.anchor.0, self.anchor.1);
        let _ = (g_l, g_r);
        let room = (self.anchor.1 - g_t).max(g_b - self.anchor.1);
        let max_h = ((room as f32 / self.scale - 250.0).clamp(90.0, 320.0) * self.scale) as i32;
        let (content_h, rows) = self.measure_blocks(hdc, inner);
        l.content_h = content_h;
        l.rows = rows;
        let tb_h = content_h.min(max_h).max(self.px(30.0));
        l.body = rc(pad, y, inner, tb_h);
        y += tb_h + section;

        // ---- hàng cuối: [khung ngôn ngữ: nguồn -> đích]   [loa] [sao chép] [+]
        
        let tools_left = if self.error.is_none() {
            let add = rc(w - pad - btn, y, btn, btn);
            let copy = rc(add.left - gap - btn, y, btn, btn);
            let spk2 = rc(copy.left - gap - btn, y, btn, btn);
            l.hits.push((Id::Add, add));
            l.hits.push((Id::Spk2, spk2));
            l.hits.push((Id::Copy, copy));
            spk2.left
        } else {
            let rw = self.px(64.0);
            let retry = rc(w - pad - rw, y + (btn - self.px(28.0)) / 2, rw, self.px(28.0));
            l.hits.push((Id::Retry, retry));
            retry.left
        };
        // khung ngôn ngữ lấp hết chỗ còn lại; hai ô nguồn / đích luôn rộng bằng nhau, mũi tên ở giữa
        let pill_w = (tools_left - gap - pad).max(self.px(120.0));
        l.pill = Some(rc(pad, y, pill_w, btn));
        let inset = self.px(PILL_INSET);
        let arrow_w = self.px(ARROW_W);
        let seg_w = ((pill_w - 2 * inset - arrow_w) / 2).max(self.px(40.0));
        let seg_h = btn - 2 * inset;
        let mut x = pad + inset;
        l.hits.push((Id::Src, rc(x, y + inset, seg_w, seg_h)));
        x += seg_w;
        x += arrow_w;
        l.hits.push((Id::Tgt, rc(x, y + inset, seg_w, seg_h)));
        let tgt_cx = x + seg_w / 2;
        // Chỉ ô nguồn có nền, còn chữ đích nằm giữa ô đích (không nền) nên mũi tên đặt giữa hai ô sẽ trông
        // sát ô nguồn và xa chữ "English". Đặt mũi tên sao cho khoảng cách từ MÉP Ô NGUỒN đến mũi tên
        // bằng khoảng cách từ mũi tên đến ĐẦU CHỮ ĐÍCH. Vùng bấm của mũi tên đi theo (được thêm sau cùng
        // nên thắng ô đích ở chỗ chồng nhau, xem hit_at).
        let max_label = seg_w - 2 * self.px(2.0);
        let tgt_w = gfx::measure(hdc, &l.tgt_label, gfx::ui(self.px(13.0), true, false), 0).0.min(max_label);
        let src_edge = pad + inset + seg_w;
        let tgt_left = tgt_cx - tgt_w / 2;
        let half = arrow_w / 2;
        let swap_cx = ((src_edge + tgt_left) / 2).max(src_edge + half);
        l.hits.push((Id::Swap, rc(swap_cx - half, y + inset, arrow_w, seg_h)));
        y += btn;
        l.h = y + pad;
        l
    }

    /// Chú thích khi rê chuột vào các nút (giống bản cũ).
    fn rebuild_tips(&mut self) {
        use crate::i18n::tr;
        self.tips.clear();
        let items: Vec<(RECT, &str)> = self
            .layout
            .hits
            .iter()
            .filter_map(|(id, r)| {
                let t = match id {
                    Id::Swap => tr("Đổi chiều dịch", "Swap languages"),
                    Id::Pin => tr("Ghim (không tự đóng)", "Pin (keep open)"),
                    Id::Spk1 => tr("Nghe câu gốc", "Listen to original"),
                    Id::Spk2 => tr("Nghe bản dịch", "Listen to translation"),
                    Id::Copy => tr("Sao chép bản dịch", "Copy translation"),
                    Id::Add => tr("Ghi nhớ", "Save to notes"),
                    _ => return None,
                };
                Some((*r, t))
            })
            .collect();
        for (r, t) in items {
            self.tips.add(r, t);
        }
        if !self.loading && self.error.is_none() && !self.text.is_empty() {
            let o = self.layout.orig;
            let tip = format!("{}\n\n({})", self.shown, crate::i18n::tr("Nhấp đúp để sao chép câu gốc", "Double-click to copy the original text"));
            self.tips.add(o, &tip);
        }
    }

    fn apply_size_and_position(&mut self) {
        let (w, h) = (self.layout.w, self.layout.h);
        let (gl, gt, gr, gb) = native::work_area_at(self.anchor.0, self.anchor.1);
        let m = self.px(8.0);
        let (mut x, mut y) = (0, 0);
        let mut moved = false;
        if !self.pinned && !self.user_moved {
            let above_room = self.anchor.1 - gt - self.px(14.0) - m;
            let below_room = gb - self.anchor.1 - self.px(24.0) - m;
            let above = *self.above.get_or_insert(above_room >= self.px(300.0) || above_room >= below_room);
            x = gl + m.max((self.anchor.0 - w / 2).min(gr - w - m) - gl);
            y = if above { self.anchor.1 - self.px(14.0) - h } else { self.anchor.1 + self.px(24.0) };
            y = (gt + m).max(y.min(gb - h - m));
            moved = true;
            self.rest = (x, y);
            y += self.dy.round() as i32; // đang trượt thì giữ nguyên độ lệch hiện tại, không giật
        }
        unsafe {
            let flags = SWP_NOACTIVATE | if moved { SWP_NOZORDER } else { SWP_NOZORDER | SWP_NOMOVE };
            let _ = SetWindowPos(self.hwnd, None, x, y, w, h, flags);
            if self.rgn_size != (w, h) {
                self.rgn_size = (w, h);
                let d = self.px(CARD_R) * 2;
                let r = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
                SetWindowRgn(self.hwnd, Some(r), true); // hệ thống giữ và tự giải phóng vùng này
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Id> {
        self.layout
            .hits
            .iter()
            .rev()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|(id, _)| *id)
    }

    fn rect_of(&self, id: Id) -> Option<RECT> {
        self.layout.hits.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
    }

    // ---------------------------------------------------------------- hành động
    fn click(&mut self, id: Id) -> Option<Effect> {
        match id {
            Id::Orig => None, // chỉ nhấp đúp mới có tác dụng (xem copy_source)
            Id::Src => Some(Effect::PickLang(true)),
            Id::Tgt => Some(Effect::PickLang(false)),
            Id::Swap => {
                let native_l = self.settings.native();
                let nt = if langs::same(&self.tgt_code, &native_l) { self.settings.foreign() } else { native_l };
                self.manual = Some(("auto".into(), nt));
                self.show_loading();
                Some(Effect::Translate(self.manual.clone()))
            }
            Id::Pin => {
                self.pinned = !self.pinned;
                self.probe.pinned.store(self.pinned, Ordering::SeqCst);
                self.repaint();
                None
            }
            Id::Spk1 => Some(Effect::Speak(self.text.clone(), self.detected.clone())),
            Id::Spk2 => self.res.as_ref().map(|r| Effect::Speak(r.translation.clone(), r.tl.clone())),
            Id::Copy => {
                let t = self.res.as_ref()?.translation.clone();
                self.copied = true;
                unsafe {
                    SetTimer(Some(self.hwnd), T_COPY, 1300, None);
                }
                self.repaint();
                Some(Effect::Copy(t))
            }
            Id::Retry => {
                self.show_loading();
                Some(Effect::Translate(self.manual.clone()))
            }
            Id::Add => {
                if self.res.is_some() && !self.noted && self.error.is_none() { Some(Effect::Add) } else { None }
            }
        }
    }

    /// Nhấp đúp vào câu gốc: chép nguyên câu gốc vào clipboard; câu gốc đổi sang màu xanh lá ~1,3 giây để báo đã chép.
    fn copy_source(&mut self) -> Option<Effect> {
        if self.loading || self.text.is_empty() {
            return None;
        }
        let t = self.text.clone();
        self.copied_src = true;
        unsafe {
            SetTimer(Some(self.hwnd), T_COPY, 1300, None);
        }
        self.repaint();
        Some(Effect::Copy(t))
    }

    fn picked(&mut self, code: &str, is_src: bool) -> Option<Effect> {
        if is_src { self.src_code = code.to_string() } else { self.tgt_code = code.to_string() }
        self.manual = Some((self.src_code.clone(), self.tgt_code.clone()));
        self.show_loading();
        Some(Effect::Translate(self.manual.clone()))
    }
}

/// Hộp chọn ngôn ngữ nổi (ô tìm + danh sách có cờ), mở ngay dưới viên ngôn ngữ.
fn pick_language(is_src: bool) {
    let info = with(|c| {
        let r = c.layout.pill.or_else(|| c.rect_of(if is_src { Id::Src } else { Id::Tgt }))?;
        let cur = if is_src { c.src_code.clone() } else { c.tgt_code.clone() };
        let mut entries: Vec<(String, String)> = Vec::new();
        if is_src {
            entries.push(("auto".into(), crate::i18n::tr("Tự động", "Auto-detect").into()));
        }
        for (code, name) in langs::ALL {
            if is_src && c.src_code == "auto" && langs::same(code, &c.detected) {
                continue; // ngôn ngữ vừa nhận diện đã hiện ở viên rồi
            }
            entries.push((code.to_string(), name.to_string()));
        }
        c.probe.popup.store(true, Ordering::SeqCst);
        let mut pt = POINT { x: c.px(10.0), y: r.bottom + c.px(6.0) };
        unsafe {
            let _ = ClientToScreen(c.hwnd, &mut pt);
            let picker_h = c.px(10.0 + 40.0 + 8.0 + 250.0 + 10.0);
            let (_, _, _, work_bottom) = native::work_area_at(pt.x, pt.y);
            if pt.y + picker_h > work_bottom {
                let mut top = POINT { x: r.left, y: r.top };
                let _ = ClientToScreen(c.hwnd, &mut top);
                pt.y = top.y - picker_h - c.px(6.0);
            }
        }
        Some((entries, cur, (pt.x, pt.y), c.scale, c.px(BODY_W - 20.0), c.settings.card_theme().min(3), c.probe.clone()))
    })
    .flatten();
    let Some((entries, cur, pos, scale, width, theme, probe)) = info else { return };
    popup::open_lang_picker(
        entries, &cur, pos, scale, width, theme,
        move |code| {
            let eff = with(|c| c.picked(&code, is_src)).flatten();
            if let Some(e) = eff {
                emit(e);
            }
        },
        move || probe.popup.store(false, Ordering::SeqCst),
    );
}

// ---------------------------------------------------------------- vẽ

/// Nút tròn có nền (loa, ghim, sao chép).
fn circle_button(hdc: HDC, r: RECT, glyph: &str, size: i32, fg: u32, bg: u32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    gfx::fill_round(hdc, r.left, r.top, w, h, w.min(h) / 2, bg);
    gfx::draw_text(hdc, glyph, r, gfx::icon(size), fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

impl Card {
    fn paint(&self, hdc: HDC) {
        let l = &self.layout;
        // nền đen quanh bốn góc bo tròn (vùng cửa sổ cắt bỏ phần này), rồi tới thân thẻ
        gfx::fill_rect(hdc, rc(0, 0, l.w, l.h), self.pal.bg);
        gfx::stroke_round(hdc, 0, 0, l.w, l.h, self.px(CARD_R), self.pal.border, 1.0);
        if let Some(sk) = l.skel {
            self.paint_skeleton(hdc, sk);
            return;
        }
        let hov = |id: Id| self.hover == Some(id);
        // đường kẻ ngăn câu gốc và bản dịch
        gfx::fill_rect(hdc, l.divider, self.pal.divider);
        // khung chứa hai ngôn ngữ
        if let Some(p) = l.pill {
            gfx::fill_round(hdc, p.left, p.top, p.right - p.left, p.bottom - p.top, self.px(PILL_R), self.pal.pill);
        }
        let circle = |r: &RECT, glyph: &str, size: f32, id: Id| {
            let h = hov(id);
            circle_button(hdc, *r, glyph, self.px(size), if h { self.pal.icon_hover } else { self.pal.icon }, if h { self.pal.hover } else { self.pal.circle });
        };
        for (id, r) in &l.hits {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            match id {
                Id::Orig => {} // chữ câu gốc vẽ ở dưới
                Id::Src | Id::Tgt => {
                    // ô nguồn nổi lên (xám sáng); ô đích chỉ sáng khi rê chuột
                    let bg = match (*id, hov(*id)) {
                        (Id::Src, true) => Some(self.pal.seg_hover),
                        (Id::Src, false) => Some(self.pal.seg),
                        (_, true) => Some(self.pal.src_hover),
                        _ => None,
                    };
                    if let Some(bg) = bg {
                        gfx::fill_round(hdc, r.left, r.top, w, h, self.px(SEG_R), bg);
                    }
                    let label = if *id == Id::Src { &l.src_label } else { &l.tgt_label };
                    let tr = RECT { left: r.left + self.px(2.0), top: r.top, right: r.right - self.px(2.0), bottom: r.bottom };
                    gfx::draw_text(hdc, label, tr, gfx::ui(self.px(13.0), true, false), self.pal.fore,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                }
                Id::Swap => {
                    gfx::draw_text(hdc, G_FORWARD, *r, gfx::icon(self.px(14.0)), if hov(*id) { self.pal.txt } else { self.pal.muted },
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                Id::Pin => {
                    if self.pinned {
                        circle_button(hdc, *r, G_PIN, self.px(14.0), 0xFFFFFF, if hov(*id) { self.pal.primary_hover } else { self.pal.primary });
                    } else {
                        circle(r, G_PIN, 14.0, *id);
                    }
                }
                Id::Spk1 | Id::Spk2 => circle(r, G_VOLUME, 14.0, *id),
                Id::Copy => {
                    if self.copied {
                        circle_button(hdc, *r, G_CHECK, self.px(14.0), self.pal.green, if hov(*id) { self.pal.hover } else { self.pal.circle });
                    } else {
                        circle(r, G_COPY, 14.0, *id);
                    }
                }
                Id::Retry => {
                    let c = if hov(*id) { self.pal.txt } else { self.pal.link };
                    gfx::draw_text(hdc, crate::i18n::tr("Thử lại", "Retry"), *r, gfx::ui(self.px(14.0), false, false), c, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                }
                Id::Add => {
                    let (bg, fg, glyph) = if self.noted {
                        (self.pal.add_done, 0xFFFFFF, G_CHECK)
                    } else if self.res.is_none() || self.error.is_some() {
                        (self.pal.add_off, self.pal.dim, G_ADD)
                    } else if hov(*id) {
                        (self.pal.primary_hover, 0xFFFFFF, G_ADD)
                    } else {
                        (self.pal.primary, 0xFFFFFF, G_ADD)
                    };
                    circle_button(hdc, *r, glyph, self.px(16.0), fg, bg);
                }
            }
        }
        // câu gốc
        let of = gfx::ui(l.orig_px, l.orig_bold, false);
        let ocol = if self.copied_src { self.pal.green } else { l.orig_color };
        gfx::draw_text(hdc, &self.shown, l.orig, of, ocol, DRAW_TEXT_FORMAT(DT_NOPREFIX.0 | DT_WORDBREAK.0 | DT_END_ELLIPSIS.0));
        self.paint_body(hdc);
    }

    fn paint_body(&self, hdc: HDC) {
        let l = &self.layout;
        let body = l.body;
        unsafe {
            let saved = SaveDC(hdc);
            IntersectClipRect(hdc, body.left, body.top, body.right, body.bottom);
            for (b, &(y, h, lead_w)) in self.blocks.iter().zip(l.rows.iter()) {
                let top = body.top + y - self.scroll;
                if top + h < body.top || top > body.bottom {
                    continue;
                }
                let f = gfx::ui(self.px(b.px as f32), b.bold, b.italic);
                if !b.lead.is_empty() {
                    gfx::draw_text(hdc, &b.lead, rc(body.left, top, lead_w, h), f, b.lead_color, DT_LEFT | DT_TOP | DT_SINGLELINE);
                }
                let inset = if b.inset { self.px(ADD_INSET) } else { 0 };
                let tr = RECT { left: body.left + lead_w, top, right: body.right - inset, bottom: top + h + 2 };
                gfx::draw_text(hdc, &b.text, tr, f, b.color, gfx::TEXT_FLAGS);
            }
            let _ = RestoreDC(hdc, saved);
            // thanh cuộn mảnh khi nội dung dài hơn khung
            let vis = body.bottom - body.top;
            if l.content_h > vis {
                let th = (vis * vis / l.content_h).max(self.px(24.0));
                let ty = body.top + (self.scroll * (vis - th) / (l.content_h - vis).max(1));
                gfx::fill_round(hdc, body.right - self.px(3.0), ty, self.px(3.0), th, self.px(2.0), self.pal.border);
            }
        }
    }

    fn paint_skeleton(&self, hdc: HDC, sk: RECT) {
        let w = (sk.right - sk.left) as f32;
        let x0 = sk.left as f32 - w * 0.7 + self.phase * w * 2.1;
        let band = w * 0.7;
        let shapes = SK_SHAPES.map(|(x, y, ww, hh, r)| {
            let (pw, ph) = (self.px(ww * SK_K), self.px(hh * SK_K));
            (sk.left + self.px(x * SK_K), sk.top + self.px(y * SK_K), pw, ph, self.px(r * SK_K).min(ph / 2))
        });
        gfx::fill_round_wave_all(hdc, &shapes, x0, band, self.pal.skel1, self.pal.skel2);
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
        WM_MOUSEACTIVATE => return LRESULT(3), // MA_NOACTIVATE: bấm vào thẻ không kích hoạt nó
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN | WM_NCRBUTTONUP => return LRESULT(0),
        WM_DPICHANGED => return LRESULT(0), // tự tính tỉ lệ theo màn hình nên bỏ qua
        WM_EXITSIZEMOVE => {
            with(|c| c.user_moved = true);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: loword(lparam), y: hiword(lparam) };
            let _ = ScreenToClient(hwnd, &mut pt);
            // vùng trống của thẻ kéo được như thanh tiêu đề
            let hit = with(|c| c.hit_at(pt.x, pt.y).is_some());
            return LRESULT(match hit {
                Some(true) => 1,
                Some(false) => 2,
                None => 1,
            });
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                let over = with(|c| {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(c.hwnd, &mut pt);
                    c.hit_at(pt.x, pt.y).is_some_and(|id| id != Id::Orig) // câu gốc giữ con trỏ mũi tên
                });
                if over == Some(true) {
                    SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return LRESULT(1);
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_MOUSEMOVE => {
            let (x, y) = (loword(lparam), hiword(lparam));
            with(|c| {
                let h = c.hit_at(x, y);
                if h != c.hover {
                    c.hover = h;
                    c.repaint();
                }
                if !c.tracking {
                    c.tracking = true;
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: c.hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut t);
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with(|c| {
                c.tracking = false;
                if c.hover.is_some() {
                    c.hover = None;
                    c.repaint();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = (loword(lparam), hiword(lparam));
            with(|c| c.pressed = c.hit_at(x, y));
            let _ = SetCapture(hwnd);
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            // lớp cửa sổ có CS_DBLCLKS nên lần bấm thứ hai đến đây thay vì WM_LBUTTONDOWN
            let (x, y) = (loword(lparam), hiword(lparam));
            let eff = with(|c| {
                let h = c.hit_at(x, y);
                if h == Some(Id::Orig) {
                    c.pressed = None;
                    c.copy_source()
                } else {
                    c.pressed = h; // các nút khác xử lý như một lần bấm bình thường
                    None
                }
            })
            .flatten();
            match eff {
                Some(e) => emit(e),
                None => {
                    let _ = SetCapture(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = (loword(lparam), hiword(lparam));
            let eff = with(|c| {
                let down = c.pressed.take();
                let up = c.hit_at(x, y);
                match (down, up) {
                    (Some(a), Some(b)) if a == b => c.click(a),
                    _ => None,
                }
            })
            .flatten();
            if let Some(e) = eff {
                emit(e);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            with(|c| {
                let vis = c.layout.body.bottom - c.layout.body.top;
                let max = (c.layout.content_h - vis).max(0);
                if max > 0 {
                    c.scroll = (c.scroll - delta * c.px(40.0) / 120).clamp(0, max);
                    c.repaint();
                }
            });
            return LRESULT(0);
        }
        WM_TIMER => {
            match wparam.0 {
                T_SKEL => {
                    with(|c| {
                        c.phase = (c.phase + 0.02) % 1.0;
                        if c.loading {
                            c.repaint();
                        }
                    });
                }
                T_COPY => {
                    let _ = KillTimer(Some(hwnd), T_COPY);
                    with(|c| {
                        c.copied = false;
                        c.copied_src = false;
                        c.repaint();
                    });
                }
                T_ANIM => {
                    with(|c| c.tick_anim());
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            gfx::paint_buffered(hwnd, |mem, _, _| {
                with(|c| c.paint(mem));
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

//! Dịch bằng endpoint miễn phí của Google: chuẩn hoá chữ, chia khúc theo hệ chữ, gửi dự phòng
//! (hedging), bộ nhớ đệm, đoán ngôn ngữ nhanh. Không phụ thuộc hệ điều hành: lớp mạng được cắm
//! vào qua `set_fetcher` (bản Windows dùng WinHTTP, bản kiểm thử dùng mạng giả).

use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, LazyLock, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::langs;

const ENDPOINTS: [&str; 3] = [
    "https://translate.googleapis.com/translate_a/single",
    "https://translate.google.com/translate_a/single",
    "https://translate.google.com.vn/translate_a/single",
];
/// Endpoint dự phòng (quota riêng, ít thông tin hơn: chỉ có bản dịch).
const LITE_ENDPOINT: &str = "https://clients5.google.com/translate_a/t";

const HEDGE: Duration = Duration::from_millis(600); // chờ endpoint đầu; chưa xong thì gửi thêm sang endpoint kế
const RETRIES: usize = 1; // số lần thử lại khi gặp 429/5xx
const COOLDOWN: f64 = 20.0; // giây tạm bỏ một endpoint sau khi nó trả 429
const FAIL_LATENCY: f64 = 3.0; // giây "phạt" ghi cho endpoint vừa lỗi (không phải 429), để nó tụt xuống cuối hàng
/// Số bản dịch tối đa giữ trong bộ nhớ đệm.
pub const CACHE_MAX: usize = 200;
/// Văn bản dài hơn ngần này byte thì không lưu đệm: hiếm khi dịch lại đúng đoạn đó, mà mỗi mục chiếm cả đoạn gốc lẫn bản dịch,
/// nên đệm 200 đoạn dài có thể giữ hàng chục MB. Giới hạn này chặn mức tối đa của bộ đệm ở cỡ vài MB.
const CACHE_TEXT_MAX: usize = 2000;
const LONG: usize = 60; // >= ngần này ký tự thì chỉ lấy bản dịch (bỏ nghĩa/ví dụ cho nhẹ)
const CHUNK: usize = 450; // cắt đoạn dài thành các khúc và dịch song song
const CHUNK_PARALLEL: usize = 4;

pub const VI_CHARS: &str = "ăâđêôơưĂÂĐÊÔƠƯàáãéèíìóòõúùýÀÁÃÉÈÍÌÓÒÕÚÙÝ\
ạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỷỹỵ\
ẠẢẤẦẨẪẬẮẰẲẴẶẸẺẼẾỀỂỄỆỈỊỌỎỐỒỔỖỘỚỜỞỠỢỤỦỨỪỬỮỰỲỶỸỴ";

// ---------------------------------------------------------------- kiểu dữ liệu

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meaning {
    pub pos: String,
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationResult {
    pub translation: String,
    pub detected: String,
    pub meanings: Vec<Meaning>,
    pub synonyms: Vec<String>,
    pub examples: Vec<String>,
    /// Ngôn ngữ đích thực tế đã dịch sang.
    pub tl: String,
}

impl Default for TranslationResult {
    fn default() -> Self {
        Self {
            translation: String::new(),
            detected: "auto".into(),
            meanings: Vec::new(),
            synonyms: Vec::new(),
            examples: Vec::new(),
            tl: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TrError {
    /// HTTP 429, kèm số giây nên chờ (0 nếu không rõ).
    RateLimited(f64),
    /// Lỗi kết nối (DNS, TLS, hết giờ, đứt mạng...).
    Network(String),
    Other(String),
}

impl fmt::Display for TrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrError::RateLimited(_) => write!(f, "HTTP Error 429: Too Many Requests"),
            TrError::Network(m) | TrError::Other(m) => write!(f, "{}", m),
        }
    }
}
impl std::error::Error for TrError {}

type Res<T> = Result<T, TrError>;

fn other<T>(m: &str) -> Res<T> {
    Err(TrError::Other(m.to_string()))
}

/// Đổi lỗi kỹ thuật thành câu dễ hiểu cho người dùng (theo ngôn ngữ giao diện đang chọn).
/// Các chuỗi lỗi bên trong vẫn là tiếng Việt cố định (có chỗ so khớp bằng chữ); chỉ phần hiện ra mới được dịch.
pub fn friendly_error(e: &TrError) -> String {
    use crate::i18n::tr;
    let fail = tr("Không dịch được", "Translation failed");
    let offline = tr("Vui lòng kết nối mạng rồi thử lại", "Please check your internet connection and try again");
    if let TrError::Network(_) = e {
        return format!("{} ({})", fail, offline);
    }
    let m = e.to_string();
    if looks_offline(&m) {
        return format!("{} ({})", fail, offline);
    }
    format!("{} ({})", fail, localize_detail(&m))
}

/// Thông điệp lỗi này có phải do không có mạng / hết giờ chờ không (so khớp theo chữ, không phân biệt hoa thường).
fn looks_offline(m: &str) -> bool {
    let l = m.to_lowercase();
    ["no such host", "không kết nối được", "quá thời gian chờ", "timed out", "network"]
        .iter()
        .any(|k| l.contains(k))
}

/// Bản tiếng Anh của các chuỗi lỗi bên trong; chuỗi lạ (mã HTTP, lỗi hệ thống...) giữ nguyên. Không cấp phát.
fn localize_detail(m: &str) -> &str {
    if !crate::i18n::is_en() {
        return m;
    }
    match m {
        "phản hồi không hợp lệ" => "invalid response",
        "phản hồi rỗng" => "empty response",
        "lỗi nội bộ khi dịch nhiều khúc" => "internal error while translating several parts",
        "Google đang giới hạn tần suất dịch. Đợi vài giây rồi bấm Thử lại." => {
            "Google is limiting translation requests. Wait a few seconds, then press Retry."
        }
        _ if m.starts_with("phản hồi không phải JSON") => "the response is not valid JSON",
        _ => m,
    }
}

// ---------------------------------------------------------------- cắm lớp mạng

pub type Fetcher = dyn Fn(&str) -> Res<Vec<u8>> + Send + Sync;
type HeadFn = dyn Fn(&str) + Send + Sync;

static FETCHER: RwLock<Option<Arc<Fetcher>>> = RwLock::new(None);
static HEAD_FN: RwLock<Option<Arc<HeadFn>>> = RwLock::new(None);
static RESET_FN: RwLock<Option<Arc<HeadFn>>> = RwLock::new(None);

/// Đặt hàm lấy dữ liệu thô từ URL (None = bỏ). Dùng cho lớp mạng thật và cho kiểm thử.
pub fn set_fetcher(f: Option<Arc<Fetcher>>) {
    *FETCHER.write().unwrap() = f;
}
/// Hàm "làm nóng" kết nối tới một máy chủ (HEAD).
pub fn set_head_fn(f: Option<Arc<HeadFn>>) {
    *HEAD_FN.write().unwrap() = f;
}
/// Hàm được gọi khi cần bỏ kết nối/DNS cũ (đổi mạng, bật VPN...).
pub fn set_reset_fn(f: Option<Arc<HeadFn>>) {
    *RESET_FN.write().unwrap() = f;
}

fn fetch(url: &str) -> Res<Vec<u8>> {
    let f = FETCHER.read().unwrap().clone();
    match f {
        Some(f) => f(url),
        None => Err(TrError::Network("không kết nối được".into())),
    }
}

// ---------------------------------------------------------------- trạng thái dùng chung

static START: OnceLock<Instant> = OnceLock::new();
fn now() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64() + 1000.0
}

type FMap = LazyLock<Mutex<HashMap<String, f64>>>;
static COOL_UNTIL: FMap = LazyLock::new(Default::default); // endpoint -> thời điểm dùng lại
static LATENCY: FMap = LazyLock::new(Default::default); // host -> thời gian phản hồi trung bình
static LAST_USE: FMap = LazyLock::new(Default::default); // host -> lần dùng cuối

/// Bộ nhớ đệm kiểu LRU: mỗi mục mang nhãn "lần dùng cuối" (số tăng dần); đầy thì bỏ mục có nhãn nhỏ nhất.
/// Khoá chỉ lưu một lần (không còn hàng đợi thứ hai chép lại khoá), tra cứu và cập nhật nhãn cùng một lượt.
struct Cache {
    map: HashMap<String, (TranslationResult, u64)>,
    tick: u64,
}
impl Cache {
    fn next_stamp(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache { map: HashMap::new(), tick: 0 }));

pub fn clear_cache() {
    CACHE.lock().unwrap().map.clear();
}

/// Quên các endpoint đang bị "phạt" và độ trễ đã đo; yêu cầu lớp mạng bỏ kết nối cũ.
pub fn reset_network() {
    COOL_UNTIL.lock().unwrap().clear();
    LATENCY.lock().unwrap().clear();
    LAST_USE.lock().unwrap().clear();
    let f = RESET_FN.read().unwrap().clone();
    if let Some(f) = f {
        f("");
    }
}

fn host_of(url: &str) -> &str {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?']).next().unwrap_or("")
}

/// Endpoint nhanh nhất (theo độ trễ đã đo) xếp trước; endpoint chưa đo coi như 0 nên được thử sớm.
fn order<'a>(eps: &[&'a str]) -> Vec<&'a str> {
    let lat = LATENCY.lock().unwrap();
    let mut v: Vec<&'a str> = eps.to_vec();
    v.sort_by(|a, b| {
        let la = lat.get(host_of(a)).copied().unwrap_or(0.0);
        let lb = lat.get(host_of(b)).copied().unwrap_or(0.0);
        la.partial_cmp(&lb).unwrap_or(std::cmp::Ordering::Equal)
    });
    v
}

fn head(host: &str) {
    let f = HEAD_FN.read().unwrap().clone();
    if let Some(f) = f {
        f(host);
    }
}

/// Gọi lúc vừa thấy bôi đen: nếu kết nối nhàn rỗi lâu thì mở sẵn để lần dịch tới nhanh.
pub fn prewarm() {
    let host = host_of(order(&ENDPOINTS)[0]).to_string();
    {
        let mut lu = LAST_USE.lock().unwrap();
        if let Some(t) = lu.get(&host) {
            if now() - *t < 25.0 {
                return;
            }
        }
        lu.insert(host.clone(), now());
    }
    std::thread::spawn(move || head(&host));
}

/// Gọi một lần lúc khởi động: phân giải DNS, bắt tay TLS sẵn.
pub fn warm_up() {
    std::thread::spawn(|| {
        for ep in ENDPOINTS.iter().take(2) {
            let host = host_of(ep);
            head(host);
            LAST_USE.lock().unwrap().insert(host.to_string(), now());
        }
    });
}

// ---------------------------------------------------------------- phân tích phản hồi

static NULL: Value = Value::Null;

fn at(v: &Value, i: usize) -> &Value {
    v.as_array().and_then(|a| a.get(i)).unwrap_or(&NULL)
}
fn is_arr(v: &Value) -> bool {
    v.is_array()
}
fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn strip_tags(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let cs: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '<' {
            // <[^>]+> : cần ít nhất một ký tự khác '>' rồi tới '>'
            let mut j = i + 1;
            while j < cs.len() && cs[j] != '>' {
                j += 1;
            }
            if j < cs.len() && j > i + 1 {
                i = j + 1;
                continue;
            }
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

pub fn parse_response(data: &Value, sl: &str) -> TranslationResult {
    let mut r = TranslationResult::default();
    let seg = at(data, 0);
    if let Some(a) = seg.as_array() {
        r.translation = a.iter().map(|p| s(at(p, 0))).collect::<String>();
    }

    if let Some(bd) = at(data, 1).as_array() {
        for m in bd {
            let words = at(m, 1);
            r.meanings.push(Meaning {
                pos: s(at(m, 0)),
                words: words
                    .as_array()
                    .map(|a| a.iter().map(s).filter(|x| !x.is_empty()).take(5).collect())
                    .unwrap_or_default(),
            });
        }
    }

    if let Some(ss) = at(data, 11).as_array() {
        for g in ss {
            let Some(groups) = at(g, 1).as_array() else { continue };
            for sg in groups {
                if let Some(list) = at(sg, 0).as_array() {
                    r.synonyms.extend(list.iter().map(s).filter(|x| !x.is_empty()));
                }
            }
        }
        r.synonyms.truncate(6);
    }

    if let Some(ex) = at(at(data, 13), 0).as_array() {
        for x in ex {
            let t = strip_tags(&s(at(x, 0)));
            if !t.is_empty() {
                r.examples.push(t);
            }
        }
        r.examples.truncate(2);
    }

    let det = s(at(data, 2));
    r.detected = if det.is_empty() { sl.to_string() } else { det };
    r
}

/// Định dạng của endpoint dự phòng (client=dict-chrome-ex).
pub fn parse_lite(data: &Value, sl: &str) -> Res<TranslationResult> {
    let mut detected = sl.to_string();
    let tr: String;
    if let Some(obj) = data.as_object() {
        let mut t = String::new();
        if let Some(sents) = obj.get("sentences").and_then(|v| v.as_array()) {
            for x in sents {
                if let Some(tt) = x.as_object().and_then(|o| o.get("trans")) {
                    t.push_str(&s(tt));
                }
            }
        }
        if let Some(src) = obj.get("src") {
            if !s(src).is_empty() {
                detected = s(src);
            }
        }
        tr = t;
    } else if let Some(arr) = data.as_array().filter(|a| !a.is_empty()) {
        let first = &arr[0];
        if is_arr(first) {
            tr = s(at(first, 0));
            let d = s(at(first, 1));
            if !d.is_empty() {
                detected = d;
            }
        } else {
            tr = s(first);
        }
    } else {
        return other("phản hồi không hợp lệ");
    }
    if tr.is_empty() {
        return other("phản hồi rỗng");
    }
    Ok(TranslationResult { translation: tr, detected, ..Default::default() })
}

// ---------------------------------------------------------------- gọi mạng

fn parse_json(bytes: &[u8]) -> Res<Value> {
    serde_json::from_slice::<Value>(bytes).map_err(|e| TrError::Other(format!("phản hồi không phải JSON: {}", e)))
}

fn run_full(url: &str, sl: &str) -> Res<TranslationResult> {
    let t0 = now();
    let host = host_of(url);
    let res = fetch(url).and_then(|bytes| parse_json(&bytes)).map(|v| parse_response(&v, sl));
    match &res {
        Ok(_) => {
            let dt = now() - t0;
            let mut l = LATENCY.lock().unwrap();
            let v = match l.get(host) {
                Some(old) => 0.7 * old + 0.3 * dt,
                None => dt,
            };
            l.insert(host.to_string(), v);
            drop(l);
            LAST_USE.lock().unwrap().insert(host.to_string(), now());
        }
        // 429 đã có COOL_UNTIL lo; các lỗi khác (đứt kết nối, 403/5xx, trang chặn...) thì hạ endpoint này xuống cuối.
        // Trước đây endpoint hỏng không bao giờ có số đo nên luôn đứng đầu hàng và bị thử trước ở mọi lần dịch.
        Err(TrError::RateLimited(_)) => {}
        Err(_) => {
            let mut l = LATENCY.lock().unwrap();
            let e = l.entry(host.to_string()).or_insert(0.0);
            *e = e.max(FAIL_LATENCY);
        }
    }
    res
}

fn run_lite(url: &str, sl: &str) -> Res<TranslationResult> {
    let bytes = fetch(url)?;
    parse_lite(&parse_json(&bytes)?, sl)
}

/// Gửi tới endpoint đầu; nếu chậm hơn HEDGE (hoặc lỗi) mới gửi thêm sang endpoint kế.
/// Lấy kết quả nào về trước. Ít request hơn kiểu gửi đồng loạt nên cũng ít bị 429 hơn.
fn race(urls: Vec<String>, sl: &str) -> Res<TranslationResult> {
    let deadline = Instant::now() + Duration::from_secs(12);
    let (tx, rx) = mpsc::channel::<Res<TranslationResult>>();
    let mut next = 0usize;
    let mut pending = 0usize;
    let mut last: Option<TrError> = None;

    let launch = |next: &mut usize, pending: &mut usize| -> bool {
        if *next >= urls.len() {
            return false;
        }
        let u = urls[*next].clone();
        *next += 1;
        *pending += 1;
        let tx = tx.clone();
        let sl = sl.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(run_full(&u, &sl));
        });
        true
    };

    launch(&mut next, &mut pending);
    while pending > 0 {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let wait = if next < urls.len() { HEDGE.min(left) } else { left };
        match rx.recv_timeout(wait) {
            Ok(Ok(r)) => return Ok(r),
            Ok(Err(e)) => {
                pending -= 1;
                if !matches!(last, Some(TrError::RateLimited(_))) {
                    last = Some(e);
                }
                if pending == 0 && !launch(&mut next, &mut pending) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if next < urls.len() {
                    launch(&mut next, &mut pending); // endpoint đầu chậm: gửi thêm, không bỏ cái cũ
                } else {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    match last {
        Some(e) => Err(e),
        None => other("quá thời gian chờ, kiểm tra mạng"),
    }
}

/// Ký tự không cần mã hoá trong URL: A-Z a-z 0-9 - . _ ~
/// `inline(always)`: với `opt-level = "z"` trình biên dịch không tự inline, vòng lặp byte sẽ chậm hẳn.
#[inline(always)]
fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Mã hoá phần trăm kiểu Uri.EscapeDataString (chỉ giữ A-Z a-z 0-9 - . _ ~).
/// Một lượt, ghi thẳng byte vào bộ đệm: không cấp phát riêng cho từng byte như `format!("%{:02X}")`.
pub fn escape(sv: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out: Vec<u8> = Vec::with_capacity(sv.len() + sv.len() / 2 + 8);
    for &b in sv.as_bytes() {
        if unreserved(b) {
            out.push(b);
        } else {
            out.extend_from_slice(&[b'%', HEX[(b >> 4) as usize], HEX[(b & 15) as usize]]);
        }
    }
    String::from_utf8(out).expect("chỉ gồm byte ASCII")
}

fn gt_one(text: &str, sl: &str, tl: &str) -> Res<TranslationResult> {
    // >= LONG ký tự thì chỉ lấy bản dịch; nth() dừng sau LONG ký tự thay vì đếm hết đoạn
    gt_raw(text, sl, tl, text.chars().nth(LONG - 1).is_none())
}

/// Gọi mạng một lần. `full` = lấy thêm nghĩa/từ đồng nghĩa/ví dụ (chỉ để hiện trên thẻ); lượt dịch phụ thì khỏi.
fn gt_raw(text: &str, sl: &str, tl: &str, full: bool) -> Res<TranslationResult> {
    let dts = if full { "dt=t&dt=bd&dt=ss&dt=ex" } else { "dt=t" };
    let qs = format!("client=gtx&sl={}&tl={}&{}&q={}", escape(sl), escape(tl), dts, escape(text));
    let mut last: Option<TrError> = None;
    for attempt in 0..=RETRIES {
        let avail: Vec<&str> = {
            let cool = COOL_UNTIL.lock().unwrap();
            let t = now();
            ENDPOINTS.iter().copied().filter(|e| cool.get(*e).map_or(true, |until| *until <= t)).collect()
        };
        let eps = order(if avail.is_empty() { &ENDPOINTS } else { &avail });
        let urls: Vec<String> = eps.iter().map(|e| format!("{}?{}", e, qs)).collect();
        match race(urls, sl) {
            Ok(r) => return Ok(r),
            Err(TrError::RateLimited(ra)) => {
                last = Some(TrError::RateLimited(ra));
                let mut cool = COOL_UNTIL.lock().unwrap();
                let until = now() + COOLDOWN.max(ra);
                for ep in &eps {
                    cool.insert(ep.to_string(), until);
                }
            }
            Err(e) => last = Some(e),
        }
        if attempt < RETRIES {
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    // dự phòng
    let lqs = format!("client=dict-chrome-ex&sl={}&tl={}&q={}", escape(sl), escape(tl), escape(text));
    match run_lite(&format!("{}?{}", LITE_ENDPOINT, lqs), sl) {
        Ok(r) => return Ok(r),
        Err(e) => {
            if last.is_none() {
                last = Some(e);
            }
        }
    }
    if let Some(TrError::RateLimited(_)) = last {
        return other("Google đang giới hạn tần suất dịch. Đợi vài giây rồi bấm Thử lại.");
    }
    match last {
        Some(TrError::Network(m)) if !m.is_empty() => Err(TrError::Network(m)),
        Some(TrError::Other(m)) if !m.is_empty() => Err(TrError::Other(m)),
        Some(e) => Err(e),
        None => Err(TrError::Network("không kết nối được".into())),
    }
}

// ---------------------------------------------------------------- chuẩn hóa văn bản trước khi dịch

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}')
}

fn is_cjk(c: char) -> bool {
    let u = c as u32;
    (0x2E80..=0x9FFF).contains(&u) && !(0x3130..=0x318F).contains(&u) // bộ thủ, CJK, kana, ký hiệu CJK (trừ jamo Hàn)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFF00..=0xFFEF).contains(&u) // toàn góc
        || c == '，'
        || c == '。'
}

fn is_hangul_syllable(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// Gộp các dấu cách/tab/NBSP/khoảng trắng CJK liền nhau thành một dấu cách.
fn collapse_spaces(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_run = false;
    for c in raw.chars() {
        if matches!(c, ' ' | '\t' | '\u{a0}' | '\u{3000}') {
            if !in_run {
                out.push(' ');
                in_run = true;
            }
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// Dòng mở đầu bằng gạch đầu dòng hoặc số thứ tự: giữ nguyên chỗ xuống dòng.
fn list_start(l: &[char]) -> bool {
    if l.len() >= 2 && "-*•·▪●○◦‣–—".contains(l[0]) && l[1].is_whitespace() {
        return true;
    }
    let i = if l.first() == Some(&'(') { 1 } else { 0 };
    // \(?\d{1,3}[.)]\s
    let mut j = i;
    while j < l.len() && l[j].is_ascii_digit() {
        j += 1;
    }
    let d = j - i;
    if (1..=3).contains(&d) && j + 1 < l.len() && (l[j] == '.' || l[j] == ')') && l[j + 1].is_whitespace() {
        return true;
    }
    // \(?[a-zA-Z][.)]\s
    i + 2 < l.len()
        && l[i].is_ascii_alphabetic()
        && (l[i + 1] == '.' || l[i + 1] == ')')
        && l[i + 2].is_whitespace()
}

/// "밝히고,자동차" -> "밝히고, 자동차" (thiếu dấu cách sau dấu câu giữa hai chữ Hàn).
fn fix_hangul_punct(sv: &str) -> String {
    let cs: Vec<char> = sv.chars().collect();
    let mut out = String::with_capacity(sv.len() + 4);
    for (i, &c) in cs.iter().enumerate() {
        out.push(c);
        if ",.;!?".contains(c)
            && i > 0
            && is_hangul_syllable(cs[i - 1])
            && i + 1 < cs.len()
            && is_hangul_syllable(cs[i + 1])
        {
            out.push(' ');
        }
    }
    out
}

fn join_lines(para: &str) -> String {
    let mut sb: Vec<char> = Vec::new();
    for raw in para.split('\n') {
        let line = collapse_spaces(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let lc: Vec<char> = line.chars().collect();
        if sb.is_empty() {
            sb.extend(lc);
            continue;
        }
        let prev = *sb.last().unwrap();
        let next = lc[0];
        if list_start(&lc) {
            sb.push('\n'); // mục danh sách mới
        } else if prev == '-' && sb.len() > 1 && sb[sb.len() - 2].is_alphabetic() && next.is_lowercase() {
            sb.pop(); // "exam-\nple" -> "example"
        } else if is_cjk(prev) || is_cjk(next) {
            // Trung/Nhật: không cần dấu cách
        } else {
            sb.push(' '); // Hàn, Latin, Nga...: dòng ngắt = dấu cách
        }
        sb.extend(lc);
    }
    fix_hangul_punct(&sb.iter().collect::<String>())
}

/// Tách đoạn tại "xuống dòng + khoảng trắng + xuống dòng + khoảng trắng".
fn split_paragraphs(t: &str) -> Vec<String> {
    let cs: Vec<char> = t.chars().collect();
    let mut paras = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\n' {
            let mut j = i + 1;
            while j < cs.len() && (cs[j] == ' ' || cs[j] == '\t') {
                j += 1;
            }
            if j < cs.len() && cs[j] == '\n' {
                j += 1;
                while j < cs.len() && cs[j].is_whitespace() {
                    j += 1;
                }
                paras.push(std::mem::take(&mut cur));
                i = j;
                continue;
            }
        }
        cur.push(cs[i]);
        i += 1;
    }
    paras.push(cur);
    paras
}

/// Văn bản bôi đen từ PDF/web thường bị xuống dòng cứng giữa câu. Google dịch từng dòng riêng nên
/// câu bị cắt đôi, mất ý. Nối các dòng bị ngắt lại, giữ nguyên đoạn văn và danh sách.
pub fn prepare(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let t: String = text
        .replace("\r\n", "\n")
        .chars()
        .map(|c| if matches!(c, '\r' | '\u{0b}' | '\u{0c}') { '\n' } else { c })
        .filter(|c| !is_invisible(*c))
        .collect();
    split_paragraphs(&t)
        .iter()
        .map(|p| join_lines(p))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

// ---------------------------------------------------------------- chia khúc theo hệ chữ

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Script {
    None,
    Latin,
    Han,
    Japanese,
    Hangul,
    Cyrillic,
    Other,
}

/// Hệ chữ chiếm nhiều nhất trong đoạn. None nếu không có chữ cái nào.
fn dominant_script(sv: &[char]) -> Script {
    let (mut lat, mut han, mut kana, mut hang, mut cyr, mut oth) = (0, 0, 0, 0, 0, 0);
    for &c in sv {
        if !c.is_alphabetic() {
            continue;
        }
        let u = c as u32;
        if u < 0x250 || (0x1E00..=0x1EFF).contains(&u) {
            lat += 1; // Latin (kể cả chữ Việt có dấu)
        } else if (0x3040..=0x30FF).contains(&u) || (0x31F0..=0x31FF).contains(&u) {
            kana += 1;
        } else if (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u) || (0x3130..=0x318F).contains(&u) {
            hang += 1;
        } else if (0x400..=0x52F).contains(&u) {
            cyr += 1;
        } else if (0x3400..=0x9FFF).contains(&u) || (0xF900..=0xFAFF).contains(&u) {
            han += 1;
        } else {
            oth += 1;
        }
    }
    // có kana thì chữ Hán trong đoạn đó là của tiếng Nhật
    let ja = if kana > 0 { han + kana } else { 0 };
    let zh = if kana > 0 { 0 } else { han };
    let mut best = Script::None;
    let mut max = 0;
    for (sc, n) in [
        (Script::Latin, lat),
        (Script::Han, zh),
        (Script::Japanese, ja),
        (Script::Hangul, hang),
        (Script::Cyrillic, cyr),
        (Script::Other, oth),
    ] {
        if n > max {
            max = n;
            best = sc;
        }
    }
    best
}

/// Chỗ cắt một câu quá dài: ưu tiên sau dấu cách/dấu phẩy.
fn cut_point(piece: &[char]) -> usize {
    let mut i = CHUNK;
    while i > CHUNK / 2 {
        let c = piece[i - 1];
        if c.is_whitespace() || matches!(c, ',' | ';' | '，' | '、' | '；') {
            return i;
        }
        i -= 1;
    }
    CHUNK
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '\n')
}

/// Tách sau mỗi dấu kết câu (kể cả xuống dòng): mỗi đơn vị kết thúc bằng dấu đó.
fn sentence_units(text: &str) -> Vec<Vec<char>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for c in text.chars() {
        cur.push(c);
        if is_sentence_end(c) {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Cắt thành các khúc <= CHUNK ký tự. Ghép lại các khúc sẽ ra đúng nguyên văn.
/// Không bao giờ gộp hai câu khác hệ chữ (Trung, Hàn, Nhật, Nga, Latin...) vào cùng một khúc, vì Google
/// chỉ đoán được MỘT ngôn ngữ cho mỗi lần gọi: gộp lại thì câu ngôn ngữ kia bị bỏ nguyên hoặc dịch bậy.
pub fn split(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur: Vec<char> = Vec::new();
    let mut neutral: Vec<char> = Vec::new(); // số thứ tự, xuống dòng...: đi theo câu kế tiếp
    let mut cur_script = Script::None;

    fn flush(parts: &mut Vec<String>, cur: &mut Vec<char>, sc: &mut Script) {
        if !cur.is_empty() {
            parts.push(cur.iter().collect());
        }
        cur.clear();
        *sc = Script::None;
    }

    for unit in sentence_units(text) {
        let sc = dominant_script(&unit);
        if sc == Script::None {
            neutral.extend(unit);
            continue;
        }
        let mut piece: Vec<char> = std::mem::take(&mut neutral);
        piece.extend(unit);
        if !cur.is_empty() && (sc != cur_script || cur.len() + piece.len() > CHUNK) {
            flush(&mut parts, &mut cur, &mut cur_script);
        }
        while piece.len() > CHUNK {
            // câu quá dài không có dấu chấm
            let cut = cut_point(&piece);
            parts.push(piece[..cut].iter().collect());
            piece.drain(..cut);
        }
        cur.extend(piece);
        cur_script = sc;
    }
    if !neutral.is_empty() {
        if cur.len() + neutral.len() > CHUNK {
            flush(&mut parts, &mut cur, &mut cur_script);
        }
        cur.extend(neutral);
    }
    flush(&mut parts, &mut cur, &mut cur_script);
    parts
}

/// Ghép bản dịch các khúc lại. Google hay cắt mất khoảng trắng/xuống dòng ở hai đầu: lấy lại từ khúc gốc.
fn join_parts(sources: &[String], res: &[&TranslationResult]) -> String {
    let mut sb = String::new();
    for (i, r) in res.iter().enumerate() {
        let src = &sources[i];
        let core = r.translation.trim();
        let lead = &src[..src.len() - src.trim_start().len()];
        let trail = &src[src.trim_end().len()..];
        if let (Some(last), Some(first)) = (sb.chars().last(), core.chars().next()) {
            if lead.is_empty() && !last.is_whitespace() && !is_cjk(last) && !is_cjk(first) {
                sb.push(' '); // câu Trung liền câu Việt: cần dấu cách
            }
        }
        sb.push_str(lead);
        sb.push_str(core);
        sb.push_str(trail);
    }
    sb
}

// ---------------------------------------------------------------- điều phối dịch

struct Semaphore {
    n: Mutex<usize>,
    cv: Condvar,
}
/// Giữ một suất chạy; tự trả lại khi hết phạm vi (kể cả khi luồng bị panic).
struct Permit<'a>(&'a Semaphore);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.n.lock().unwrap() += 1;
        self.0.cv.notify_one();
    }
}
impl Semaphore {
    fn new(n: usize) -> Self {
        Self { n: Mutex::new(n), cv: Condvar::new() }
    }
    fn acquire(&self) -> Permit<'_> {
        let mut g = self.n.lock().unwrap();
        while *g == 0 {
            g = self.cv.wait(g).unwrap();
        }
        *g -= 1;
        Permit(self)
    }
}
static CHUNK_GATE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(CHUNK_PARALLEL));

/// Chạy `f` trên từng phần tử bằng tối đa `CHUNK_PARALLEL` luồng (một luồng là chính luồng đang gọi), mỗi luồng lấy
/// phần tử kế tiếp cho tới khi hết, thay vì mở một luồng cho mỗi phần tử rồi bắt chờ. `CHUNK_GATE` vẫn giới hạn số
/// việc đang chạy cùng lúc của cả app, kể cả khi có nhiều lần dịch song song. Kết quả theo đúng thứ tự;
/// phần tử nào mà luồng của nó bị panic thì là None.
fn par_map<T: Send>(items: &[&str], f: impl Fn(&str) -> T + Sync) -> Vec<Option<T>> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done: Vec<(usize, T)> = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(&p) = items.get(i) else { break };
            let _permit = CHUNK_GATE.acquire();
            done.push((i, f(p)));
        }
        done
    };
    let mut slots: Vec<Option<T>> = (0..items.len()).map(|_| None).collect();
    std::thread::scope(|sc| {
        let helpers: Vec<_> = (1..items.len().min(CHUNK_PARALLEL)).map(|_| sc.spawn(work)).collect();
        for (i, r) in work() {
            slots[i] = Some(r);
        }
        for h in helpers {
            if let Ok(done) = h.join() {
                for (i, r) in done {
                    slots[i] = Some(r);
                }
            }
        }
    });
    slots
}

/// Dịch các khúc song song (xem `par_map`). Kết quả theo đúng thứ tự khúc.
fn gt_chunks(uniq: &[&str], sl: &str, tl: &str) -> Vec<Res<TranslationResult>> {
    // luồng phụ bị panic thì khúc của nó còn trống: báo lỗi thay vì trả bản dịch thiếu
    par_map(uniq, |p| gt_one(p, sl, tl))
        .into_iter()
        .map(|r| r.unwrap_or_else(|| other("lỗi nội bộ khi dịch nhiều khúc")))
        .collect()
}

// ---------------------------------------------------------------- câu lẫn hai thứ tiếng

/// Âm tiết tiếng Việt viết không dấu (chỉ a-z) có hợp lệ không? "xung", "quanh", "nhanh" thì có;
/// "tired", "pressure", "journey", "forward" thì không thể là âm tiết Việt.
fn is_vn_syllable(w: &str) -> bool {
    const ONSETS: [&str; 26] = [
        "ngh", "ng", "nh", "ph", "th", "tr", "ch", "gh", "gi", "kh", "qu",
        "b", "c", "d", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "x",
    ];
    const CODAS: [&str; 9] = ["", "c", "ch", "m", "n", "ng", "nh", "p", "t"];
    let is_vowel = |c: u8| b"aeiouy".contains(&c);
    // thử từng phụ âm đầu có thể (kể cả không có): "gin" là g+in chứ không phải gi+n
    ONSETS.iter().copied().chain(std::iter::once("")).any(|on| {
        let Some(rest) = w.strip_prefix(on) else { return false };
        let nv = rest.bytes().take_while(|&c| is_vowel(c)).count();
        (1..=3).contains(&nv) && CODAS.contains(&&rest[nv..])
    })
}

/// Các "từ" của câu (bỏ dấu câu, bỏ dấu nháy ở hai đầu, bỏ từ có số), kèm cờ "từ chữ cái đầu tiên của câu"
/// (từ này được viết hoa mà vẫn là từ thường, khác với tên riêng ở giữa câu).
fn words(text: &str) -> Vec<(&str, bool)> {
    let mut first = true;
    let mut out = Vec::new();
    for tok in text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}')) {
        let tok = tok.trim_matches(|c| c == '\'' || c == '\u{2019}');
        if !tok.chars().any(|c| c.is_alphabetic()) || tok.chars().any(|c| c.is_numeric()) {
            continue;
        }
        out.push((tok, std::mem::replace(&mut first, false)));
    }
    out
}

/// Câu tiếng Việt có chèn từ ngoại ngữ (Anh, Hán, Hàn, Nga...) không?
/// Chữ không phải Latin, từ có dấu nháy giữa chữ (it's) và từ viết thường không thể là âm tiết Việt (tired, enjoy) là có.
/// Tên riêng/thương hiệu (Paris, iPhone, ChatGPT) và từ có dấu Việt thì bỏ qua.
pub fn has_foreign_words(text: &str) -> bool {
    words(text).into_iter().any(|(tok, is_first)| {
        let letters: Vec<char> = tok.chars().filter(|c| c.is_alphabetic()).collect();
        if letters.iter().any(|&c| (c as u32) >= 0x250 && !(0x1E00..=0x1EFF).contains(&(c as u32))) {
            return true; // Hán, Hàn, Nga...: chắc chắn không phải tiếng Việt
        }
        if letters.iter().any(|c| !c.is_ascii()) {
            return false; // có dấu: coi là từ Việt
        }
        if letters[1..].iter().any(|c| c.is_uppercase()) || (letters[0].is_uppercase() && !is_first) {
            return false; // iPhone, USB, Paris, Facebook
        }
        if tok.contains('\'') || tok.contains('\u{2019}') {
            return true; // it's, don't
        }
        letters.len() >= 2 && !is_vn_syllable(&tok.to_ascii_lowercase())
    })
}

/// Câu (chủ yếu tiếng Anh...) có chèn từ tiếng Việt không? Dựa vào chữ riêng của tiếng Việt (ă đ ơ ư, chữ mang dấu
/// thanh như ả ạ ấ ề). Tên riêng viết hoa ở giữa câu (Nguyễn Văn A) thì bỏ qua.
pub fn has_vietnamese_words(text: &str) -> bool {
    let own = |c: char| "ăđơưĩũĂĐƠƯĨŨ".contains(c) || (0x1EA0..=0x1EF9).contains(&(c as u32));
    words(text).into_iter().any(|(tok, is_first)| {
        tok.chars().any(own) && (is_first || !tok.chars().next().is_some_and(char::is_uppercase))
    })
}

/// Theo ngôn ngữ đích: (hàm nhận ra câu lẫn thứ tiếng khác, ngôn ngữ trung gian). Hiện có cho Việt và Anh.
fn mixed_plan(tl: &str) -> Option<(fn(&str) -> bool, &'static str)> {
    match langs::base(tl).as_str() {
        "vi" => Some((has_foreign_words, "en")),
        "en" => Some((has_vietnamese_words, "vi")),
        _ => None,
    }
}

/// Một đoạn nguyên văn đã cắt trong khúc: `Some(i)` là đoạn lẫn ngôn ngữ thứ i cần dịch lại, `None` là giữ nguyên.
type Seg = (String, Option<usize>);

fn flush_run(cur: &mut String, out: &mut Vec<Seg>, runs: &mut Vec<String>) {
    if !cur.is_empty() {
        out.push((std::mem::take(cur), Some(runs.len())));
        runs.push(out.last().unwrap().0.trim().to_string());
    }
}

/// Khúc đã được Google báo là CÙNG ngôn ngữ với đích (nguồn = đích) nhưng có câu lẫn thứ tiếng khác: Google chỉ đoán
/// MỘT ngôn ngữ nguồn cho cả khúc nên trả nguyên văn, mấy từ lạ xen vào vẫn y như cũ. Xử lý:
/// - Các câu lẫn liền nhau được gom thành một đoạn (tối đa CHUNK ký tự): ít lượt gọi hơn, câu chữ liền mạch hơn.
/// - Mỗi đoạn dịch sang ngôn ngữ trung gian (ép nguồn = đích, khỏi bị đoán nhầm ở câu ngắn) rồi dịch ngược về đích.
///   Hai bước chạy liền trong một luồng, các đoạn chạy song song.
/// - Câu thuần một thứ tiếng giữ nguyên văn; đoạn nào lỗi thì giữ nguyên đoạn đó chứ không làm hỏng cả bản dịch.
fn fix_mixed(parts: &[String], res: &mut [TranslationResult], tl: &str) {
    let Some((is_mixed, mid)) = mixed_plan(tl) else { return };
    let mut segs: Vec<Option<Vec<Seg>>> = vec![None; parts.len()];
    let mut runs: Vec<String> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if !langs::same(&res[i].detected, tl) {
            continue;
        }
        let (mut out, mut cur, n0) = (Vec::new(), String::new(), runs.len());
        for u in sentence_units(p) {
            let u: String = u.into_iter().collect();
            if is_mixed(&u) {
                if !cur.is_empty() && cur.chars().count() + u.chars().count() > CHUNK {
                    flush_run(&mut cur, &mut out, &mut runs);
                }
                cur.push_str(&u);
            } else {
                flush_run(&mut cur, &mut out, &mut runs);
                out.push((u, None));
            }
        }
        flush_run(&mut cur, &mut out, &mut runs);
        if runs.len() > n0 {
            segs[i] = Some(out);
        }
    }
    if runs.is_empty() {
        return;
    }
    let refs: Vec<&str> = runs.iter().map(String::as_str).collect();
    let fixed: Vec<Option<String>> = par_map(&refs, |t| {
        let m = gt_raw(t, tl, mid, false).ok()?.translation;
        let m = m.trim();
        if m.is_empty() {
            return None;
        }
        let r = gt_raw(m, mid, tl, false).ok()?.translation;
        Some(r.trim().to_string()).filter(|t| !t.is_empty())
    })
    .into_iter()
    .map(Option::flatten)
    .collect();

    for (i, segs) in segs.into_iter().enumerate() {
        let Some(segs) = segs else { continue };
        let tr: Vec<TranslationResult> = segs
            .iter()
            .map(|(src, run)| {
                let t = run.and_then(|k| fixed[k].clone()).unwrap_or_else(|| src.clone());
                TranslationResult { translation: t, ..Default::default() }
            })
            .collect();
        let srcs: Vec<String> = segs.into_iter().map(|(src, _)| src).collect();
        let refs: Vec<&TranslationResult> = tr.iter().collect();
        res[i].translation = join_parts(&srcs, &refs);
    }
}

fn gt_uncached(text: &str, sl: &str, tl: &str, fix: bool) -> Res<TranslationResult> {
    let parts = split(text); // cả đoạn ngắn cũng phải tách nếu lẫn nhiều hệ chữ
    if parts.len() <= 1 {
        let mut one = [gt_one(text, sl, tl)?];
        if fix {
            fix_mixed(&[text.to_string()], &mut one, tl);
        }
        let [r] = one;
        return Ok(r);
    }
    // khúc giống hệt nhau chỉ gọi mạng một lần: `slot[i]` là vị trí của khúc i trong danh sách khúc duy nhất
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut uniq: Vec<&str> = Vec::new();
    let slot: Vec<usize> = parts
        .iter()
        .map(|p| {
            *index.entry(p.as_str()).or_insert_with(|| {
                uniq.push(p);
                uniq.len() - 1
            })
        })
        .collect();
    let results = gt_chunks(&uniq, sl, tl);
    let mut owned: Vec<TranslationResult> = Vec::with_capacity(parts.len());
    for &i in &slot {
        match &results[i] {
            Ok(r) => owned.push(r.clone()),
            Err(e) => return Err(e.clone()),
        }
    }
    if fix {
        fix_mixed(&parts, &mut owned, tl);
    }
    let res: Vec<&TranslationResult> = owned.iter().collect();
    // ngôn ngữ nhận diện = của khúc dài nhất (bằng nhau thì lấy khúc đứng trước), không mặc định lấy khúc đầu
    let (mut big, mut big_n) = (0, parts[0].chars().count());
    for (i, p) in parts.iter().enumerate().skip(1) {
        let n = p.chars().count();
        if n > big_n {
            (big, big_n) = (i, n);
        }
    }
    Ok(TranslationResult {
        translation: join_parts(&parts, &res),
        detected: res[big].detected.clone(),
        ..Default::default()
    })
}

/// `fix` = sửa các câu lẫn hai thứ tiếng (xem `fix_mixed`). Kết quả có/không sửa lưu đệm riêng.
fn gt(text: &str, sl: &str, tl: &str, fix: bool) -> Res<TranslationResult> {
    if text.len() > CACHE_TEXT_MAX {
        return gt_uncached(text, sl, tl, fix);
    }
    // khoá dựng một lần, đúng dung lượng (không qua `format!`), dùng cho cả tra lẫn lưu
    let mut key = String::with_capacity(sl.len() + tl.len() + text.len() + 2);
    key.push_str(sl);
    key.push('\u{1}');
    key.push_str(tl);
    key.push(if fix { '\u{2}' } else { '\u{1}' });
    key.push_str(text);
    {
        let mut c = CACHE.lock().unwrap();
        let stamp = c.next_stamp();
        if let Some(e) = c.map.get_mut(&key) {
            e.1 = stamp; // vừa dùng lại: đẩy về cuối hàng đợi bị loại
            return Ok(e.0.clone());
        }
    }
    let r = gt_uncached(text, sl, tl, fix)?;
    let mut c = CACHE.lock().unwrap();
    let stamp = c.next_stamp();
    if c.map.len() >= CACHE_MAX && !c.map.contains_key(&key) {
        if let Some(oldest) = c.map.values().map(|e| e.1).min() {
            c.map.retain(|_, e| e.1 != oldest); // nhãn không trùng nhau nên chỉ bỏ đúng một mục
        }
    }
    c.map.insert(key, (r.clone(), stamp));
    Ok(r)
}

/// Đoán nhanh bằng chữ cái. Some(true/false), hoặc None nếu không chắc.
pub fn guess_native(text: &str, native: &str) -> Option<bool> {
    if langs::base(native) != "vi" {
        return None;
    }
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    let n = letters.iter().filter(|c| VI_CHARS.contains(**c)).count();
    if n >= 3 || (n >= 1 && (n as f64) / (letters.len() as f64) > 0.04) {
        return Some(true); // có dấu riêng của tiếng Việt: khỏi gọi lần dò
    }
    if n == 0 && letters.len() > 25 && letters.iter().all(|c| (*c as u32) < 128) {
        return Some(false);
    }
    None
}

/// Dịch `text`. `manual` = Some((nguồn, đích)) khi người dùng tự chọn ngôn ngữ.
/// Kết quả có `tl` là ngôn ngữ đích thực tế đã dịch sang.
pub fn translate(text: &str, native: &str, foreign: &str, smart: bool, manual: Option<(&str, &str)>) -> Res<TranslationResult> {
    let prepared = prepare(text);
    let text: &str = if prepared.is_empty() { text } else { &prepared };
    if let Some((src, tgt)) = manual {
        let mut r = gt(text, src, tgt, true)?;
        r.tl = tgt.to_string();
        return Ok(r);
    }
    let can_flip = smart && !langs::same(foreign, native);
    let guess = if can_flip { guess_native(text, native) } else { None };
    let first = if guess == Some(true) { foreign } else { native }; // đoán đúng thì chỉ cần 1 lần gọi
    // Có thể đảo chiều thì lần dò đầu khỏi sửa câu lẫn: nguồn trùng đích là bị dịch lại sang chiều kia ngay
    let mut r = gt(text, "auto", first, !can_flip)?;
    r.tl = first.to_string();
    if can_flip {
        let is_native = langs::same(&r.detected, native);
        if is_native && first != foreign {
            r = gt(text, "auto", foreign, true)?;
            r.tl = foreign.to_string();
        } else if !is_native && first == foreign && guess == Some(true) {
            r = gt(text, "auto", native, true)?;
            r.tl = native.to_string();
        }
    }
    Ok(r)
}

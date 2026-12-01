//! Cài đặt và ghi chú, lưu trong %APPDATA%\SngTrans (cùng định dạng settings.json/vocab.json
//! với bản Python và bản C# cũ nên giữ được dữ liệu).

use serde::de::{Deserialize, Deserializer, SeqAccess, Visitor};
use serde::Serializer as _;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_HOTKEY: &str = "<alt>+1";
pub const DEFAULT_TOGGLE_HOTKEY: &str = "<alt>+2";
/// Giao diện thẻ mặc định khi chưa chọn: 2 = tím (0 tối, 1 sáng, 3 xanh đêm).
pub const DEFAULT_CARD_THEME: u8 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsData {
    pub native: String,
    pub foreign: String,
    pub smart: bool,
    pub auto: bool,
    pub ibeam_only: bool,
    pub hotkey: String,
    pub toggle_hotkey: String,
    pub ver: i64,
    pub first_run: bool,
    pub blocked_apps: Vec<String>,
    /// Phiên bản đã hiện màn hướng dẫn. Khác phiên bản hiện tại thì hiện lại đúng một lần.
    pub seen_guide: String,
    /// Giao diện thẻ dịch: 0 tối, 1 sáng, 2 tím, 3 xanh đêm (mặc định là 2 = tím, xem `DEFAULT_CARD_THEME`).
    pub card_theme: u8,
    /// Ngôn ngữ giao diện của app: "vi" (mặc định) hoặc "en" (xem `i18n`). Khác với `native`/`foreign` là ngôn ngữ dịch.
    pub ui_lang: String,
}

impl Default for SettingsData {
    fn default() -> Self {
        Self {
            native: "vi".into(),
            foreign: "en".into(),
            smart: true,
            auto: true,
            ibeam_only: false,
            hotkey: DEFAULT_HOTKEY.into(),
            toggle_hotkey: DEFAULT_TOGGLE_HOTKEY.into(),
            ver: 3,
            first_run: true,
            blocked_apps: Vec::new(),
            seen_guide: String::new(),
            card_theme: DEFAULT_CARD_THEME,
            ui_lang: crate::i18n::DEFAULT.into(),
        }
    }
}

fn get_str(m: &Map<String, Value>, k: &str, def: &str) -> String {
    m.get(k).and_then(|v| v.as_str()).unwrap_or(def).to_string()
}
fn get_bool(m: &Map<String, Value>, k: &str, def: bool) -> bool {
    m.get(k).and_then(|v| v.as_bool()).unwrap_or(def)
}

impl SettingsData {
    /// Đọc từ JSON, chịu được thiếu khoá / giá trị null. Trả về (dữ liệu, cần ghi lại ngay).
    pub fn from_json(text: &str) -> Option<(SettingsData, bool)> {
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let m = v.as_object()?;
        let d = SettingsData::default();
        let mut s = SettingsData {
            native: get_str(m, "native", &d.native),
            foreign: get_str(m, "foreign", &d.foreign),
            smart: get_bool(m, "smart", d.smart),
            auto: get_bool(m, "auto", d.auto),
            ibeam_only: get_bool(m, "ibeam_only", d.ibeam_only),
            hotkey: get_str(m, "hotkey", &d.hotkey),
            toggle_hotkey: get_str(m, "toggle_hotkey", &d.toggle_hotkey),
            ver: m.get("ver").and_then(|v| v.as_i64()).unwrap_or(0),
            first_run: get_bool(m, "first_run", d.first_run),
            blocked_apps: m
                .get("blocked_apps")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            seen_guide: get_str(m, "seen_guide", ""),
            // bản trước chỉ có khoá bool "card_light" (true = sáng)
            card_theme: m
                .get("card_theme")
                .and_then(|v| v.as_u64())
                .map(|v| v.min(3) as u8)
                .unwrap_or(match m.get("card_light").and_then(|v| v.as_bool()) {
                    Some(true) => 1,
                    Some(false) => 0,
                    None => d.card_theme,
                }),
            // thiếu khoá (bản cũ) hoặc giá trị lạ -> "vi", giữ giao diện tiếng Việt như trước
            ui_lang: crate::i18n::normalize(&get_str(m, "ui_lang", &d.ui_lang)),
        };
        if s.ver < 2 {
            s.ibeam_only = false; // bản cũ bật ibeam_only làm nhiều app không dịch được
        }
        let migrate = s.ver < 3;
        if migrate {
            // bản cũ: bỏ mọi phím tắt khách đã lưu, về mặc định
            s.hotkey = DEFAULT_HOTKEY.into();
            s.toggle_hotkey = DEFAULT_TOGGLE_HOTKEY.into();
        }
        s.ver = 3;
        if s.native.trim().is_empty() { s.native = "vi".into(); }
        if s.foreign.trim().is_empty() { s.foreign = "en".into(); }
        if s.hotkey.trim().is_empty() { s.hotkey = DEFAULT_HOTKEY.into(); }
        if s.toggle_hotkey.trim().is_empty() { s.toggle_hotkey = DEFAULT_TOGGLE_HOTKEY.into(); }
        Some((s, migrate))
    }

    pub fn to_json(&self) -> String {
        let v = json!({
            "native": self.native,
            "foreign": self.foreign,
            "smart": self.smart,
            "auto": self.auto,
            "ibeam_only": self.ibeam_only,
            "hotkey": self.hotkey,
            "toggle_hotkey": self.toggle_hotkey,
            "ver": self.ver,
            "first_run": self.first_run,
            "blocked_apps": self.blocked_apps,
            "seen_guide": self.seen_guide,
            "card_theme": self.card_theme,
            "ui_lang": self.ui_lang,
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VocabItem {
    pub text: String,
    pub translation: String,
    pub source: String,
    pub ts: i64,
}

impl VocabItem {
    /// Chịu được thiếu khoá / sai kiểu (khoá chữ không phải chuỗi thì coi là rỗng). Lấy chuỗi ra khỏi `Value`, không chép lại.
    fn from_value(v: Value) -> Option<VocabItem> {
        let Value::Object(mut m) = v else { return None };
        let mut take = |k: &str| match m.remove(k) {
            Some(Value::String(s)) => s,
            _ => String::new(),
        };
        let (text, translation, source) = (take("text"), take("translation"), take("source"));
        Some(VocabItem { text, translation, source, ts: m.get("ts").and_then(|x| x.as_i64()).unwrap_or(0) })
    }
    fn to_value(&self) -> Value {
        json!({ "text": self.text, "translation": self.translation, "source": self.source, "ts": self.ts })
    }
}

/// Danh sách ghi chú đọc thẳng từ JSON từng mục một. Không dựng cây `Value` cho cả file: cây đó nặng gấp mấy lần file,
/// mà mỗi lần mở Cài đặt hay lưu / xoá một ghi chú đều phải đọc lại cả danh sách.
struct VocabList(Vec<VocabItem>);

impl<'de> Deserialize<'de> for VocabList {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Seq;
        impl<'de> Visitor<'de> for Seq {
            type Value = VocabList;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("mảng ghi chú")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<VocabList, A::Error> {
                let mut v = Vec::with_capacity(a.size_hint().unwrap_or(0).min(4096));
                while let Some(el) = a.next_element::<Value>()? {
                    v.extend(VocabItem::from_value(el)); // mục không phải đối tượng thì bỏ qua như trước
                }
                Ok(VocabList(v))
            }
        }
        d.deserialize_seq(Seq)
    }
}

/// Thư mục dữ liệu: %APPDATA%\SngTrans (chuyển từ MiniTranslate nếu còn thư mục rất cũ).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let d = base.join("SngTrans");
    let old = base.join("MiniTranslate");
    if !d.exists() && old.exists() {
        let _ = fs::rename(&old, &d);
    }
    let _ = fs::create_dir_all(&d);
    d
}

/// Đọc nhanh riêng khoá `ui_lang` từ settings.json, để các hộp thoại hiện từ lúc khởi động
/// (báo lỗi, "đang chạy rồi") đã đúng ngôn ngữ trước khi nạp cài đặt đầy đủ. Lỗi/thiếu -> "vi".
pub fn read_ui_lang() -> String {
    fs::read_to_string(data_dir().join("settings.json"))
        .ok()
        .and_then(|t| SettingsData::from_json(&t))
        .map(|(d, _)| d.ui_lang)
        .unwrap_or_else(|| crate::i18n::DEFAULT.into())
}

struct Inner {
    data: SettingsData,
    dirty: bool,
    gen: u64,
}

pub struct Settings {
    folder: PathBuf,
    path: PathBuf,
    vocab_path: PathBuf,
    inner: Mutex<Inner>,
}

fn write_atomic(path: &Path, bytes: &[u8]) {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

impl Settings {
    pub fn new(folder: Option<&Path>) -> Arc<Settings> {
        let folder = folder.map(Path::to_path_buf).unwrap_or_else(data_dir);
        let _ = fs::create_dir_all(&folder);
        let path = folder.join("settings.json");
        let vocab_path = folder.join("vocab.json");
        let mut data = SettingsData::default();
        let mut migrate = false;
        if let Ok(text) = fs::read_to_string(&path) {
            if let Some((d, m)) = SettingsData::from_json(&text) {
                data = d;
                migrate = m;
            }
        }
        let s = Arc::new(Settings {
            folder,
            path,
            vocab_path,
            inner: Mutex::new(Inner { data, dirty: false, gen: 0 }),
        });
        if migrate {
            s.flush_now(); // ghi ngay để lần sau không phải đổi lại
        }
        s
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Bản sao dữ liệu hiện tại.
    pub fn data(&self) -> SettingsData {
        self.inner.lock().unwrap().data.clone()
    }

    /// Đọc một phần dữ liệu dưới khoá mà không sao chép cả `SettingsData` (có cả danh sách app bị chặn).
    fn read<R>(&self, f: impl FnOnce(&SettingsData) -> R) -> R {
        f(&self.inner.lock().unwrap().data)
    }

    pub fn native(&self) -> String { self.read(|d| d.native.clone()) }
    pub fn foreign(&self) -> String { self.read(|d| d.foreign.clone()) }
    pub fn smart(&self) -> bool { self.read(|d| d.smart) }
    pub fn auto(&self) -> bool { self.read(|d| d.auto) }
    pub fn ibeam_only(&self) -> bool { self.read(|d| d.ibeam_only) }
    pub fn hotkey(&self) -> String { self.read(|d| d.hotkey.clone()) }
    pub fn toggle_hotkey(&self) -> String { self.read(|d| d.toggle_hotkey.clone()) }
    pub fn card_theme(&self) -> u8 { self.read(|d| d.card_theme) }
    pub fn ui_lang(&self) -> String { self.read(|d| d.ui_lang.clone()) }
    pub fn first_run(&self) -> bool { self.read(|d| d.first_run) }
    pub fn blocked_apps(&self) -> Vec<String> { self.read(|d| d.blocked_apps.clone()) }

    fn save_locked(&self, g: &mut Inner) {
        g.dirty = false; // ghi toàn bộ nên mọi thay đổi chờ ghi trễ cũng đã được ghi
        write_atomic(&self.path, g.data.to_json().as_bytes());
    }

    fn flush_now(&self) {
        let mut g = self.inner.lock().unwrap();
        self.save_locked(&mut g);
    }

    /// Đổi giá trị và ghi file ngay.
    pub fn update(&self, f: impl FnOnce(&mut SettingsData)) {
        let mut g = self.inner.lock().unwrap();
        f(&mut g.data);
        self.save_locked(&mut g);
    }

    /// Đổi trong bộ nhớ (có hiệu lực tức thì), còn ghi file thì dồn lại sau ~0,4 giây:
    /// bấm dồn 10 lần chỉ ghi đĩa 1 lần.
    pub fn update_deferred(self: &Arc<Self>, f: impl FnOnce(&mut SettingsData)) {
        let gen = {
            let mut g = self.inner.lock().unwrap();
            f(&mut g.data);
            g.dirty = true;
            g.gen += 1;
            g.gen
        };
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let mut g = me.inner.lock().unwrap();
            if g.gen == gen && g.dirty {
                me.save_locked(&mut g);
            }
        });
    }

    /// Ghi ngay các thay đổi còn chờ (gọi trước khi thoát app).
    pub fn flush(&self) {
        let mut g = self.inner.lock().unwrap();
        if g.dirty {
            self.save_locked(&mut g);
        }
    }

    // ----- ghi chú (vocab.json, tương thích bản cũ) -----

    /// Dấu hiệu file ghi chú đã đổi (giờ ghi + dung lượng): so sánh rẻ, khỏi đọc và phân tích JSON.
    pub fn vocab_stamp(&self) -> (u128, u64) {
        match fs::metadata(&self.vocab_path) {
            Ok(m) => {
                let t = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                (t, m.len())
            }
            Err(_) => (0, 0),
        }
    }

    pub fn vocab(&self) -> Vec<VocabItem> {
        let Ok(bytes) = fs::read(&self.vocab_path) else { return Vec::new() };
        let mut body: &[u8] = &bytes;
        while let Some(rest) = body.strip_prefix(b"\xEF\xBB\xBF") {
            body = rest; // bỏ BOM
        }
        serde_json::from_slice::<VocabList>(body).map(|l| l.0).unwrap_or_default()
    }

    fn write_vocab(&self, items: &[VocabItem]) {
        // ghi từng mục thẳng ra bộ đệm (cùng định dạng `to_string_pretty`), không dựng thêm một cây `Value` cho cả danh sách
        let mut out: Vec<u8> = Vec::with_capacity(items.len() * 180 + 8);
        let mut ser = serde_json::Serializer::pretty(&mut out);
        if (&mut ser).collect_seq(items.iter().map(VocabItem::to_value)).is_ok() {
            write_atomic(&self.vocab_path, &out);
        }
    }

    pub fn add_vocab(&self, item: VocabItem) {
        let _g = self.inner.lock().unwrap();
        let mut items = self.vocab();
        items.insert(0, item);
        self.write_vocab(&items);
    }

    pub fn remove_vocab(&self, ts: i64) {
        let _g = self.inner.lock().unwrap();
        let items: Vec<VocabItem> = self.vocab().into_iter().filter(|v| v.ts != ts).collect();
        self.write_vocab(&items);
    }

    pub fn clear_vocab(&self) {
        let _g = self.inner.lock().unwrap();
        self.write_vocab(&[]);
    }

    fn csv(s: &str) -> String {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    }

    /// Xuất CSV (có BOM để Excel đọc đúng tiếng Việt). Trả về đường dẫn đã ghi.
    pub fn export_csv(&self, path: Option<&Path>) -> std::io::Result<PathBuf> {
        let path = path.map(Path::to_path_buf).unwrap_or_else(|| self.folder.join("ghi_chu.csv"));
        let mut out = String::from('\u{feff}');
        for v in self.vocab() {
            out.push_str(&Self::csv(&v.text));
            out.push(',');
            out.push_str(&Self::csv(&v.translation));
            out.push_str("\r\n");
        }
        fs::write(&path, out.as_bytes())?;
        Ok(path)
    }
}

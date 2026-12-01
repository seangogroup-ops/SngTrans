//! Phần thuần của bộ tự cập nhật: so sánh phiên bản, chọn file từ GitHub Releases, kiểm SHA256.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::Path;

pub const DEFAULT_REPO: &str = "seangogroup-ops/SngTrans";
pub const GUIDE_URL: &str = "https://seangogroup-ops.github.io/SngTrans/huong-dan.html";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(pub u32, pub u32, pub u32, pub u32);

impl Version {
    /// "1.2", "1.2.3" hoặc "1.2.3.4" (giống System.Version). Thiếu thì coi là 0.
    pub fn parse(s: &str) -> Option<Version> {
        let parts: Vec<&str> = s.trim().split('.').collect();
        if parts.len() < 2 || parts.len() > 4 {
            return None;
        }
        let mut n = [0u32; 4];
        for (i, p) in parts.iter().enumerate() {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            n[i] = p.parse().ok()?;
        }
        Some(Version(n[0], n[1], n[2], n[3]))
    }

    /// Phiên bản đang chạy (lấy từ Cargo.toml).
    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0, 0))
    }

    /// "2.0.0" (3 thành phần) để hiện và so với `seen_guide`.
    pub fn short(&self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.0, self.1, self.2, self.3).cmp(&(o.0, o.1, o.2, o.3))
    }
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: Version,
    pub tag: String,
    pub notes: String,
    pub page_url: String,
    pub asset_url: Option<String>,
    pub hash_url: Option<String>,
}

/// "chủ/tên-kho" từ chuỗi người dùng nhập (chấp nhận cả link GitHub đầy đủ).
pub fn parse_repo(raw: &str) -> Option<String> {
    let mut raw = raw.trim();
    for pre in ["https://github.com/", "http://github.com/", "github.com/"] {
        if raw.len() >= pre.len() && raw[..pre.len()].eq_ignore_ascii_case(pre) {
            raw = &raw[pre.len()..];
            break;
        }
    }
    let mut raw = raw.trim_end_matches('/');
    if raw.len() >= 4 && raw[raw.len() - 4..].eq_ignore_ascii_case(".git") {
        raw = &raw[..raw.len() - 4];
    }
    let parts: Vec<&str> = raw.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 { Some(format!("{}/{}", parts[0], parts[1])) } else { None }
}

/// Đọc kho cập nhật: file update-repo.txt (ưu tiên) hoặc DEFAULT_REPO.
pub fn repo() -> Option<String> {
    let mut raw = DEFAULT_REPO.to_string();
    let f = crate::settings::data_dir().join("update-repo.txt");
    if let Ok(t) = std::fs::read_to_string(f) {
        let t = t.trim();
        if !t.is_empty() {
            raw = t.to_string();
        }
    }
    parse_repo(&raw)
}

/// Phân tích JSON `releases/latest`. Trả về thông tin nếu có bản mới hơn `current`.
/// Bản Rust chỉ có một loại exe nên chọn file `.exe` không có chữ "nhe" (đồng thời vẫn
/// chấp nhận file có chữ "nhe" nếu đó là file .exe duy nhất).
pub fn parse_release(json: &str, repo: &str, current: Version) -> Option<UpdateInfo> {
    let root: Value = serde_json::from_str(json).ok()?;
    let tag = root.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let ver = Version::parse(tag.trim_start_matches(['v', 'V']))?;
    if ver <= current {
        return None;
    }
    let notes = root.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let page = root
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{}/releases", repo));

    let mut files: Vec<(String, String)> = Vec::new();
    if let Some(assets) = root.get("assets").and_then(|v| v.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let url = a.get("browser_download_url").and_then(|v| v.as_str());
            if let (false, Some(u)) = (name.is_empty(), url) {
                files.push((name.to_string(), u.to_string()));
            }
        }
    }
    let is_exe = |n: &str| n.to_lowercase().ends_with(".exe");
    let pick = files
        .iter()
        .find(|(n, _)| is_exe(n) && !n.to_lowercase().contains("nhe"))
        .or_else(|| files.iter().find(|(n, _)| is_exe(n)))
        .cloned();
    let (asset, hash) = match &pick {
        Some((name, url)) => {
            let want = format!("{}.sha256", name).to_lowercase();
            let h = files.iter().find(|(n, _)| n.to_lowercase() == want).map(|(_, u)| u.clone());
            (Some(url.clone()), h)
        }
        None => (None, None),
    };
    Some(UpdateInfo { version: ver, tag, notes, page_url: page, asset_url: asset, hash_url: hash })
}

/// Mã SHA256 (64 ký tự hex) trong nội dung file .sha256. Chấp nhận "mã  tên-file", "mã *tên-file"
/// hoặc chỉ "mã". Trả về chữ thường, hoặc None nếu sai định dạng.
pub fn parse_sha256(text: Option<&str>) -> Option<String> {
    let text = text?;
    let t = text.trim_matches(|c| c == '\u{feff}' || c == ' ' || c == '\t' || c == '\r' || c == '\n');
    if t.is_empty() {
        return None;
    }
    let line = t.split('\n').find(|l| !l.trim().is_empty())?.trim();
    let tok = line.split([' ', '\t', '*']).find(|s| !s.is_empty())?;
    let h = tok.to_lowercase();
    if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(h)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// SHA256 của một file, chữ thường.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

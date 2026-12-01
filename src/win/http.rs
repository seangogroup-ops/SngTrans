//! Lớp mạng bằng WinHTTP có sẵn trong Windows: dùng luôn TLS, proxy/VPN và chứng chỉ của hệ thống,
//! nên exe không phải mang theo thư viện HTTP/TLS riêng.

use std::ffi::c_void;
use std::sync::{Arc, OnceLock, RwLock};

use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

use super::native::{from_wide, to_wide};
use crate::translate::TrError;

pub const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

/// Giữ một phiên WinHTTP (có sẵn nhóm kết nối dùng lại, HTTP/2 nếu hệ điều hành hỗ trợ).
struct Session(*mut c_void);
unsafe impl Send for Session {}
unsafe impl Sync for Session {}
impl Drop for Session {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

static SESSION: OnceLock<RwLock<Option<Arc<Session>>>> = OnceLock::new();
static IE_PROXY: OnceLock<Option<String>> = OnceLock::new();

fn new_session() -> Arc<Session> {
    let ua = to_wide(UA);
    unsafe {
        // Cách tự nhận proxy của Windows 8.1+; máy cũ hơn thì dùng cấu hình mặc định.
        let mut h = WinHttpOpen(
            PCWSTR(ua.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0,
        );
        if h.is_null() {
            h = WinHttpOpen(PCWSTR(ua.as_ptr()), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        }
        if !h.is_null() {
            let _ = WinHttpSetTimeouts(h, 10_000, 10_000, 15_000, 15_000);
            let http2: u32 = WINHTTP_PROTOCOL_FLAG_HTTP2;
            let _ = WinHttpSetOption(Some(h as *const c_void), WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, Some(&http2.to_le_bytes()));
            let dec: u32 = 3; // gzip | deflate
            let _ = WinHttpSetOption(Some(h as *const c_void), WINHTTP_OPTION_DECOMPRESSION, Some(&dec.to_le_bytes()));
        }
        Arc::new(Session(h))
    }
}

fn session() -> Arc<Session> {
    let lock = SESSION.get_or_init(|| RwLock::new(None));
    if let Some(s) = lock.read().unwrap().as_ref() {
        return s.clone();
    }
    let mut g = lock.write().unwrap();
    if g.is_none() {
        *g = Some(new_session());
    }
    g.as_ref().unwrap().clone()
}

/// Bỏ phiên cũ (kết nối đã chết sau khi đổi mạng/VPN...). Yêu cầu đang chạy vẫn giữ phiên cũ tới khi xong.
pub fn reset() {
    if let Some(lock) = SESSION.get() {
        *lock.write().unwrap() = None;
    }
}

/// Proxy tĩnh trong cài đặt Internet của người dùng (nếu có), dạng "host:port".
fn ie_static_proxy() -> Option<String> {
    IE_PROXY
        .get_or_init(|| unsafe {
            let mut cfg = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
            if WinHttpGetIEProxyConfigForCurrentUser(&mut cfg).is_err() {
                return None;
            }
            let p = if cfg.lpszProxy.is_null() { None } else { Some(cfg.lpszProxy.to_string().unwrap_or_default()) };
            p.filter(|s| !s.trim().is_empty()).map(|s| {
                // "http=host:port;https=host:port" -> lấy mục https, rồi mục đầu tiên
                let pick = s
                    .split([';', ' '])
                    .find_map(|e| e.strip_prefix("https=").map(str::to_string))
                    .unwrap_or_else(|| s.split([';', ' ']).next().unwrap_or("").to_string());
                pick.rsplit('=').next().unwrap_or("").to_string()
            })
        })
        .clone()
}

pub struct Opts {
    pub method: &'static str,
    /// Mỗi dòng "Tên: giá trị", ngăn cách bằng \r\n.
    pub headers: String,
    pub resolve_ms: i32,
    pub connect_ms: i32,
    pub send_ms: i32,
    pub recv_ms: i32,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { method: "GET", headers: String::new(), resolve_ms: 10_000, connect_ms: 10_000, send_ms: 15_000, recv_ms: 15_000 }
    }
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        let r = url.strip_prefix("http://")?;
        (false, r)
    };
    let (hostport, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
        Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse().unwrap()),
        _ => (hostport.to_string(), if secure { 443 } else { 80 }),
    };
    Some((secure, host, port, path))
}

fn net_err(what: &str) -> TrError {
    let code = windows::core::Error::from_win32().code().0;
    TrError::Network(format!("{} (mã {:#x})", what, code))
}

/// Gửi yêu cầu, đẩy từng đoạn dữ liệu nhận được vào `sink` (trả false để dừng).
/// Trả về (mã HTTP, giá trị Retry-After nếu có). Lỗi kết nối -> TrError::Network.
pub fn request(url: &str, o: &Opts, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<(u32, Option<f64>), TrError> {
    let (secure, host, port, path) = split_url(url).ok_or_else(|| TrError::Other("địa chỉ không hợp lệ".into()))?;
    let sess = session();
    if sess.0.is_null() {
        return Err(net_err("không mở được WinHTTP"));
    }
    unsafe {
        let _ = WinHttpSetTimeouts(sess.0, o.resolve_ms, o.connect_ms, o.send_ms, o.recv_ms);
        let host_w = to_wide(&host);
        let conn = Handle(WinHttpConnect(sess.0, PCWSTR(host_w.as_ptr()), port, 0));
        if conn.0.is_null() {
            return Err(net_err("không kết nối được"));
        }
        let verb = to_wide(o.method);
        let path_w = to_wide(&path);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let req = Handle(WinHttpOpenRequest(
            conn.0, PCWSTR(verb.as_ptr()), PCWSTR(path_w.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags,
        ));
        if req.0.is_null() {
            return Err(net_err("không tạo được yêu cầu"));
        }
        if let Some(px) = ie_static_proxy() {
            let pw = to_wide(&px);
            let info = WINHTTP_PROXY_INFO {
                dwAccessType: WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                lpszProxy: windows::core::PWSTR(pw.as_ptr() as *mut u16),
                lpszProxyBypass: windows::core::PWSTR::null(),
            };
            let bytes = std::slice::from_raw_parts(&info as *const _ as *const u8, std::mem::size_of::<WINHTTP_PROXY_INFO>());
            let _ = WinHttpSetOption(Some(req.0 as *const c_void), WINHTTP_OPTION_PROXY, Some(bytes));
        }
        let hdr: Vec<u16> = o.headers.encode_utf16().collect();
        let hdr_opt = if hdr.is_empty() { None } else { Some(hdr.as_slice()) };
        WinHttpSendRequest(req.0, hdr_opt, None, 0, 0, 0).map_err(|_| net_err("gửi yêu cầu lỗi"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|_| net_err("không nhận được phản hồi"))?;

        let mut status = 0u32;
        let mut len = 4u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        );
        let mut retry_after = None;
        if status == 429 {
            let mut buf = [0u16; 64];
            let mut blen = (buf.len() * 2) as u32;
            if WinHttpQueryHeaders(
                req.0, WINHTTP_QUERY_CUSTOM, w!("Retry-After"), Some(buf.as_mut_ptr() as *mut c_void), &mut blen,
                std::ptr::null_mut(),
            )
            .is_ok()
            {
                retry_after = from_wide(&buf).trim().parse::<f64>().ok();
            }
        }
        if !(200..300).contains(&status) {
            return Ok((status, retry_after));
        }
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|_| net_err("đứt kết nối khi tải"))?;
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut got = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, want, &mut got)
                .map_err(|_| net_err("đứt kết nối khi tải"))?;
            if got == 0 {
                break;
            }
            if !sink(&buf[..got as usize]) {
                break;
            }
        }
        Ok((status, retry_after))
    }
}

/// Trần cho phản hồi nạp vào RAM: bản dịch, một đoạn mp3 đọc to (vài trăm KB) hay thông tin bản cập nhật đều nhỏ hơn nhiều.
const MAX_BODY: usize = 2 * 1024 * 1024;

/// Tải về bộ nhớ. 429 -> RateLimited; mã khác 2xx -> Other("HTTP n").
pub fn get_bytes(url: &str, o: &Opts) -> Result<Vec<u8>, TrError> {
    let mut body: Vec<u8> = Vec::new();
    let (status, ra) = request(url, o, &mut |chunk| {
        if body.len() + chunk.len() > MAX_BODY {
            return false;
        }
        body.extend_from_slice(chunk);
        true
    })?;
    match status {
        200..=299 => Ok(body),
        429 => Err(TrError::RateLimited(ra.unwrap_or(0.0))),
        s => Err(TrError::Other(format!("HTTP {}", s))),
    }
}

/// Lấy dữ liệu cho bộ dịch: kết nối cũ chết (đổi VPN giữa chừng...) thì thử lại một lần với phiên mới.
fn fetch_for_translate(url: &str) -> Result<Vec<u8>, TrError> {
    match get_bytes(url, &Opts::default()) {
        Err(TrError::Network(_)) => {
            reset();
            get_bytes(url, &Opts::default())
        }
        r => r,
    }
}

/// Tải một file lớn (bản cập nhật) xuống đĩa.
pub fn download_file(url: &str, path: &std::path::Path) -> Result<(), TrError> {
    use std::io::Write;
    let mut f = std::fs::File::create(path).map_err(|e| TrError::Other(e.to_string()))?;
    let o = Opts { recv_ms: 120_000, send_ms: 60_000, ..Default::default() };
    let mut werr: Option<std::io::Error> = None;
    let (status, _) = request(url, &o, &mut |chunk| match f.write_all(chunk) {
        Ok(()) => true,
        Err(e) => {
            werr = Some(e);
            false
        }
    })?;
    if let Some(e) = werr {
        return Err(TrError::Other(e.to_string()));
    }
    if !(200..300).contains(&status) {
        return Err(TrError::Other(format!("HTTP {}", status)));
    }
    Ok(())
}

/// Làm nóng kết nối tới một máy chủ (DNS + TLS) bằng một yêu cầu HEAD ngắn.
fn warm(host: &str) {
    let o = Opts { method: "HEAD", resolve_ms: 5000, connect_ms: 5000, send_ms: 5000, recv_ms: 5000, ..Default::default() };
    let _ = request(&format!("https://{}/", host), &o, &mut |_| false);
}

/// Cắm lớp mạng này vào bộ dịch.
pub fn install() {
    crate::translate::set_fetcher(Some(Arc::new(fetch_for_translate)));
    crate::translate::set_head_fn(Some(Arc::new(|h: &str| warm(h))));
    crate::translate::set_reset_fn(Some(Arc::new(|_: &str| reset())));
}

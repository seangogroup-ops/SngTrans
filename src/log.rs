//! Nhật ký: ghi vào %APPDATA%\SngTrans\sngtrans.log; chạy với --debug thì in cả ra cửa sổ lệnh.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

static DEBUG: AtomicBool = AtomicBool::new(false);
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static PATH: OnceLock<PathBuf> = OnceLock::new();

struct State {
    file: Option<File>,
    n: u32,
}

pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

pub fn log_path() -> PathBuf {
    PATH.get_or_init(|| crate::settings::data_dir().join("sngtrans.log")).clone()
}

fn open() -> Option<File> {
    let p = log_path();
    if let Ok(m) = fs::metadata(&p) {
        if m.len() > 200_000 {
            let mut old = p.clone().into_os_string();
            old.push(".1");
            let _ = fs::rename(&p, PathBuf::from(old));
        }
    }
    OpenOptions::new().create(true).append(true).open(p).ok()
}

pub fn now_hms() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Giờ UTC cộng lệch múi giờ máy (nếu lấy được); đủ để đọc nhật ký.
    let off = local_offset_secs();
    let s = (secs as i64 + off).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

#[cfg(windows)]
fn local_offset_secs() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz = TIME_ZONE_INFORMATION::default();
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if id == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

#[cfg(not(windows))]
fn local_offset_secs() -> i64 {
    0
}

fn write(line: &str) {
    let s = format!("{} {}", now_hms(), line);
    let st = STATE.get_or_init(|| Mutex::new(State { file: None, n: 0 }));
    if let Ok(mut g) = st.lock() {
        g.n += 1;
        if g.n % 100 == 0 {
            if let Some(f) = &g.file {
                if f.metadata().map(|m| m.len() > 200_000).unwrap_or(false) {
                    g.file = None;
                    let p = log_path();
                    let mut old = p.clone().into_os_string();
                    old.push(".1");
                    let _ = fs::rename(&p, PathBuf::from(old));
                }
            }
        }
        if g.file.is_none() {
            g.file = open();
        }
        if let Some(f) = g.file.as_mut() {
            if writeln!(f, "{}", s).is_err() {
                g.file = None; // lần sau mở lại
            }
        }
    }
    if DEBUG.load(Ordering::Relaxed) {
        println!("{}", s);
    }
}

pub fn info(msg: &str) {
    write(msg);
}

pub fn error(msg: &str, err: Option<&dyn std::fmt::Debug>) {
    match err {
        Some(e) => write(&format!("LỖI: {}\n{:?}", msg, e)),
        None => write(&format!("LỖI: {}", msg)),
    }
}

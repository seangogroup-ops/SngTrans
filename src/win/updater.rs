//! Kiểm tra và cài bản mới từ GitHub Releases (không cần sửa code mỗi lần cập nhật).

use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW};

use super::{http, native};
use crate::log;
use crate::update::{self, UpdateInfo, Version};

/// Trả về thông tin bản mới nếu có, None nếu đang dùng bản mới nhất. Lỗi khi không có mạng.
pub fn check() -> Result<Option<UpdateInfo>, String> {
    let repo = update::repo().ok_or("chưa cấu hình kho cập nhật")?;
    let o = http::Opts {
        headers: "Accept: application/vnd.github+json\r\nUser-Agent: SngTrans-updater\r\n".into(),
        ..Default::default()
    };
    let bytes = http::get_bytes(&format!("https://api.github.com/repos/{}/releases/latest", repo), &o)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(update::parse_release(&text, &repo, Version::current()))
}

fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Mở `exe` với tham số `--after-update`, thư mục làm việc là thư mục chứa exe. Gọi thẳng `CreateProcessW` thay cho
/// `std::process::Command` (bộ máy của `Command` kéo theo ~47 KB (đã đo) mã mà app chỉ dùng đúng một lần này).
fn spawn_after_update(exe: &Path) -> Result<(), String> {
    let app = exe.to_string_lossy().into_owned();
    let dir = exe.parent().unwrap_or(Path::new(".")).to_string_lossy().into_owned();
    let app_w = native::to_wide(&app);
    let dir_w = native::to_wide(&dir);
    let mut cmd_w = native::to_wide(&format!("\"{}\" --after-update", app)); // CreateProcessW có thể sửa chuỗi này nên phải là bản ghi được
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR(app_w.as_ptr()),
            Some(PWSTR(cmd_w.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR(dir_w.as_ptr()),
            &si,
            &mut pi,
        )
        .map_err(|e| e.to_string())?;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    Ok(())
}

/// Tải bản mới, thay exe đang chạy (Windows cho đổi tên exe đang chạy) rồi mở bản mới.
/// true = đã mở bản mới, cần thoát bản này.
pub fn apply(info: &UpdateInfo) -> bool {
    let (Some(exe), Some(asset)) = (exe(), info.asset_url.as_deref()) else { return false };
    let tmp = with_suffix(&exe, ".new");
    let old = with_suffix(&exe, ".old");
    let r = (|| -> Result<(), String> {
        // Bắt buộc có mã SHA256 từ bản phát hành; không có hoặc không khớp thì không cài (để người dùng tải tay).
        let hash_url = info.hash_url.as_deref().ok_or("bản phát hành không kèm file .sha256, không kiểm tra được toàn vẹn")?;
        let txt = http::get_bytes(hash_url, &http::Opts::default()).map_err(|e| e.to_string())?;
        let expected = update::parse_sha256(Some(&String::from_utf8_lossy(&txt))).ok_or("file .sha256 sai định dạng")?;

        http::download_file(asset, &tmp).map_err(|e| e.to_string())?;
        let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if size < 100_000 {
            return Err("file tải về quá nhỏ, có thể bị lỗi".into());
        }
        let actual = update::sha256_of(&tmp).map_err(|e| e.to_string())?;
        if actual != expected {
            return Err(format!("SHA256 không khớp (cần {}, tải về {}); bỏ file này", expected, actual));
        }
        log::info("SHA256 khớp, tiến hành cài bản mới");

        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&tmp, &exe) {
            let _ = std::fs::rename(&old, &exe); // lỗi thì trả lại bản cũ
            return Err(e.to_string());
        }
        spawn_after_update(&exe)?;
        log::info(&format!("đã cập nhật lên {}, mở bản mới", info.tag));
        Ok(())
    })();
    match r {
        Ok(()) => true,
        Err(e) => {
            log::error(&format!("cập nhật lỗi: {}", e), None);
            let _ = std::fs::remove_file(&tmp);
            false
        }
    }
}

/// Xoá file .old/.new còn sót sau lần cập nhật trước.
pub fn cleanup_old() {
    if let Some(exe) = exe() {
        let _ = std::fs::remove_file(with_suffix(&exe, ".old"));
        let _ = std::fs::remove_file(with_suffix(&exe, ".new"));
    }
}

pub fn open_url(url: &str) {
    native::open_url(url);
}

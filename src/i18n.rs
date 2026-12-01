//! Ngôn ngữ giao diện của app (không phải ngôn ngữ dịch): Tiếng Việt (mặc định) hoặc English.
//!
//! Cách dùng: ở chỗ cần chữ hiện cho người dùng, viết `i18n::tr("Cài đặt", "Settings")`.
//! Hàm trả về chuỗi theo ngôn ngữ đang chọn. Thêm ngôn ngữ giao diện mới: thêm một biến thể vào `Ui`,
//! một dòng vào `ALL`, rồi thêm tham số tương ứng cho `tr` (hoặc đổi `tr` sang bảng tra) ở mọi chỗ gọi.
//!
//! Nhật ký (`log::info`) và thông báo lỗi nội bộ vẫn giữ tiếng Việt: đó là chữ cho người làm app đọc,
//! không phải giao diện. Riêng các chuỗi lỗi mà mã so khớp bằng chữ (ví dụ `translate::friendly_error`)
//! vẫn là tiếng Việt bên trong, chỉ phần hiện ra màn hình mới được dịch.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ui {
    Vi,
    En,
}

/// (mã lưu trong settings.json, tên hiển thị bằng chính ngôn ngữ đó)
pub const ALL: &[(&str, &str)] = &[("vi", "Tiếng Việt"), ("en", "English")];

/// Mã mặc định khi chưa chọn (giữ giao diện tiếng Việt như các bản trước).
pub const DEFAULT: &str = "vi";

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Ui {
    pub fn code(self) -> &'static str {
        match self {
            Ui::Vi => "vi",
            Ui::En => "en",
        }
    }

    /// Mã lạ hoặc rỗng -> tiếng Việt. Chấp nhận cả "en-US", "EN"...
    pub fn from_code(code: &str) -> Ui {
        let c = code.trim().as_bytes();
        let is_en = c.len() >= 2
            && c[..2].eq_ignore_ascii_case(b"en")
            && (c.len() == 2 || c[2] == b'-' || c[2] == b'_');
        if is_en { Ui::En } else { Ui::Vi }
    }
}

/// Đưa mã bất kỳ về đúng một trong các mã của `ALL` ("vi" hoặc "en").
pub fn normalize(code: &str) -> String {
    Ui::from_code(code).code().to_string()
}

/// Đặt ngôn ngữ giao diện hiện tại (gọi lúc khởi động và khi người dùng đổi trong Cài đặt).
pub fn set(code: &str) {
    CURRENT.store(Ui::from_code(code) as u8, Ordering::Relaxed);
}

pub fn is_en() -> bool {
    CURRENT.load(Ordering::Relaxed) == Ui::En as u8
}

pub fn current() -> Ui {
    if is_en() { Ui::En } else { Ui::Vi }
}

/// Chọn chuỗi theo ngôn ngữ giao diện hiện tại.
pub fn tr(vi: &'static str, en: &'static str) -> &'static str {
    if is_en() { en } else { vi }
}

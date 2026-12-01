//! SngTrans (bản Rust). Phần lõi không phụ thuộc Windows nên chạy được test ở mọi nền tảng;
//! phần giao diện và gọi hệ thống nằm trong `win` (chỉ biên dịch trên Windows).

pub mod click;
pub mod hotkey;
pub mod i18n;
pub mod langs;
pub mod log;
pub mod settings;
pub mod translate;
pub mod tts_text;
pub mod update;

#[cfg(windows)]
pub mod win;

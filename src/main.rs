#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(sngtrans::win::app::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("SngTrans chỉ chạy trên Windows.");
}

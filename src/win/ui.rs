//! Đưa việc từ luồng nền về luồng giao diện (tương đương Control.BeginInvoke của bản C#).

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_RUN: u32 = WM_APP + 1;

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static MAIN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub fn set_main(hwnd: HWND) {
    MAIN.store(hwnd.0, Ordering::SeqCst);
}

/// Xếp việc vào hàng đợi và đánh thức luồng giao diện. Gọi được từ mọi luồng.
pub fn post(f: impl FnOnce() + Send + 'static) {
    QUEUE.lock().unwrap().push_back(Box::new(f));
    let p = MAIN.load(Ordering::SeqCst);
    if !p.is_null() {
        unsafe {
            let _ = PostMessageW(Some(HWND(p)), WM_RUN, WPARAM(0), LPARAM(0));
        }
    }
}

/// Chạy hết việc đang chờ (gọi trong WM_RUN của cửa sổ chính).
pub fn drain() {
    loop {
        let job = QUEUE.lock().unwrap().pop_front();
        match job {
            Some(j) => j(),
            None => break,
        }
    }
}

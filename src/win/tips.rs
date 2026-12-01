//! Chú thích (tooltip) cho các vùng tự vẽ: dùng điều khiển tooltip có sẵn của Windows.

use std::sync::Once;

use windows::core::PWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::native::to_wide;

static INIT: Once = Once::new();

pub struct Tips {
    tip: Option<HWND>,
    owner: HWND,
    max_width: i32,
    ids: Vec<usize>,
    next: usize,
}

impl Tips {
    /// Chưa tạo cửa sổ tooltip: nó chỉ được dựng khi có chú thích đầu tiên (đỡ tốn RAM lúc app chỉ nằm ở khay).
    pub fn new(owner: HWND, max_width: i32) -> Tips {
        Tips { tip: None, owner, max_width, ids: Vec::new(), next: 1 }
    }

    fn ensure(&mut self) -> HWND {
        if let Some(t) = self.tip {
            return t;
        }
        INIT.call_once(|| unsafe {
            let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_WIN95_CLASSES };
            let _ = InitCommonControlsEx(&icc);
        });
        let t = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let t = CreateWindowExW(
                WS_EX_TOPMOST, TOOLTIPS_CLASSW, windows::core::w!(""), WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0, 0, 0, 0, Some(self.owner), None, Some(hinst.into()), None,
            )
            .unwrap_or_default();
            let _ = SetWindowPos(t, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SendMessageW(t, TTM_SETMAXTIPWIDTH, Some(WPARAM(0)), Some(LPARAM(self.max_width as isize)));
            t
        };
        self.tip = Some(t);
        t
    }

    pub fn clear(&mut self) {
        let Some(tip) = self.tip else { return };
        for id in self.ids.drain(..) {
            let ti = TTTOOLINFOW { cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32, hwnd: self.owner, uId: id, ..Default::default() };
            unsafe {
                SendMessageW(tip, TTM_DELTOOLW, Some(WPARAM(0)), Some(LPARAM(&ti as *const _ as isize)));
            }
        }
    }

    pub fn add(&mut self, rect: RECT, text: &str) {
        if text.is_empty() {
            return;
        }
        let tip = self.ensure();
        let id = self.next;
        self.next += 1;
        let mut buf = to_wide(text);
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            uId: id,
            rect,
            lpszText: PWSTR(buf.as_mut_ptr()),
            ..Default::default()
        };
        unsafe {
            SendMessageW(tip, TTM_ADDTOOLW, Some(WPARAM(0)), Some(LPARAM(&ti as *const _ as isize)));
        }
        self.ids.push(id);
    }
}

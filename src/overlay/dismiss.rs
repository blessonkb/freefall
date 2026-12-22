//! A small non-activating popup is the only mouse target. The ink window
//! retains WS_EX_TRANSPARENT, even while the close control is visible.
use crate::ink::{Ink, View, dismiss::Target};
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
        WindowsAndMessaging::{
            CreateWindowExW, GetCursorPos, GetWindowRect, HWND_TOPMOST, MSG, SW_HIDE,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WM_LBUTTONDOWN,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

pub(super) struct CloseButton {
    hwnd: HWND,
    candidate: Option<(Target, Instant)>,
    shown: Option<Target>,
    last_point: Option<(i32, i32)>,
}

impl CloseButton {
    pub(super) fn new(owner: HWND) -> Self {
        // Owned popups are destroyed with their owner.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                windows_sys::w!("BUTTON"),
                windows_sys::w!("×"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                owner,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        Self {
            hwnd,
            candidate: None,
            shown: None,
            last_point: None,
        }
    }

    pub(super) fn clear(&mut self) {
        if self.shown.take().is_some() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.last_point = None;
        self.candidate = None;
    }

    pub(super) fn click(&mut self, message: &MSG) -> Option<Target> {
        if self.hwnd.is_null() || message.hwnd != self.hwnd || message.message != WM_LBUTTONDOWN {
            return None;
        }
        let item = self.shown?;
        self.clear();
        Some(item)
    }

    pub(super) fn poll(
        &mut self,
        ink: &Ink,
        view: Option<View>,
        offset: (i32, i32),
        size: (u32, u32),
    ) {
        let mut cursor = POINT::default();
        if self.hwnd.is_null() || unsafe { GetCursorPos(&mut cursor) } == 0 {
            self.clear();
            return;
        }
        self.hover(ink, view, offset, size, cursor);
    }

    fn hover(
        &mut self,
        ink: &Ink,
        view: Option<View>,
        offset: (i32, i32),
        size: (u32, u32),
        cursor: POINT,
    ) {
        if self.shown.is_some() {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut r) } != 0
                && (r.left - 8..r.right + 8).contains(&cursor.x)
                && (r.top - 8..r.bottom + 8).contains(&cursor.y)
            {
                return;
            }
            self.clear();
        }
        if unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } < 0 {
            self.clear();
            return;
        }
        let point = (
            cursor.x.saturating_sub(offset.0),
            cursor.y.saturating_sub(offset.1),
        );
        if self.last_point != Some(point) {
            self.last_point = Some(point);
            self.candidate = ink.hit(point, size, view).map(|id| (id, Instant::now()));
        }
        let Some((target, since)) = self.candidate else {
            return;
        };
        if since.elapsed() < Duration::from_millis(320) {
            return;
        }
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        let side = (24 * dpi / 96) as i32;
        if size.0 < side as u32 || size.1 < side as u32 {
            return;
        }
        // Place beside the cursor so a click at its current position still
        // passes through to the application underneath.
        let x = if point.0 + 4 + side <= size.0 as i32 {
            point.0 + 4
        } else {
            point.0 - 4 - side
        };
        let y = (point.1 - side / 2).clamp(0, size.1 as i32 - side);
        if unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                offset.0 + x,
                offset.1 + y,
                side,
                side,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        } != 0
        {
            self.shown = Some(target);
        }
    }
}

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::BOOL,
};

use super::monitors::{Monitor, scale};

const MARGIN_BOTTOM: i32 = 2;

/// 狀態列的上邊距與高度（96 DPI）。
#[derive(Clone, Copy)]
pub struct Layout {
    pub margin_top: i32,
    pub height: i32,
}

impl Layout {
    /// 螢幕上緣保留給狀態列的高度（96 DPI）。
    pub fn reserved(self) -> i32 {
        self.margin_top + self.height + MARGIN_BOTTOM
    }
}

const SUBCLASS_ID: usize = 1;

/// GPUI 的訊息迴圈結束後，立即隱藏本執行緒的狀態列視窗。
pub fn hide_thread_windows() {
    unsafe extern "system" fn hide(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: hwnd 來自列舉中的本執行緒視窗。
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        true.into()
    }
    // SAFETY: callback 只在這次呼叫期間執行。
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(hide), LPARAM(0)) };
}

/// 修正 GPUI 建立的隱藏視窗，放到螢幕上緣後顯示，全程不取得焦點。
///
/// 必須在視窗所屬的執行緒呼叫，而且不可在 GPUI 的 update 內呼叫：
/// 下列 Win32 訊息會同步進入 GPUI 的視窗程序。
pub fn show_bar(hwnd: isize, monitor: &Monitor, layout: Layout) -> windows::core::Result<()> {
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: hwnd 來自剛建立、仍存在的 GPUI 視窗。
    unsafe {
        SetWindowSubclass(hwnd, Some(no_activate), SUBCLASS_ID, 0).ok()?;
        place_and_show(hwnd, monitor, layout)
    }
}

/// 把 GPUI 建立的隱藏彈出視窗放到實體像素範圍後置頂顯示，不取得焦點。
/// `passive` 的視窗永遠不取得焦點，滑鼠點擊直接穿透。呼叫條件同 `show_bar`。
pub fn show_popup(hwnd: isize, target: RECT, passive: bool) -> windows::core::Result<()> {
    let hwnd = HWND(hwnd as *mut _);
    let extra = if passive {
        WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
    } else {
        0
    };
    // SAFETY: hwnd 來自剛建立、仍存在的 GPUI 視窗。
    unsafe {
        if passive {
            SetWindowSubclass(hwnd, Some(no_activate), SUBCLASS_ID, 0).ok()?;
        }
        place(hwnd, target, HWND_TOPMOST, extra)?;
        // 分層視窗要設定透明度後才看得見。失敗時仍嘗試顯示，不讓提示整個失效。
        if passive && let Err(error) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
        {
            tracing::warn!("無法設定提示視窗透明度：{error}");
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

/// 讓視窗取得鍵盤焦點。呼叫條件同 `show_bar`。
pub fn focus(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: 無效的 handle 只會失敗；輸入陣列在呼叫期間有效。
    unsafe {
        if SetForegroundWindow(hwnd).as_bool() {
            return;
        }
        // 背景行程要先有輸入事件才能搶前景，送一次 Alt（GPUI 啟用視窗也這樣做）。
        let alt = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MENU,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let inputs = [alt(KEYBD_EVENT_FLAGS(0)), alt(KEYEVENTF_KEYUP)];
        SendInput(&inputs, size_of::<INPUT>() as i32);
        if !SetForegroundWindow(hwnd).as_bool() {
            tracing::warn!("無法取得鍵盤焦點");
        }
    }
}

/// 視窗目前的範圍；視窗已不存在時是 `None`。
pub fn rect_of(hwnd: isize) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: 無效的 handle 只會回傳錯誤。
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut rect) }.ok()?;
    Some(rect)
}

pub fn cursor() -> Option<POINT> {
    let mut point = POINT::default();
    // SAFETY: 指標在呼叫期間有效。
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some(point)
}

/// 螢幕或 DPI 改變後，視窗不在目標範圍時重新放置。呼叫條件同 `show_bar`。
pub fn keep_placed(hwnd: isize, monitor: &Monitor, layout: Layout) -> windows::core::Result<()> {
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: 呼叫端只傳入仍開啟的狀態列視窗。
    unsafe {
        let mut actual = RECT::default();
        GetWindowRect(hwnd, &mut actual)?;
        if actual != target_rect(monitor, layout) || !IsWindowVisible(hwnd).as_bool() {
            place_and_show(hwnd, monitor, layout)?;
        }
    }
    Ok(())
}

fn target_rect(monitor: &Monitor, layout: Layout) -> RECT {
    let top = monitor.rect.top + scale(layout.margin_top, monitor.dpi);
    RECT {
        left: monitor.rect.left,
        top,
        right: monitor.rect.right,
        bottom: top + scale(layout.height, monitor.dpi),
    }
}

unsafe fn place_and_show(
    hwnd: HWND,
    monitor: &Monitor,
    layout: Layout,
) -> windows::core::Result<()> {
    unsafe {
        let target = target_rect(monitor, layout);
        place(hwnd, target, HWND_NOTOPMOST, WS_EX_NOACTIVATE.0)?;
        // 回傳值是「先前是否可見」，不是錯誤。
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut actual = RECT::default();
        GetWindowRect(hwnd, &mut actual)?;
        tracing::info!(
            device = %monitor.device_name,
            ?target,
            ?actual,
            "bar placed"
        );
    }
    Ok(())
}

/// 移除外框，並以實體像素放到指定範圍與層級。
unsafe fn place(hwnd: HWND, target: RECT, order: HWND, extra: u32) -> windows::core::Result<()> {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0)) | WS_POPUP.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = (ex & !WS_EX_WINDOWEDGE.0) | extra;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);

        // 呼叫兩次：第一次可能跨到 DPI 不同的螢幕，GPUI 在巢狀的
        // WM_DPICHANGED 中改用系統建議的大小，第二次才能得到正確尺寸。
        for _ in 0..2 {
            SetWindowPos(
                hwnd,
                Some(order),
                target.left,
                target.top,
                target.right - target.left,
                target.bottom - target.top,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
        }
        Ok(())
    }
}

/// GPUI 對 WM_MOUSEACTIVATE 回傳 MA_ACTIVATE，會讓 WS_EX_NOACTIVATE 失效，
/// 因此在 GPUI 之前攔截，點擊狀態列時原視窗才能保持焦點。
unsafe extern "system" fn no_activate(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(no_activate), SUBCLASS_ID);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

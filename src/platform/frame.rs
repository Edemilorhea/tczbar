//! 視窗看不見的邊框。

use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::GetWindowRect,
};

/// 外框高度（`GetWindowRect`）比可見範圍多出的部分（實體像素）。
/// 最小化或最大化視窗的邊框不同，不可用來推算一般視窗。
pub fn invisible_height(handle: i64) -> windows::core::Result<i32> {
    let hwnd = HWND(handle as isize as *mut _);
    let (mut outer, mut visible) = (RECT::default(), RECT::default());
    // SAFETY: 大小與指標一致；無效的 handle 只會回傳錯誤。
    unsafe {
        GetWindowRect(hwnd, &mut outer)?;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut visible).cast(),
            size_of::<RECT>() as u32,
        )?;
    }
    Ok((outer.bottom - outer.top) - (visible.bottom - visible.top))
}

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::*,
        UI::HiDpi::*,
    },
    core::BOOL,
};

#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub handle: HMONITOR,
    /// 例如 `\\.\DISPLAY1`，與 GlazeWM 的 `deviceName` 相同。
    pub device_name: String,
    /// 整個螢幕的範圍（實體像素）。
    pub rect: RECT,
    /// 扣掉工作列後的範圍。
    pub work: RECT,
    pub dpi: u32,
}

/// 把 96 DPI 的長度換成實體像素。狀態列與最大化修正必須用同一個換算。
pub fn scale(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

pub fn query(handle: HMONITOR) -> windows::core::Result<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: cbSize 指明這是 MONITORINFOEXW；無效的 handle 只會回傳錯誤。
    unsafe {
        GetMonitorInfoW(handle, (&raw mut info).cast()).ok()?;
        GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
    }
    let len = info.szDevice.iter().position(|&c| c == 0);
    let device_name =
        String::from_utf16_lossy(&info.szDevice[..len.unwrap_or(info.szDevice.len())]);
    Ok(Monitor {
        handle,
        device_name,
        rect: info.monitorInfo.rcMonitor,
        work: info.monitorInfo.rcWork,
        dpi,
    })
}

/// 視窗所在的螢幕。
pub fn of_window(handle: i64) -> windows::core::Result<Monitor> {
    // SAFETY: 無效的 handle 會取得最接近的螢幕。
    query(unsafe { MonitorFromWindow(HWND(handle as isize as *mut _), MONITOR_DEFAULTTONEAREST) })
}

/// 座標所在（或最接近）的螢幕。
pub fn at(point: POINT) -> windows::core::Result<Monitor> {
    // SAFETY: 任何座標都會得到最接近的螢幕。
    query(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) })
}

pub fn enumerate() -> windows::core::Result<Vec<Monitor>> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` 是 `enumerate` 傳入的 Vec，列舉期間有效。
        unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(monitor) };
        true.into()
    }

    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: callback 只在這次呼叫期間執行。
    unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize)).ok()?;
    }

    handles.into_iter().map(query).collect()
}

//! GlazeWM 結束後，把仍被殼層隱藏（cloaked）的視窗顯示出來。
//! GlazeWM 3.10.1 結束時只呼叫 show()，不會解除 cloak。
//!
//! 下列介面沒有公開文件，任何失敗只記錄，不影響結束流程。

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_CLOAKED_SHELL, DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Com::*,
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, interface};

use super::process;

const IMMERSIVE_SHELL: GUID = GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);
const GLAZEWM_EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const COM_TIMEOUT: Duration = Duration::from_secs(5);

// 方法名稱對應 SetCloak 與 GetViewForHwnd；COM 只看 vtable 順序。
#[interface("372E1D3B-38D3-42E4-A15B-8AB2B178F513")]
unsafe trait IApplicationView: IUnknown {
    unsafe fn unused0(&self) -> HRESULT;
    unsafe fn unused1(&self) -> HRESULT;
    unsafe fn unused2(&self) -> HRESULT;
    unsafe fn unused3(&self) -> HRESULT;
    unsafe fn unused4(&self) -> HRESULT;
    unsafe fn unused5(&self) -> HRESULT;
    unsafe fn unused6(&self) -> HRESULT;
    unsafe fn unused7(&self) -> HRESULT;
    unsafe fn unused8(&self) -> HRESULT;
    unsafe fn set_cloak(&self, cloak_type: u32, flag: i32) -> HRESULT;
}

#[interface("1841C6D7-4F9D-42C0-AF41-8747538F10E5")]
unsafe trait IApplicationViewCollection: IUnknown {
    unsafe fn unused0(&self) -> HRESULT;
    unsafe fn unused1(&self) -> HRESULT;
    unsafe fn unused2(&self) -> HRESULT;
    unsafe fn get_view_for_hwnd(&self, hwnd: HWND, view: *mut Option<IApplicationView>) -> HRESULT;
}

/// GlazeWM 管理過的視窗。
#[derive(Clone, Copy)]
pub struct Managed {
    handle: i64,
    /// HWND 可能被重複使用。
    process: u32,
}

impl Managed {
    pub fn new(handle: i64) -> Self {
        Self {
            handle,
            process: window_process(handle),
        }
    }

    fn needs_uncloak(&self) -> bool {
        if self.process == 0 || window_process(self.handle) != self.process {
            return false;
        }
        let mut cloaked = 0u32;
        // SAFETY: 大小與指標一致；無效的 handle 只會回傳錯誤。
        let result = unsafe {
            DwmGetWindowAttribute(
                hwnd(self.handle),
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
        };
        result.is_ok() && cloaked == DWM_CLOAKED_SHELL
    }
}

fn hwnd(handle: i64) -> HWND {
    HWND(handle as isize as *mut _)
}

fn window_process(handle: i64) -> u32 {
    let mut process = 0;
    // SAFETY: 無效的 handle 只會回傳 0。
    unsafe { GetWindowThreadProcessId(hwnd(handle), Some(&mut process)) };
    process
}

/// 等 `glazewm.exe` 結束後解除隱藏。仍在執行時不做任何事。
pub fn restore_after_glazewm(windows: Vec<Managed>) {
    let deadline = Instant::now() + GLAZEWM_EXIT_TIMEOUT;
    while process::is_running("glazewm.exe") {
        if Instant::now() >= deadline {
            tracing::info!("GlazeWM 仍在執行，不解除視窗隱藏");
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }

    // 另開 STA 執行緒；殼層沒有回應時不無限等待。
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        if let Err(error) = uncloak(&windows) {
            tracing::warn!("無法解除視窗隱藏：{error}");
        }
        let _ = done.send(());
    });
    if finished.recv_timeout(COM_TIMEOUT).is_err() {
        tracing::warn!("解除視窗隱藏沒有完成");
    }
}

fn uncloak(windows: &[Managed]) -> windows_core::Result<()> {
    let hidden: Vec<&Managed> = windows.iter().filter(|w| w.needs_uncloak()).collect();
    if hidden.is_empty() {
        return Ok(());
    }
    // SAFETY: 本執行緒初始化 STA 後才使用 COM；介面的版面見上方宣告，
    // 指標參數在呼叫期間有效。
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let shell: IServiceProvider =
            CoCreateInstance(&IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER)?;
        let views: IApplicationViewCollection =
            shell.QueryService(&IApplicationViewCollection::IID)?;
        for window in hidden {
            let mut view = None;
            let result = views
                .get_view_for_hwnd(hwnd(window.handle), &mut view)
                .ok()
                .and_then(|()| match &view {
                    Some(view) => view.set_cloak(1, 0).ok(),
                    None => Ok(()),
                });
            if let Err(error) = result {
                tracing::warn!(hwnd = window.handle, "無法解除視窗隱藏：{error}");
            }
        }
    }
    Ok(())
}

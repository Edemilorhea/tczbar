//! 具名 mutex 與事件（IMPLEMENTATION.md 6.1）。

use std::time::Duration;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::*,
    },
    core::{PCWSTR, w},
};

pub const BAR: PCWSTR = w!("Local\\tczbar");
pub const TOGGLE: PCWSTR = w!("Local\\tczbar-toggle");
const QUIT: PCWSTR = w!("Local\\tczbar-quit");
const SWITCHER: PCWSTR = w!("Local\\tczbar-switcher");

/// 持有中的具名 mutex；必須在取得它的執行緒 drop。
pub struct Lock(HANDLE);

impl Lock {
    /// 等待逾時回傳 `None`。前一個持有者異常結束也算取得。
    pub fn acquire(name: PCWSTR, timeout: Duration) -> windows::core::Result<Option<Self>> {
        // SAFETY: name 是靜態字串；handle 由本型別關閉。
        unsafe {
            let handle = CreateMutexW(None, false, name)?;
            let result = WaitForSingleObject(handle, timeout.as_millis() as u32);
            if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
                Ok(Some(Self(handle)))
            } else {
                let _ = CloseHandle(handle);
                Ok(None)
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: 本執行緒持有這個 mutex。
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// 執行中的狀態列用來接收結束要求。
pub struct QuitEvent(isize);

impl QuitEvent {
    /// 只能在取得 `BAR` 之後呼叫。
    pub fn create() -> windows::core::Result<Self> {
        // SAFETY: 名稱是靜態字串；handle 保留到行程結束。
        unsafe {
            let handle = CreateEventW(None, true, false, QUIT)?;
            // 前一個執行個體可能仍開著已觸發的事件。
            ResetEvent(handle)?;
            Ok(Self(handle.0 as isize))
        }
    }

    pub fn wait(self) {
        // SAFETY: handle 在行程結束前有效。
        unsafe { WaitForSingleObject(HANDLE(self.0 as *mut _), INFINITE) };
    }
}

/// 執行中的狀態列用來接收開啟視窗選擇器的要求；自動重設。
pub struct SwitcherEvent(isize);

impl SwitcherEvent {
    /// 只能在取得 `BAR` 之後呼叫。
    pub fn create() -> windows::core::Result<Self> {
        // SAFETY: 名稱是靜態字串；handle 保留到行程結束。
        unsafe {
            let handle = CreateEventW(None, false, false, SWITCHER)?;
            Ok(Self(handle.0 as isize))
        }
    }

    /// 等到下一次要求；等待失敗時回傳 `false`。
    pub fn wait(&self) -> bool {
        // SAFETY: handle 在行程結束前有效。
        unsafe { WaitForSingleObject(HANDLE(self.0 as *mut _), INFINITE) == WAIT_OBJECT_0 }
    }
}

/// 要求執行中的 tczbar 結束。沒有執行中的 tczbar 時什麼都不做。
pub fn signal_quit() -> windows::core::Result<()> {
    signal(QUIT, || {})
}

/// 要求執行中的 tczbar 開啟視窗選擇器。沒有執行中的 tczbar 時什麼都不做。
/// `before` 只在找到事件後、觸發前呼叫。
pub fn signal_switcher(before: impl FnOnce()) -> windows::core::Result<()> {
    signal(SWITCHER, before)
}

fn signal(name: PCWSTR, before: impl FnOnce()) -> windows::core::Result<()> {
    // SAFETY: 名稱是靜態字串；開啟的 handle 在離開前關閉。
    unsafe {
        let Ok(handle) = OpenEventW(EVENT_MODIFY_STATE, false, name) else {
            return Ok(());
        };
        before();
        let result = SetEvent(handle);
        let _ = CloseHandle(handle);
        result
    }
}

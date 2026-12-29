//! 用系統的檔案關聯開啟啟動器：執行檔、捷徑或 URI。

use std::thread;

use windows::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

/// 在背景執行緒開啟；失敗只記錄。
pub fn open(target: String) {
    thread::spawn(move || {
        let target = HSTRING::from(target);
        // SAFETY: 字串在呼叫期間有效；COM 初始化與釋放在同一執行緒成對。
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let result = ShellExecuteW(
                None,
                w!("open"),
                &target,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            // 大於 32 代表成功。
            if result.0 as usize <= 32 {
                tracing::warn!(code = result.0 as usize, "無法開啟啟動器");
            }
            if com.is_ok() {
                CoUninitialize();
            }
        }
    });
}

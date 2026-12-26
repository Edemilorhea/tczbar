//! 電源動作（IMPLEMENTATION.md 7.4）。在背景執行緒執行，不開主控台視窗。

use std::{os::windows::process::CommandExt, path::PathBuf, process::Command, thread};

use windows::Win32::{
    Foundation::{CloseHandle, GetLastError, HANDLE, LUID},
    Security::*,
    System::{
        Power::SetSuspendState,
        Threading::{CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken},
    },
};

#[derive(Clone, Copy, Debug)]
pub enum Action {
    ShutdownInOneMinute,
    CancelShutdown,
    Sleep,
    Hibernate,
}

pub fn run(action: Action) {
    thread::spawn(move || {
        let result = match action {
            Action::ShutdownInOneMinute => shutdown(&["/s", "/t", "60"]),
            Action::CancelShutdown => shutdown(&["/a"]),
            Action::Hibernate => shutdown(&["/h"]),
            Action::Sleep => sleep(),
        };
        if let Err(error) = result {
            tracing::warn!(?action, "電源動作失敗：{error:#}");
        }
    });
}

fn shutdown(arguments: &[&str]) -> anyhow::Result<()> {
    // 使用完整路徑，不從 PATH 或目前資料夾尋找。
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:/Windows".into());
    let status = Command::new(PathBuf::from(root).join("System32/shutdown.exe"))
        .args(arguments)
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()?;
    anyhow::ensure!(status.success(), "shutdown.exe 結束代碼 {status}");
    Ok(())
}

fn sleep() -> anyhow::Result<()> {
    enable_shutdown_privilege()?;
    // SAFETY: 沒有指標參數。
    if !unsafe { SetSuspendState(false, false, false) } {
        return Err(windows::core::Error::from_thread().into());
    }
    Ok(())
}

fn enable_shutdown_privilege() -> windows::core::Result<()> {
    // SAFETY: 指標都指向區域變數；token 在離開前關閉。
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )?;
        let mut luid = LUID::default();
        let result = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid).and_then(|()| {
            let privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None)?;
            // 成功回傳仍可能代表沒有取得權限。
            GetLastError().ok()
        });
        let _ = CloseHandle(token);
        result
    }
}

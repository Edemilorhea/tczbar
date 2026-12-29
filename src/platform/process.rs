use windows::Win32::{
    Foundation::CloseHandle, System::Diagnostics::ToolHelp::*,
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

/// 是否有指定檔名的行程。無法查詢時回傳 `true`，避免誤判而結束。
pub fn is_running(name: &str) -> bool {
    ids(name).is_none_or(|ids| !ids.is_empty())
}

/// 允許指定檔名的其他行程把自己的視窗帶到前景。
pub fn allow_foreground(name: &str) {
    for id in ids(name).unwrap_or_default() {
        if id != std::process::id() {
            // SAFETY: 只傳入行程編號。本行程沒有前景權限時會失敗，接收端另有做法。
            let _ = unsafe { AllowSetForegroundWindow(id) };
        }
    }
}

/// 指定檔名的行程編號；無法查詢時是 `None`。
fn ids(name: &str) -> Option<Vec<u32>> {
    // SAFETY: snapshot 在離開前關閉；dwSize 指明結構大小。
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return None;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        let mut found = Vec::new();
        while next.is_ok() {
            let len = entry.szExeFile.iter().position(|&c| c == 0);
            let exe =
                String::from_utf16_lossy(&entry.szExeFile[..len.unwrap_or(entry.szExeFile.len())]);
            if exe.eq_ignore_ascii_case(name) {
                found.push(entry.th32ProcessID);
            }
            next = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        Some(found)
    }
}

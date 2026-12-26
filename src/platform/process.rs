use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};

/// 是否有指定檔名的行程。無法查詢時回傳 `true`，避免誤判而結束。
pub fn is_running(name: &str) -> bool {
    // SAFETY: snapshot 在離開前關閉；dwSize 指明結構大小。
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return true;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        let mut found = false;
        while next.is_ok() && !found {
            let len = entry.szExeFile.iter().position(|&c| c == 0);
            let exe =
                String::from_utf16_lossy(&entry.szExeFile[..len.unwrap_or(entry.szExeFile.len())]);
            found = exe.eq_ignore_ascii_case(name);
            next = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

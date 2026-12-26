use std::io::Write;

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// `windows` 子系統的程式沒有主控台；輸出未被重新導向時附加到父行程的主控台。
pub fn print(text: &str, error: bool) {
    use std::os::windows::io::AsRawHandle;

    let handle = if error {
        std::io::stderr().as_raw_handle()
    } else {
        std::io::stdout().as_raw_handle()
    };
    if handle.is_null() || handle as isize == -1 {
        // SAFETY: 沒有指標參數；父行程沒有主控台時只會回傳錯誤。
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    // 沒有地方可輸出時忽略錯誤。
    let _ = if error {
        writeln!(std::io::stderr(), "{text}")
    } else {
        writeln!(std::io::stdout(), "{text}")
    };
}

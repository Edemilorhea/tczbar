//! tczbar 自己的系統匣圖示。使用專用執行緒：選單有自己的訊息迴圈，
//! 不可在 GPUI 的執行緒中執行。

use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc,
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const CALLBACK: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;

#[derive(Clone, Copy)]
pub enum Command {
    Settings,
    Restart,
    Quit,
}

const MENU: [(Command, PCWSTR); 3] = [
    (Command::Settings, w!("設定")),
    (Command::Restart, w!("重新啟動 tczbar")),
    (Command::Quit, w!("結束 tczbar")),
];

#[derive(Clone)]
struct State {
    send: Rc<dyn Fn(Command)>,
    icon: HICON,
    /// 系統匣主機（Explorer 或 WinRust）重新啟動時廣播的訊息。
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct Tray {
    hwnd: isize,
    thread: JoinHandle<()>,
}

impl Tray {
    /// 移除圖示並等執行緒結束。
    pub fn stop(self) {
        // SAFETY: 只傳送不帶指標的訊息。
        let posted = unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            )
        };
        match posted {
            Ok(()) => {
                if self.thread.join().is_err() {
                    tracing::error!("系統匣執行緒異常結束");
                }
            }
            Err(error) => tracing::warn!("無法移除系統匣圖示：{error}"),
        }
    }
}

/// 失敗時只記錄，回傳 `None`。
pub fn start(send: impl Fn(Command) + Send + 'static) -> Option<Tray> {
    let (ready, started) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("tray".into())
        .spawn(move || {
            if let Err(error) = run(Rc::new(send), ready) {
                tracing::warn!("無法建立系統匣圖示：{error}");
            }
        })
        .ok()?;
    let hwnd = started.recv().ok()?;
    Some(Tray { hwnd, thread })
}

fn run(send: Rc<dyn Fn(Command)>, ready: mpsc::Sender<isize>) -> windows::core::Result<()> {
    // SAFETY: 視窗、圖示與訊息迴圈都屬於這條執行緒；傳入的指標在呼叫期間有效。
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("tczbar-tray");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        let icon = create_icon(instance)?;
        STATE.set(Some(State {
            send,
            icon,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        }));
        // 必須是一般的隱藏視窗：message-only 視窗收不到廣播。
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        add(hwnd, icon);
        if ready.send(hwnd.0 as isize).is_ok() {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
        }
        STATE.set(None);
        DestroyIcon(icon)
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn add(hwnd: HWND, icon: HICON) {
    let mut data = data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = icon;
    for (target, source) in data.szTip.iter_mut().zip("tczbar".encode_utf16()) {
        *target = source;
    }
    // SAFETY: data 在呼叫期間有效。
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        tracing::warn!("無法加入系統匣圖示");
    }
}

/// 上方一條淺色橫列的方塊，代表狀態列。
fn create_icon(instance: HINSTANCE) -> windows::core::Result<HICON> {
    const SIZE: usize = 32;
    let mut pixels = [0u8; SIZE * SIZE * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % SIZE, index / SIZE);
        if (2..30).contains(&x) && (4..28).contains(&y) {
            // BGRA
            *pixel = if y < 12 {
                [0xf0, 0xee, 0xed, 0xff]
            } else {
                [0x87, 0x72, 0x5d, 0xff]
            };
        }
    }
    let mask = [0u8; SIZE * SIZE / 8];
    // SAFETY: 兩個緩衝區符合 32×32、32 位元圖示的大小。
    unsafe {
        CreateIcon(
            Some(instance),
            SIZE as i32,
            SIZE as i32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
    }
}

fn show_menu(hwnd: HWND) -> windows::core::Result<Option<Command>> {
    // SAFETY: menu 在離開前銷毀；指標在呼叫期間有效。
    unsafe {
        let menu = CreatePopupMenu()?;
        for (index, (_, label)) in MENU.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, index + 1, *label)?;
        }
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        // 沒有先取得前景，點選單外面時選單不會關閉。
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        DestroyMenu(menu)?;
        Ok(MENU
            .get((chosen.0 as usize).wrapping_sub(1))
            .map(|&(command, _)| command))
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 先複製再處理：選單的訊息迴圈會重入本函式。
    let state = STATE.with_borrow(Clone::clone);
    // SAFETY: 參數原樣來自系統。
    unsafe {
        match (message, state) {
            (CALLBACK, Some(state)) => {
                let command = match lparam.0 as u32 {
                    WM_LBUTTONDBLCLK => Some(Command::Settings),
                    WM_RBUTTONUP => show_menu(hwnd).unwrap_or_else(|error| {
                        tracing::warn!("無法顯示系統匣選單：{error}");
                        None
                    }),
                    _ => None,
                };
                if let Some(command) = command {
                    (state.send)(command);
                }
            }
            (WM_CLOSE, _) => {
                let _ = EndMenu();
                let _ = DestroyWindow(hwnd);
            }
            (WM_DESTROY, _) => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                PostQuitMessage(0);
            }
            (_, Some(state)) if message == state.taskbar_created => add(hwnd, state.icon),
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

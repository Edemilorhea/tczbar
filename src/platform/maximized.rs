//! 最大化視窗修正（IMPLEMENTATION.md 4.4）。
//!
//! 專用執行緒接收視窗事件，把蓋住狀態列的最大化視窗上緣移到狀態列下方。
//! 追蹤狀態只存在該執行緒。

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow},
        System::Threading::GetCurrentThreadId,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::BOOL,
};

use super::monitors::{self, scale};

const RESCAN: u32 = WM_APP;
const TICK_MS: u32 = 200;
/// `SWP_ASYNCWINDOWPOS` 尚未生效前的重複事件不算一次新的修正。
const SETTLE: Duration = Duration::from_millis(TICK_MS as u64);
const WINDOW: Duration = Duration::from_secs(2);
const MAX_ATTEMPTS: usize = 3;
/// 其他程式持續移回視窗時，暫停修正的時間。
const PAUSE: Duration = Duration::from_secs(10);

struct Tracked {
    attempts: Vec<Instant>,
    /// 連續修正無效（例如 GlazeWM 正在重新套用位置），此時間前暫停。
    paused_until: Option<Instant>,
    /// 本次最大化期間已記錄過上述情況。
    contention_logged: bool,
    /// `SetWindowPos` 失敗，離開最大化前不再嘗試。
    gave_up: bool,
    recheck: bool,
    /// 未修正的完整最大化範圍，結束時放回。
    original: RECT,
    corrected_top: i32,
}

thread_local! {
    /// 螢幕上緣保留的高度（96 DPI）。
    static RESERVED_HEIGHT: Cell<i32> = const { Cell::new(0) };
    static TRACKED: RefCell<HashMap<isize, Tracked>> = RefCell::default();
    /// 修正過的視窗。離開最大化後 Windows 仍記得修正後的位置，結束時要清除。
    static CORRECTED: RefCell<HashSet<isize>> = RefCell::default();
}

pub struct Watcher {
    thread_id: u32,
    thread: RefCell<Option<JoinHandle<()>>>,
}

impl Watcher {
    pub fn start(reserved_height: i32) -> anyhow::Result<Self> {
        let (ready, started) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("maximized".into())
            .spawn(move || run(ready, reserved_height))?;
        Ok(Self {
            thread_id: started.recv()?,
            thread: RefCell::new(Some(thread)),
        })
    }

    /// 螢幕清單改變時，重新檢查所有視窗。
    pub fn rescan(&self) {
        self.post(RESCAN);
    }

    /// 停止監看，並把仍在最大化的視窗放回原本範圍。
    pub fn stop(&self) {
        let Some(thread) = self.thread.borrow_mut().take() else {
            return;
        };
        if self.post(WM_QUIT) && thread.join().is_err() {
            tracing::error!("最大化修正執行緒異常結束");
        }
    }

    fn post(&self, message: u32) -> bool {
        // SAFETY: 只傳送不帶指標的訊息。
        let result = unsafe { PostThreadMessageW(self.thread_id, message, WPARAM(0), LPARAM(0)) };
        if let Err(error) = &result {
            tracing::warn!("無法通知最大化修正執行緒：{error}");
        }
        result.is_ok()
    }
}

fn run(ready: mpsc::Sender<u32>, reserved_height: i32) {
    RESERVED_HEIGHT.set(reserved_height);
    let mut msg = MSG::default();
    // SAFETY: hook 與 timer 都屬於這條執行緒，離開前解除；callback 是靜態函式。
    unsafe {
        // 先建立訊息佇列，之後 PostThreadMessageW 才不會遺失。
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        if ready.send(GetCurrentThreadId()).is_err() {
            return;
        }
        let hooks = [
            EVENT_SYSTEM_FOREGROUND,
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_LOCATIONCHANGE,
        ]
        .map(|event| {
            let hook = SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if hook.is_invalid() {
                tracing::error!(event, "SetWinEventHook 失敗");
            }
            hook
        });
        let timer = SetTimer(None, 0, TICK_MS, None);
        scan();

        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                RESCAN if msg.hwnd.is_invalid() => scan(),
                WM_TIMER if msg.hwnd.is_invalid() => tick(),
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }

        let _ = KillTimer(None, timer);
        for hook in hooks {
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
        }
        restore();
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && child == 0 && !hwnd.is_invalid() {
        check(hwnd);
    }
}

fn scan() {
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        check(hwnd);
        true.into()
    }
    // SAFETY: callback 只在這次呼叫期間執行。
    if let Err(error) = unsafe { EnumWindows(Some(each), LPARAM(0)) } {
        tracing::warn!("EnumWindows 失敗：{error}");
    }
}

fn tick() {
    CORRECTED.with_borrow_mut(|corrected| {
        // SAFETY: IsWindow 接受任何 handle 值。
        corrected.retain(|&key| unsafe { IsWindow(Some(hwnd_of(key))).as_bool() });
    });
    let pending: Vec<isize> = TRACKED.with_borrow_mut(|tracked| {
        // SAFETY: IsWindow 接受任何 handle 值。
        tracked.retain(|&key, _| unsafe { IsWindow(Some(hwnd_of(key))).as_bool() });
        tracked
            .iter_mut()
            .filter_map(|(&key, entry)| {
                // 暫停結束時可能沒有任何視窗事件，需主動重查一次。
                let resumed = entry
                    .paused_until
                    .is_some_and(|until| Instant::now() >= until);
                if resumed {
                    entry.paused_until = None;
                    entry.attempts.clear();
                }
                (std::mem::take(&mut entry.recheck) || resumed).then_some(key)
            })
            .collect()
    });
    for key in pending {
        check(hwnd_of(key));
    }
}

fn hwnd_of(key: isize) -> HWND {
    HWND(key as *mut _)
}

fn style(hwnd: HWND) -> u32 {
    // SAFETY: 無效的 handle 只會回傳 0。
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 }
}

/// 有外框的最大化視窗。真正的全螢幕會同時移除標題列與可調邊框。
fn is_framed_maximized(style: u32) -> bool {
    style & WS_MAXIMIZE.0 != 0
        && style & WS_MINIMIZE.0 == 0
        && (style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0)
}

fn check(hwnd: HWND) {
    TRACKED.with(|tracked| {
        if let Ok(mut tracked) = tracked.try_borrow_mut() {
            correct(&mut tracked, hwnd);
        }
    });
}

fn correct(tracked: &mut HashMap<isize, Tracked>, hwnd: HWND) {
    let key = hwnd.0 as isize;
    // 位置事件非常頻繁，先用樣式排除。
    let style = style(hwnd);
    if !is_framed_maximized(style) {
        // 離開最大化後清除紀錄，下次最大化重新計算修正次數。
        if style & WS_MAXIMIZE.0 == 0 {
            tracked.remove(&key);
        }
        return;
    }
    // SAFETY: 這些查詢接受任何 handle 值，失敗時回傳空值。
    let (rect, monitor) = unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetAncestor(hwnd, GA_ROOT) != hwnd {
            return;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        (rect, MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL))
    };
    let Ok(monitor) = monitors::query(monitor) else {
        return;
    };
    let reserved = monitor.rect.top + scale(RESERVED_HEIGHT.get(), monitor.dpi);
    let Some((target, original)) = plan(rect, monitor.work, reserved) else {
        return;
    };

    let entry = tracked.entry(key).or_insert_with(|| Tracked {
        attempts: Vec::new(),
        paused_until: None,
        contention_logged: false,
        gave_up: false,
        recheck: false,
        original,
        corrected_top: reserved,
    });
    if entry.gave_up {
        return;
    }
    let now = Instant::now();
    // 到期後由 tick() 解除。
    if entry.paused_until.is_some() {
        return;
    }
    if entry
        .attempts
        .last()
        .is_some_and(|&last| now - last < SETTLE)
    {
        entry.recheck = true;
        return;
    }
    entry.attempts.retain(|&attempt| now - attempt < WINDOW);
    if entry.attempts.len() >= MAX_ATTEMPTS {
        entry.paused_until = Some(now + PAUSE);
        if !std::mem::replace(&mut entry.contention_logged, true) {
            tracing::warn!(hwnd = key, "最大化視窗持續移回原位，暫停修正");
        }
        return;
    }
    entry.attempts.push(now);
    // 保留修正前的範圍；DPI 改變後的再次修正不可覆蓋它。
    if rect.top != entry.corrected_top {
        entry.original = original;
    }
    entry.corrected_top = reserved;
    CORRECTED.with_borrow_mut(|corrected| corrected.insert(key));
    if let Err(error) = set_rect(hwnd, target) {
        entry.gave_up = true;
        tracing::warn!(hwnd = key, "無法移動最大化視窗：{error}");
    }
}

/// 最大化視窗需要修正時，回傳（目標範圍, 未修正的完整最大化範圍）。
///
/// 最大化視窗的左、右、下緣超出工作區相同的外框寬度，寬度依程式與 DPI 而異，
/// 所以從左右兩側量出。第二次最大化時 Windows 沿用修正後的上緣但保留完整高度，
/// 下緣因此超出，也要修正。原本較矮的視窗不加高。
fn plan(rect: RECT, work: RECT, reserved: i32) -> Option<(RECT, RECT)> {
    // 真正的最大化視窗左右超出相同寬度。GlazeWM 還原視窗時會短暫出現仍帶
    // WS_MAXIMIZE 的中間範圍，此時移動會在它之後生效而蓋掉它的位置。
    // 視窗定位後還會有 LOCATIONCHANGE，不需要另外重查。
    let (left, right) = (work.left - rect.left, rect.right - work.right);
    if left < 0 || right < 0 || (left - right).abs() > 2 {
        return None;
    }
    let frame = left.min(right);
    let bottom = rect.bottom.min(work.bottom + frame);
    let covers_bar = rect.top < reserved;
    let overflows = rect.top == reserved && rect.bottom > bottom;
    if !covers_bar && !overflows {
        return None;
    }
    let target = RECT {
        top: reserved,
        bottom,
        ..rect
    };
    let original = RECT {
        top: if covers_bar {
            rect.top
        } else {
            work.top - frame
        },
        bottom,
        ..rect
    };
    Some((target, original))
}

/// 非同步執行，沒有回應的程式不會卡住本執行緒。
/// Chromium 會在 WM_WINDOWPOSCHANGING 改回最大化位置（SetWindowPos 仍回傳成功），
/// 所以用 `SWP_NOSENDCHANGING` 不送該訊息。
fn set_rect(hwnd: HWND, rect: RECT) -> windows::core::Result<()> {
    // SAFETY: 不帶指標；無效的 handle 只會回傳錯誤。
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_NOOWNERZORDER
                | SWP_NOSENDCHANGING
                | SWP_ASYNCWINDOWPOS,
        )
    }
}

/// 一般狀態的視窗：清除 Windows 記住的最大化位置，不移動、不啟用視窗。
/// 已貼齊（Snap）的視窗目前範圍與一般位置不同，套用 placement 會移動它，因此略過。
fn forget_max_position(hwnd: HWND) {
    // SAFETY: 無效的 handle 只會讓查詢失敗；傳入的結構都在呼叫期間有效。
    unsafe {
        if style(hwnd) & (WS_MAXIMIZE.0 | WS_MINIMIZE.0) != 0 || !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if GetWindowPlacement(hwnd, &mut placement).is_err()
            || GetWindowRect(hwnd, &mut rect).is_err()
            || !GetMonitorInfoW(monitor, &mut info).as_bool()
        {
            return;
        }
        // rcNormalPosition 使用工作區座標。
        let normal = placement.rcNormalPosition;
        let dx = info.rcWork.left - info.rcMonitor.left;
        let dy = info.rcWork.top - info.rcMonitor.top;
        if (rect.left, rect.top) != (normal.left + dx, normal.top + dy)
            || (rect.right, rect.bottom) != (normal.right + dx, normal.bottom + dy)
        {
            return;
        }
        placement.ptMaxPosition = POINT { x: -1, y: -1 };
        placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        placement.flags |= WPF_ASYNCWINDOWPLACEMENT;
        if let Err(error) = SetWindowPlacement(hwnd, &placement) {
            tracing::warn!(hwnd = hwnd.0 as isize, "無法清除最大化位置：{error}");
        }
    }
}

fn restore() {
    TRACKED.with_borrow_mut(|tracked| {
        for (key, entry) in tracked.drain() {
            let hwnd = hwnd_of(key);
            let mut rect = RECT::default();
            // SAFETY: 已關閉的視窗會讓 GetWindowRect 失敗。
            if !is_framed_maximized(style(hwnd))
                || unsafe { GetWindowRect(hwnd, &mut rect) }.is_err()
                || rect.top != entry.corrected_top
            {
                continue;
            }
            if let Err(error) = set_rect(hwnd, entry.original) {
                tracing::warn!(hwnd = key, "無法還原最大化視窗：{error}");
            }
        }
    });
    CORRECTED.with_borrow_mut(|corrected| {
        for key in corrected.drain() {
            forget_max_position(hwnd_of(key));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn plans_maximized_correction() {
        let work = rect(0, 0, 3440, 1440);
        let full = rect(-9, -9, 3449, 1449);
        let target = rect(-9, 50, 3449, 1449);
        assert_eq!(plan(full, work, 50), Some((target, full)));
        // 第二次最大化：上緣正確但下緣超出。
        assert_eq!(
            plan(rect(-9, 50, 3449, 1508), work, 50),
            Some((target, full))
        );
        assert_eq!(plan(target, work, 50), None);
        // GlazeWM 還原中的範圍，左右超出不對稱。
        assert_eq!(plan(rect(0, 0, 3458, 1399), work, 50), None);
        // 另一個螢幕（負座標）上的 Discord。
        let work = rect(-2560, -731, 0, 2149);
        let full = rect(-2569, -740, 9, 2158);
        let target = rect(-2569, -671, 9, 2158);
        assert_eq!(plan(full, work, -671), Some((target, full)));
    }
}

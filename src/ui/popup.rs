//! 選擇器、快速鍵說明與滑鼠提示共用的彈出視窗。

use anyhow::{Context as _, anyhow};
use gpui::{
    App, AsyncApp, DisplayId, Entity, Global, Render, Window, WindowHandle, WindowKind,
    WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::RECT;

use crate::platform::{
    monitors::{self, Monitor, scale},
    window,
};

/// Win32 的視窗 handle。
pub fn hwnd(window: &Window) -> anyhow::Result<isize> {
    let handle = HasWindowHandle::window_handle(window).map_err(|error| anyhow!("{error}"))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        anyhow::bail!("不是 Win32 視窗");
    };
    Ok(handle.hwnd.get())
}

/// 指定裝置名稱的螢幕；找不到時用滑鼠所在的螢幕。
pub fn monitor(device_name: Option<&str>) -> Option<Monitor> {
    let named = monitors::enumerate()
        .ok()?
        .into_iter()
        .find(|monitor| Some(monitor.device_name.as_str()) == device_name);
    named.or_else(|| monitors::at(window::cursor()?).ok())
}

/// `left`、`top` 是實體像素，寬高是邏輯像素；結果限制在螢幕內。
pub fn area(monitor: &Monitor, left: i32, top: i32, width: i32, height: i32) -> RECT {
    let screen = monitor.rect;
    let width = scale(width, monitor.dpi).min(screen.right - screen.left);
    let height = scale(height, monitor.dpi).min(screen.bottom - screen.top);
    let left = left.min(screen.right - width).max(screen.left);
    let top = top.min(screen.bottom - height).max(screen.top);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// 建立隱藏視窗後以 Win32 放置並顯示。
pub async fn open<V: Render + 'static>(
    monitor: &Monitor,
    target: RECT,
    passive: bool,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    cx: &mut AsyncApp,
) -> anyhow::Result<(WindowHandle<V>, isize)> {
    let options = WindowOptions {
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(DisplayId::new(monitor.handle.0 as u64)),
        ..Default::default()
    };
    let handle = cx.update(|cx| cx.open_window(options, build)).await?;
    // 在 update 之外呼叫 Win32，避免訊息在 GPUI 被借用時重入。
    let shown = handle
        .update(cx, |_, window, _| hwnd(window))
        .and_then(|hwnd| hwnd)
        .and_then(|hwnd| {
            window::show_popup(hwnd, target, passive).context("無法顯示彈出視窗")?;
            Ok(hwnd)
        });
    match shown {
        Ok(hwnd) => Ok((handle, hwnd)),
        Err(error) => {
            // 不留下看不見的視窗。
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            Err(error)
        }
    }
}

struct Single<V> {
    window: Option<(WindowHandle<V>, isize)>,
    opening: bool,
}

impl<V> Default for Single<V> {
    fn default() -> Self {
        Self {
            window: None,
            opening: false,
        }
    }
}

impl<V: 'static> Global for Single<V> {}

/// 開啟取得鍵盤焦點的視窗；同一種 view 只有一個，已開啟時帶到前面。
pub fn open_single<V: Render + 'static>(
    monitor: Monitor,
    target: RECT,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    cx: &mut App,
) {
    let single = cx.default_global::<Single<V>>();
    let (existing, opening) = (single.window, single.opening);
    if opening {
        return;
    }
    if let Some((handle, hwnd)) = existing
        && handle.update(cx, |_, _, _| ()).is_ok()
    {
        cx.spawn(async move |_| window::focus(hwnd)).detach();
        return;
    }
    cx.default_global::<Single<V>>().opening = true;
    cx.spawn(async move |cx| {
        let opened = open(&monitor, target, false, build, cx)
            .await
            .inspect_err(|error| tracing::error!("無法開啟彈出視窗：{error:#}"))
            .ok();
        if let Some((_, hwnd)) = opened {
            window::focus(hwnd);
        }
        cx.update(|cx| {
            *cx.default_global::<Single<V>>() = Single {
                window: opened,
                opening: false,
            };
        });
    })
    .detach();
}

//! 每個螢幕一條狀態列視窗的建立與維護（IMPLEMENTATION.md 4.1、4.3）。

use std::{collections::HashMap, rc::Rc, time::Duration};

use anyhow::{Context as _, anyhow};
use gpui::{
    AppContext as _, AsyncApp, DisplayId, Entity, WindowBackgroundAppearance, WindowHandle,
    WindowKind, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{
    platform::{
        self,
        maximized::Watcher,
        monitors::{self, Monitor},
        window::Layout,
    },
    state::AppState,
    ui::bar::Bar,
};

struct OpenBar {
    window: WindowHandle<Bar>,
    hwnd: isize,
}

#[derive(Clone)]
pub struct Settings {
    pub layout: Layout,
    pub dock_expanded: bool,
    pub state: Entity<AppState>,
}

/// 每秒比對螢幕，建立、關閉或重新放置狀態列。
pub async fn watch_monitors(settings: Settings, watcher: Option<Rc<Watcher>>, cx: &mut AsyncApp) {
    let mut bars: HashMap<String, OpenBar> = HashMap::new();
    let mut known = Vec::new();
    loop {
        match monitors::enumerate() {
            Ok(monitors) => {
                sync_bars(&mut bars, &monitors, &settings, cx).await;
                if known != monitors {
                    known = monitors;
                    if let Some(watcher) = &watcher {
                        watcher.rescan();
                    }
                }
            }
            Err(error) => tracing::warn!("列舉螢幕失敗：{error}"),
        }
        cx.background_executor().timer(Duration::from_secs(1)).await;
    }
}

async fn sync_bars(
    bars: &mut HashMap<String, OpenBar>,
    monitors: &[Monitor],
    settings: &Settings,
    cx: &mut AsyncApp,
) {
    bars.retain(|device_name, bar| {
        let present = monitors.iter().any(|m| &m.device_name == device_name);
        // 更新失敗代表視窗已不存在，移除後下一輪重建。
        bar.window
            .update(cx, |_, window, _| {
                if !present {
                    window.remove_window();
                }
            })
            .is_ok()
            && present
    });

    for monitor in monitors {
        if let Some(bar) = bars.get(&monitor.device_name) {
            if let Err(error) = platform::window::keep_placed(bar.hwnd, monitor, settings.layout) {
                tracing::warn!(device = %monitor.device_name, "無法放置狀態列：{error}");
            }
            continue;
        }
        match open_bar(monitor, settings, cx).await {
            Ok(bar) => {
                bars.insert(monitor.device_name.clone(), bar);
            }
            Err(error) => {
                tracing::error!(device = %monitor.device_name, "無法建立狀態列：{error:#}");
            }
        }
    }
}

async fn open_bar(
    monitor: &Monitor,
    settings: &Settings,
    cx: &mut AsyncApp,
) -> anyhow::Result<OpenBar> {
    let options = WindowOptions {
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(DisplayId::new(monitor.handle.0 as u64)),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let device_name = monitor.device_name.clone();
    let Settings {
        dock_expanded,
        state,
        ..
    } = settings.clone();
    let window = cx
        .update(|cx| {
            cx.open_window(options, move |_, cx| {
                cx.new(|cx| Bar::new(device_name.into(), dock_expanded, state, cx))
            })
        })
        .await?;

    let shown = show(window, monitor, settings.layout, cx);
    if shown.is_err() {
        // 不留下看不見的視窗，下一輪重試。
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    Ok(OpenBar {
        window,
        hwnd: shown?,
    })
}

fn show(
    window: WindowHandle<Bar>,
    monitor: &Monitor,
    layout: Layout,
    cx: &mut AsyncApp,
) -> anyhow::Result<isize> {
    let raw = window.update(cx, |_, window, _| {
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    })?;
    let RawWindowHandle::Win32(handle) = raw.map_err(|error| anyhow!("{error}"))? else {
        anyhow::bail!("不是 Win32 視窗");
    };

    // 在 update 之外呼叫，避免 Win32 訊息在 GPUI 被借用時重入。
    let hwnd = handle.hwnd.get();
    platform::window::show_bar(hwnd, monitor, layout).context("無法顯示狀態列")?;
    Ok(hwnd)
}

#![windows_subsystem = "windows"]

mod bars;
mod cli;
mod config;
mod glaze;
mod log;
mod platform;
mod state;
mod ui;

use std::{process::ExitCode, rc::Rc, sync::mpsc::Sender, thread, time::Duration};

use anyhow::Context as _;

use gpui::{App, AppContext as _, AsyncApp, QuitMode};

use config::Config;
use glaze::client::Request;
use platform::{
    audio, cloak, icons,
    instance::{self, Lock, QuitEvent},
    maximized::Watcher,
    stats,
    window::{self, Layout},
};
use state::{AppState, Update};
fn main() -> ExitCode {
    cli::run()
}

/// `tczbar start`：顯示狀態列直到被要求結束或 GlazeWM 結束。
fn run_bar() -> anyhow::Result<()> {
    // GlazeWM 重新啟動時，舊的執行個體可能還在收尾，因此等一段時間。
    let Some(lock) = Lock::acquire(instance::BAR, Duration::from_secs(5))? else {
        tracing::info!("tczbar 已在執行");
        return Ok(());
    };
    let quit = QuitEvent::create().context("無法建立結束事件")?;
    let config = config::load();

    let (updates, received) = async_channel::unbounded();
    let client = glaze::client::start(updates.clone(), config.restore_workspaces);
    let sender = updates.clone();
    thread::spawn(move || {
        quit.wait();
        let _ = sender.try_send(Update::Exit);
    });

    let requests = client.requests;
    gpui_platform::application()
        .with_assets(ui::theme::Assets)
        // 睡眠或拔掉螢幕時可能暫時沒有任何視窗，不可因此結束。
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| start(config, requests, updates, received, cx));

    window::hide_thread_windows();
    // 先讓出執行個體，重新啟動的 GlazeWM 可以立刻開啟新的狀態列。
    drop(lock);
    // `quit` 可能比 `application_exiting` 早一點到（shutdown_commands 先執行）。
    if client.exiting.recv_timeout(Duration::from_secs(1)).is_ok() {
        let managed = client.managed.lock().map(|m| m.clone()).unwrap_or_default();
        cloak::restore_after_glazewm(managed);
    }
    Ok(())
}

fn start(
    config: Config,
    requests: Sender<Request>,
    updates: async_channel::Sender<Update>,
    received: async_channel::Receiver<Update>,
    cx: &mut App,
) {
    ui::theme::load_fonts(cx);
    let layout = Layout {
        margin_top: config.margin_top,
        height: config.height,
    };

    let sender = updates.clone();
    let icon_requests = icons::start(move |icons| sender.try_send(Update::Icons(icons)).is_ok());
    let sender = updates.clone();
    let audio = config
        .show_volume
        .then(|| audio::start(move |volume| sender.try_send(Update::Volume(volume)).is_ok()));
    stats::start(config.show_cpu, config.show_memory, move |sample| {
        let update = match sample {
            stats::Sample::Usage { cpu, memory } => Update::Usage { cpu, memory },
            stats::Sample::Clock(clock) => Update::Clock(clock),
        };
        updates.try_send(update).is_ok()
    });

    let state = cx.new(|_| AppState::new(requests, icon_requests, audio));

    let watcher = Watcher::start(layout.reserved())
        .inspect_err(|error| tracing::error!("無法啟動最大化修正：{error:#}"))
        .ok()
        .map(Rc::new);
    if let Some(watcher) = watcher.clone() {
        cx.on_app_quit(move |_| {
            watcher.stop();
            async {}
        })
        .detach();
    }

    let app_state = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(update) = received.recv().await {
            cx.update(|cx| {
                if matches!(update, Update::Exit) {
                    cx.quit();
                    return;
                }
                // 各狀態列自行比對內容，沒有改變就不重繪。
                let unused = app_state.update(cx, |app, cx| {
                    cx.notify();
                    app.apply(update)
                });
                for image in unused {
                    cx.drop_image(image, None);
                }
            });
        }
    })
    .detach();

    let settings = bars::Settings {
        layout,
        dock_expanded: config.dock_expanded,
        state,
    };
    cx.spawn(async move |cx: &mut AsyncApp| bars::watch_monitors(settings, watcher, cx).await)
        .detach();
}

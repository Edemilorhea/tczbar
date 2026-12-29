//! 子命令（IMPLEMENTATION.md 第 6 節）。

use std::{
    os::windows::process::CommandExt,
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, bail};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::{
    config::{self, Mode},
    glaze::client::Session,
    log,
    platform::{
        cloak, console,
        instance::{self, Lock},
        monitors, process,
    },
    zoom::{self, Enlarged},
};

const USAGE: &str =
    "用法：tczbar [start | quit | toggle | zoom | fullscreen | switcher | --version]";
const GLAZEWM: &str = "glazewm.exe";

#[derive(Debug, PartialEq)]
enum Action {
    Start,
    Quit,
    Toggle,
    Zoom,
    Fullscreen,
    Switcher,
    Version,
}

fn parse(arguments: &[String]) -> Option<Action> {
    match arguments {
        [] => Some(Action::Start),
        [argument] => match argument.as_str() {
            "start" => Some(Action::Start),
            "quit" => Some(Action::Quit),
            "toggle" => Some(Action::Toggle),
            "zoom" => Some(Action::Zoom),
            "fullscreen" => Some(Action::Fullscreen),
            "switcher" => Some(Action::Switcher),
            "--version" => Some(Action::Version),
            _ => None,
        },
        _ => None,
    }
}

pub fn run() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let Some(action) = parse(&arguments) else {
        console::print(USAGE, true);
        return ExitCode::from(2);
    };
    if action == Action::Version {
        console::print(concat!("tczbar ", env!("CARGO_PKG_VERSION")), false);
        return ExitCode::SUCCESS;
    }

    log::init();
    let result = match action {
        Action::Start => crate::run_bar(),
        Action::Quit => instance::signal_quit().context("無法傳送結束要求"),
        Action::Toggle => toggle(),
        Action::Zoom => enlarge(Enlarged::Zoomed),
        Action::Fullscreen => enlarge(Enlarged::Fullscreen),
        Action::Switcher => instance::signal_switcher(|| process::allow_foreground("tczbar.exe"))
            .context("無法傳送開啟選擇器的要求"),
        Action::Version => Ok(()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(?action, "{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn glazewm(arguments: &[&str]) -> Command {
    let mut command = Command::new("glazewm");
    command
        .args(arguments)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// 每 100 ms 檢查一次，直到成立或逾時。
fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn toggle() -> anyhow::Result<()> {
    // 連續按兩次時依序處理，不會啟動兩個 GlazeWM。
    let _lock = Lock::acquire(instance::TOGGLE, Duration::from_secs(30))?
        .context("另一個 toggle 尚未完成")?;
    if process::is_running(GLAZEWM) {
        exit_glazewm()
    } else {
        glazewm(&["start"]).spawn().context("無法啟動 GlazeWM")?;
        // 持有 mutex 直到 IPC 可用，下一次 toggle 不會碰到啟動到一半的狀態。
        if !wait_until(Duration::from_secs(10), || Session::connect().is_ok()) {
            bail!("GlazeWM 啟動後無法連線");
        }
        Ok(())
    }
}

fn exit_glazewm() -> anyhow::Result<()> {
    let mut managed = Vec::new();
    let connected = wait_until(Duration::from_secs(5), || {
        let result = Session::connect().and_then(|mut session| session.managed());
        result.map(|windows| managed = windows).is_ok()
    });
    if !connected {
        tracing::warn!("無法取得 GlazeWM 管理的視窗");
    }

    let mut failure = None;
    let exited = wait_until(Duration::from_secs(10), || {
        match glazewm(&["command", "wm-exit"]).status() {
            Ok(_) => wait_until(Duration::from_secs(3), || !process::is_running(GLAZEWM)),
            Err(error) => {
                failure = Some(error);
                false
            }
        }
    });
    if !exited {
        // 不強制終止，否則其他工作區的視窗可能維持隱藏。
        match failure {
            Some(error) => bail!("無法執行 glazewm：{error}"),
            None => bail!("GlazeWM 沒有結束"),
        }
    }
    cloak::restore_after_glazewm(managed);
    Ok(())
}

/// `zoom` 與 `fullscreen`：放大聚焦視窗，已是該種類時回到平鋪。
fn enlarge(kind: Enlarged) -> anyhow::Result<()> {
    let config = config::load();
    let layout = config.layout();
    let mut session = Session::connect().context("無法連線到 GlazeWM")?;
    let Some(focused) = session.focused()? else {
        return Ok(());
    };
    let (mode, native) = match kind {
        Enlarged::Zoomed => (config.zoom, "toggle-fullscreen --maximized"),
        Enlarged::Fullscreen => (config.fullscreen, "toggle-fullscreen"),
    };
    if mode == Mode::Glazewm {
        return session.command(&format!("command --id {} {native}", focused.window.id));
    }
    let handle = focused.window.handle.context("聚焦視窗沒有 handle")?;
    let monitor = monitors::of_window(handle)?;
    let id = focused.window.id;
    let current = focused
        .window
        .state
        .zip(focused.rect)
        .and_then(|(state, rect)| zoom::classify(&state.kind, rect, &monitor, layout, handle));
    if current == Some(kind) {
        return session.command(&format!("command --id {id} set-tiling"));
    }

    // GlazeWM 套用位置需要時間；範圍不符時整組再送，最多三次。
    let settle = || thread::sleep(Duration::from_millis(200));
    let mut last = None;
    for _ in 0..3 {
        // 分三步：視窗已有自訂浮動位置時，GlazeWM 會忽略 `set-floating` 的位置與大小。
        session.command(&format!("command --id {id} set-floating --centered=false"))?;
        // 全螢幕的高度取決於邊框，等視窗離開最大化等狀態後再量。
        if kind == Enlarged::Fullscreen {
            settle();
        }
        let target = zoom::target(kind, &monitor, layout, handle)?;
        session.command(&format!(
            "command --id {id} size --width={}px --height={}px",
            target.right - target.left,
            target.bottom - target.top,
        ))?;
        // 座標只接受整數；負座標必須用 `=`，否則會被當成旗標。
        session.command(&format!(
            "command --id {id} position --x-pos={} --y-pos={}",
            target.left, target.top,
        ))?;
        settle();
        let rect = session.focused()?.and_then(|focused| focused.rect);
        if rect.is_some_and(|rect| zoom::is_close(rect, target)) {
            return Ok(());
        }
        last = Some(target);
    }
    tracing::warn!(target = ?last, "放大後的範圍與預期不同");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arguments() {
        let parse = |argument: &str| super::parse(&[argument.to_owned()]);
        assert_eq!(super::parse(&[]), Some(Action::Start));
        assert_eq!(parse("zoom"), Some(Action::Zoom));
        assert_eq!(parse("fullscreen"), Some(Action::Fullscreen));
        assert_eq!(parse("full"), None);
    }
}

//! GlazeWM 連線（IMPLEMENTATION.md 5.2、5.3）：事件執行緒與查詢執行緒。
//! 記錄不可含視窗標題，因此不記錄收到的內容。

use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, anyhow, bail};
use async_channel::Sender as UpdateSender;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tungstenite::{Message as Frame, WebSocket};
use windows::Win32::Foundation::RECT;

use super::{
    model::{self, Message},
    restore::{self, Restore, Restorer},
};
use crate::{
    platform::{cloak::Managed, monitors, process, window::Layout},
    state::{self, Snapshot, Update},
    zoom::{self, Enlarged},
};

const ADDRESS: ([u8; 4], u16) = ([127, 0, 0, 1], 6123);
const IO_TIMEOUT: Duration = Duration::from_secs(1);
const REPLY_DEADLINE: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(1);
const MERGE: Duration = Duration::from_millis(30);
const FOCUSED_INTERVAL: Duration = Duration::from_millis(250);
const FULL_INTERVAL: Duration = Duration::from_secs(2);
const GIVE_UP: Duration = Duration::from_secs(10);

type Socket = WebSocket<TcpStream>;

pub enum Request {
    Refresh,
    Command(String),
    /// 聚焦視窗，最小化時先還原。
    Activate(String),
}

pub struct Client {
    /// 傳送使用者命令。
    pub requests: Sender<Request>,
    /// GlazeWM 正在結束或已經消失時收到一則。
    pub exiting: Receiver<()>,
    /// 最後一次連線時 GlazeWM 管理的視窗；斷線後仍保留。
    pub managed: Arc<Mutex<Vec<Managed>>>,
    /// `restore_workspaces`，可在執行中改變。
    pub restore_workspaces: Arc<AtomicBool>,
}

/// 設定關閉時不保留任何紀錄。
struct Restoring {
    enabled: Arc<AtomicBool>,
    restorer: Option<Restorer>,
}

/// 啟動兩條執行緒。
pub fn start(updates: UpdateSender<Update>, layout: Layout, restore_workspaces: bool) -> Client {
    let (requests, receiver) = mpsc::channel();
    let (exit, exiting) = mpsc::channel();
    let managed = Arc::new(Mutex::new(Vec::new()));

    let events = (requests.clone(), updates.clone(), exit.clone());
    thread::spawn(move || event_loop(events.0, events.1, events.2));
    let windows = managed.clone();
    let restore_workspaces = Arc::new(AtomicBool::new(restore_workspaces));
    let restoring = Restoring {
        enabled: restore_workspaces.clone(),
        restorer: None,
    };
    thread::spawn(move || query_loop(receiver, updates, exit, windows, layout, restoring));
    Client {
        requests,
        exiting,
        managed,
        restore_workspaces,
    }
}

fn managed_windows(monitors: &[state::Monitor]) -> Vec<Managed> {
    monitors
        .iter()
        .flat_map(|monitor| &monitor.workspaces)
        .flat_map(|workspace| &workspace.windows)
        .filter_map(|window| window.handle)
        .map(Managed::new)
        .collect()
}

pub struct Focused {
    pub window: model::Window,
    pub rect: Option<RECT>,
}

/// 子命令使用的單一連線。
pub struct Session(Socket);

impl Session {
    pub fn connect() -> anyhow::Result<Self> {
        connect().map(Self)
    }

    pub fn managed(&mut self) -> anyhow::Result<Vec<Managed>> {
        let monitors = query::<model::Monitors>(&mut self.0, "query monitors")?.monitors;
        let monitors: Vec<state::Monitor> = monitors.into_iter().map(Into::into).collect();
        Ok(managed_windows(&monitors))
    }

    pub fn focused(&mut self) -> anyhow::Result<Option<Focused>> {
        focused_with_rect(&mut self.0)
    }

    pub fn command(&mut self, command: &str) -> anyhow::Result<()> {
        let message = request(&mut self.0, command)?;
        if !message.success {
            bail!("{command} 失敗：{}", message.error.unwrap_or_default());
        }
        Ok(())
    }
}

fn connect() -> anyhow::Result<Socket> {
    let stream = TcpStream::connect_timeout(&SocketAddr::from(ADDRESS), IO_TIMEOUT)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let (socket, _) = tungstenite::client("ws://127.0.0.1:6123", stream)
        .map_err(|error| anyhow!("WebSocket 交握失敗：{error}"))?;
    Ok(socket)
}

/// 讀一則訊息；控制訊框回傳 `None`。
fn read(socket: &mut Socket) -> Result<Option<Message>, tungstenite::Error> {
    let Frame::Text(text) = socket.read()? else {
        return Ok(None);
    };
    match serde_json::from_str(&text) {
        Ok(message) => Ok(Some(message)),
        Err(error) => {
            // serde 的錯誤訊息可能帶出字串內容，只記類別與位置。
            tracing::warn!(category = ?error.classify(), column = error.column(), "無法解析訊息");
            Ok(None)
        }
    }
}

fn event_loop(requests: Sender<Request>, updates: UpdateSender<Update>, exit: Sender<()>) {
    loop {
        if let Err(error) = listen(&requests, &updates, &exit) {
            tracing::debug!("事件連線中斷：{error:#}");
        }
        thread::sleep(RETRY);
    }
}

fn listen(
    requests: &Sender<Request>,
    updates: &UpdateSender<Update>,
    exit: &Sender<()>,
) -> anyhow::Result<()> {
    let mut socket = connect()?;
    socket.send(Frame::text("sub --events all"))?;
    requests.send(Request::Refresh)?;
    loop {
        let message = match read(&mut socket) {
            Ok(Some(message)) => message,
            Ok(None) => continue,
            // 沒有事件時讀取會逾時，連線仍然有效。
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        match message.event_type() {
            Some("application_exiting") => {
                // 狀態列可能已因 quit 關閉，先記下 GlazeWM 正在結束。
                let _ = exit.send(());
                updates.try_send(Update::Exit)?;
            }
            Some(_) => requests.send(Request::Refresh)?,
            None => {}
        }
    }
}

fn query_loop(
    requests: Receiver<Request>,
    updates: UpdateSender<Update>,
    exit: Sender<()>,
    managed: Arc<Mutex<Vec<Managed>>>,
    layout: Layout,
    // 在連線之外保存，重新連線後仍記得。
    mut restoring: Restoring,
) {
    let mut published = None;
    let mut down_since = Instant::now();
    loop {
        match connect() {
            Ok(mut socket) => {
                tracing::info!("已連線到 GlazeWM");
                let mut connected = false;
                let result = serve(&mut socket, &requests, layout, &mut restoring, |snapshot| {
                    connected = true;
                    if let Ok(mut managed) = managed.lock() {
                        *managed = managed_windows(&snapshot.monitors);
                    }
                    publish(&updates, &mut published, snapshot);
                });
                match result {
                    Ok(()) => return,
                    Err(error) => tracing::warn!("查詢連線中斷：{error:#}"),
                }
                if connected {
                    down_since = Instant::now();
                }
            }
            Err(error) => tracing::debug!("無法連線到 GlazeWM：{error:#}"),
        }
        publish(&updates, &mut published, Snapshot::default());
        if down_since.elapsed() > GIVE_UP && !process::is_running("glazewm.exe") {
            tracing::info!("GlazeWM 未執行，結束");
            let _ = exit.send(());
            let _ = updates.try_send(Update::Exit);
            return;
        }
        thread::sleep(RETRY);
        // 中斷期間的命令已經過時，丟棄。
        while requests.try_recv().is_ok() {}
    }
}

fn publish(updates: &UpdateSender<Update>, last: &mut Option<Snapshot>, snapshot: Snapshot) {
    if last.as_ref() != Some(&snapshot) {
        *last = Some(snapshot.clone());
        let _ = updates.try_send(Update::Snapshot(Box::new(snapshot)));
    }
}

/// 使用一條查詢連線，直到出錯。`Ok` 代表所有 Sender 都已關閉。
fn serve(
    socket: &mut Socket,
    requests: &Receiver<Request>,
    layout: Layout,
    restoring: &mut Restoring,
    mut publish: impl FnMut(Snapshot),
) -> anyhow::Result<()> {
    let mut snapshot = query_all(socket, layout)?;
    publish(snapshot.clone());
    restore_due(socket, restoring, &snapshot)?;
    let mut next_full = Instant::now() + FULL_INTERVAL;
    let mut next_focused = Instant::now() + FOCUSED_INTERVAL;

    loop {
        let wait = next_full
            .min(next_focused)
            .saturating_duration_since(Instant::now());
        let full = match requests.recv_timeout(wait) {
            Ok(Request::Refresh) => {
                thread::sleep(MERGE);
                while let Ok(request) = requests.try_recv() {
                    handle(socket, request)?;
                }
                true
            }
            Ok(request) => {
                handle(socket, request)?;
                true
            }
            Err(RecvTimeoutError::Timeout) if Instant::now() >= next_full => true,
            Err(RecvTimeoutError::Timeout) => {
                next_focused = Instant::now() + FOCUSED_INTERVAL;
                // 視窗狀態改變不一定有事件；有變化時重查完整狀態。
                query_status(socket, layout)? != snapshot.focused
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if full {
            snapshot = query_all(socket, layout)?;
            publish(snapshot.clone());
            restore_due(socket, restoring, &snapshot)?;
            next_full = Instant::now() + FULL_INTERVAL;
            next_focused = Instant::now() + FOCUSED_INTERVAL;
        }
    }
}

/// 傳送並等待 `clientMessage` 相符的回應，其他訊息略過。
fn request(socket: &mut Socket, text: &str) -> anyhow::Result<Message> {
    socket.send(Frame::text(text.to_owned()))?;
    let deadline = Instant::now() + REPLY_DEADLINE;
    while Instant::now() < deadline {
        if let Some(message) = read(socket)?
            && message.client_message.as_deref() == Some(text)
        {
            return Ok(message);
        }
    }
    bail!("等待回應逾時：{text}")
}

fn query<T: DeserializeOwned>(socket: &mut Socket, text: &str) -> anyhow::Result<T> {
    let message = request(socket, text)?;
    if !message.success {
        bail!("{text} 失敗：{}", message.error.unwrap_or_default());
    }
    model::parse(message.data)
        .map_err(|error| anyhow!("category {:?}", error.classify()))
        .with_context(|| format!("無法解析 {text}"))
}

fn run(socket: &mut Socket, command: &str) -> anyhow::Result<()> {
    let message = request(socket, command)?;
    if !message.success {
        // 命令失敗不代表連線有問題。
        tracing::warn!(command, error = ?message.error, "命令失敗");
    }
    Ok(())
}

fn handle(socket: &mut Socket, request: Request) -> anyhow::Result<()> {
    match request {
        // 由呼叫端重查狀態。
        Request::Refresh => Ok(()),
        Request::Command(command) => run(socket, &command),
        Request::Activate(id) => activate(socket, &id),
    }
}

/// 快照可能過時（最小化未聚焦的視窗不一定有事件），所以當下查詢。
/// `toggle-minimized` 只能送給目前最小化的視窗。
fn activate(socket: &mut Socket, id: &str) -> anyhow::Result<()> {
    let monitors = query::<model::Monitors>(socket, "query monitors")?.monitors;
    let window = monitors
        .into_iter()
        .map(state::Monitor::from)
        .flat_map(|monitor| monitor.workspaces)
        .flat_map(|workspace| workspace.windows)
        .find(|window| window.id == id);
    let Some(window) = window else {
        return Ok(());
    };
    if window.is_minimized() {
        run(socket, &format!("command --id {id} toggle-minimized"))?;
    }
    run(socket, &format!("command focus --container-id {id}"))
}

fn restore_due(
    socket: &mut Socket,
    restoring: &mut Restoring,
    snapshot: &Snapshot,
) -> anyhow::Result<()> {
    if !restoring.enabled.load(Ordering::Relaxed) {
        restoring.restorer = None;
        return Ok(());
    }
    let restorer = restoring.restorer.get_or_insert_with(Restorer::default);
    // 項目取出後就不再保留，失敗也不重試。
    for item in restorer.observe(snapshot, Instant::now()) {
        restore(socket, &item)?;
    }
    Ok(())
}

fn query_monitors(socket: &mut Socket) -> anyhow::Result<Vec<state::Monitor>> {
    let monitors = query::<model::Monitors>(socket, "query monitors")?.monitors;
    Ok(monitors.into_iter().map(Into::into).collect())
}

/// 搬回工作區，再恢復原本顯示的工作區與焦點。
fn restore(socket: &mut Socket, item: &Restore) -> anyhow::Result<()> {
    let mut monitors = query_monitors(socket)?;
    let focused_window = query_focused(socket)?.map(|window| window.id);
    let focused_workspace = monitors
        .iter()
        .flat_map(|monitor| &monitor.workspaces)
        .find(|workspace| workspace.has_focus)
        .map(|workspace| workspace.name.clone());

    let mut moved = false;
    for name in &item.workspaces {
        // 每一步跨一個螢幕，步數不超過螢幕數。
        for _ in 1..monitors.len() {
            let Some(step) = restore::next_step(&monitors, name, &item.device) else {
                break;
            };
            run(
                socket,
                &format!(
                    "command --id {} move-workspace --direction {}",
                    step.window, step.direction
                ),
            )?;
            monitors = query_monitors(socket)?;
            let unchanged = restore::next_step(&monitors, name, &item.device)
                .is_some_and(|next| next.from == step.from);
            if unchanged {
                break;
            }
            moved = true;
        }
        if restore::next_step(&monitors, name, &item.device).is_some() {
            tracing::warn!(workspace = %name, device = %item.device, "無法搬回工作區");
        }
    }
    if !moved {
        return Ok(());
    }

    // 只聚焦尚未顯示或聚焦的工作區：GlazeWM 可設定成重複聚焦時跳回前一個。
    let displayed = item.displayed.as_ref().filter(|name| {
        monitors
            .iter()
            .filter(|monitor| monitor.device_name == item.device)
            .flat_map(|monitor| &monitor.workspaces)
            .any(|w| &w.name == *name && !w.is_displayed)
    });
    if let Some(name) = displayed {
        run(socket, &format!("command focus --workspace {name}"))?;
    }

    let monitors = query_monitors(socket)?;
    let workspaces = || monitors.iter().flat_map(|monitor| &monitor.workspaces);
    let window = focused_window.filter(|id| {
        workspaces()
            .flat_map(|workspace| &workspace.windows)
            .any(|window| &window.id == id)
    });
    if let Some(id) = window {
        run(socket, &format!("command focus --container-id {id}"))?;
    } else if let Some(name) = focused_workspace
        && workspaces().any(|w| w.name == name && !w.has_focus)
    {
        run(socket, &format!("command focus --workspace {name}"))?;
    }
    Ok(())
}

fn focused_with_rect(socket: &mut Socket) -> anyhow::Result<Option<Focused>> {
    let data: Value = query(socket, "query focused")?;
    let geometry = model::parse::<model::Geometry>(data["focused"].clone()).ok();
    let focused = model::parse::<model::Focused>(data)
        .map_err(|error| anyhow!("無法解析聚焦項目：{:?}", error.classify()))?
        .focused;
    let Some(model::Container::Window(window)) = focused else {
        return Ok(None);
    };
    let rect = geometry.map(|g| RECT {
        left: g.x,
        top: g.y,
        right: g.x + g.width,
        bottom: g.y + g.height,
    });
    Ok(Some(Focused { window, rect }))
}

fn query_focused(socket: &mut Socket) -> anyhow::Result<Option<model::Window>> {
    Ok(focused_with_rect(socket)?.map(|focused| focused.window))
}

/// 聚焦視窗，並標記放大種類。只有種類改變才需要重繪，移動一般浮動視窗不會。
fn query_status(socket: &mut Socket, layout: Layout) -> anyhow::Result<Option<model::Window>> {
    Ok(
        focused_with_rect(socket)?.map(|Focused { mut window, rect }| {
            window.enlarged = enlarged(&window, rect, layout);
            window
        }),
    )
}

fn enlarged(window: &model::Window, rect: Option<RECT>, layout: Layout) -> Option<Enlarged> {
    let (state, rect, handle) = (window.state.as_ref()?, rect?, window.handle?);
    // 其他狀態不必查詢螢幕。
    if state.kind != "floating" {
        return None;
    }
    let monitor = monitors::of_window(handle).ok()?;
    zoom::classify(&state.kind, rect, &monitor, layout, handle)
}

fn query_all(socket: &mut Socket, layout: Layout) -> anyhow::Result<Snapshot> {
    let monitors = query::<model::Monitors>(socket, "query monitors")?.monitors;
    let focused = query_status(socket, layout)?;
    let paused = query::<model::Paused>(socket, "query paused")?.get();
    let binding_modes = query::<model::BindingModes>(socket, "query binding-modes")?.binding_modes;
    let tiling_direction =
        query::<model::TilingDirection>(socket, "query tiling-direction")?.tiling_direction;
    Ok(Snapshot {
        connected: true,
        monitors: monitors.into_iter().map(Into::into).collect(),
        focused,
        paused,
        binding_modes: binding_modes
            .into_iter()
            .map(|mode| mode.display_name.unwrap_or(mode.name))
            .collect(),
        tiling_direction,
    })
}

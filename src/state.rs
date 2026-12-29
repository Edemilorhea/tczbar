//! 畫面資料。背景執行緒送出 `Update`，GPUI 主執行緒持有 `AppState`，
//! 每條狀態列只取自己要顯示的 `View`。

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};

use gpui::RenderImage;

use crate::{
    config::{Change, Config},
    glaze::{client::Request, model},
    platform::{
        audio::{Audio, Volume},
        icons::Icons,
        tray,
    },
    zoom::Enlarged,
};

pub enum Update {
    Snapshot(Box<Snapshot>),
    Usage {
        cpu: Option<u8>,
        memory: Option<u8>,
    },
    Clock(String),
    Volume(Option<Volume>),
    Icons(Icons),
    Tray(tray::Command),
    /// `tczbar switcher` 要求開啟視窗選擇器。
    Switcher,
    Exit,
}

/// 預設值代表「未連線」。
#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub connected: bool,
    pub monitors: Vec<Monitor>,
    pub focused: Option<model::Window>,
    pub paused: bool,
    pub binding_modes: Vec<String>,
    pub tiling_direction: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub device_name: String,
    pub device_path: Option<String>,
    pub hardware_id: Option<String>,
    /// 螢幕中心，用來決定搬動工作區的方向。
    pub center: (i32, i32),
    pub workspaces: Vec<Workspace>,
}

#[derive(Clone, PartialEq)]
pub struct Workspace {
    pub name: String,
    pub display_name: Option<String>,
    pub has_focus: bool,
    pub is_displayed: bool,
    pub windows: Vec<model::Window>,
}

impl From<model::Monitor> for Monitor {
    fn from(monitor: model::Monitor) -> Self {
        let workspaces = monitor.children.into_iter().filter_map(|child| {
            let model::Container::Workspace(workspace) = child else {
                return None;
            };
            let mut windows = Vec::new();
            collect_windows(workspace.children, &mut windows);
            Some(Workspace {
                name: workspace.name,
                display_name: workspace.display_name,
                has_focus: workspace.has_focus,
                is_displayed: workspace.is_displayed,
                windows,
            })
        });
        Self {
            device_name: monitor.device_name.unwrap_or_default(),
            device_path: monitor.device_path,
            hardware_id: monitor.hardware_id,
            center: (
                monitor.x + monitor.width / 2,
                monitor.y + monitor.height / 2,
            ),
            workspaces: workspaces.collect(),
        }
    }
}

fn collect_windows(children: Vec<model::Container>, out: &mut Vec<model::Window>) {
    for child in children {
        match child {
            model::Container::Split(split) => collect_windows(split.children, out),
            model::Container::Window(window) => out.push(window),
            _ => {}
        }
    }
}

/// 一條狀態列顯示的全部內容；相同就不需要重繪。
#[derive(Default, PartialEq)]
pub struct View {
    pub connected: bool,
    pub paused: bool,
    pub binding_modes: Vec<String>,
    /// `None` 代表沒有資料。
    pub vertical: Option<bool>,
    pub window_state: Option<String>,
    pub workspaces: Vec<WorkspaceButton>,
    pub dock: Vec<DockItem>,
    pub title: Option<String>,
    /// 本螢幕上的聚焦視窗，供標題區的控制按鈕使用。
    pub title_window: Option<TitleWindow>,
    pub launcher: String,
    pub cpu: Option<u8>,
    pub memory: Option<u8>,
    pub volume: Option<Volume>,
    pub clock: String,
}

#[derive(PartialEq)]
pub struct WorkspaceButton {
    pub name: String,
    pub label: String,
    pub has_focus: bool,
    pub is_displayed: bool,
}

#[derive(PartialEq)]
pub struct TitleWindow {
    pub id: String,
    pub process: String,
}

#[derive(PartialEq)]
pub struct DockItem {
    pub id: String,
    /// 沒有圖示時顯示。
    pub letter: String,
    pub icon: Option<Arc<RenderImage>>,
    pub focused: bool,
    pub minimized: bool,
    pub tooltip: String,
}

/// tczbar 自己的視窗不列出。
fn is_own(window: &model::Window) -> bool {
    window
        .process_name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case("tczbar"))
}

/// 工作區標籤後面的名稱：標題最後一段；Spotify 或沒有標題時用程式名稱。
fn workspace_suffix(window: &model::Window) -> String {
    let process = window.process_name.as_deref().unwrap_or_default();
    let segment = window
        .title
        .as_deref()
        .and_then(|title| title.split(['-', '—']).next_back())
        .map_or("", str::trim);
    if process.starts_with("Spotify") || segment.is_empty() {
        process.to_owned()
    } else {
        segment.to_owned()
    }
}

fn state_label(window: &model::Window) -> Option<String> {
    let state = window.state.as_ref()?;
    Some(match window.enlarged {
        Some(Enlarged::Fullscreen) => "FULLSCREEN".to_owned(),
        Some(Enlarged::Zoomed) => "MAXIMIZED".to_owned(),
        None if state.kind == "fullscreen" && state.maximized => "MAXIMIZED".to_owned(),
        None => state.kind.to_uppercase(),
    })
}

pub struct AppState {
    snapshot: Snapshot,
    cpu: Option<u8>,
    memory: Option<u8>,
    clock: String,
    volume: Option<Volume>,
    icons: Icons,
    requests: Sender<Request>,
    icon_requests: Sender<Vec<i64>>,
    requested_icons: Vec<i64>,
    pub audio: Option<Audio>,
    pub config: Config,
    /// 查詢執行緒讀取的 `restore_workspaces`。
    pub restore_workspaces: Arc<AtomicBool>,
}

impl AppState {
    pub fn new(
        requests: Sender<Request>,
        icon_requests: Sender<Vec<i64>>,
        audio: Option<Audio>,
    ) -> Self {
        Self {
            snapshot: Snapshot::default(),
            cpu: None,
            memory: None,
            clock: String::new(),
            volume: None,
            icons: Icons::new(),
            requests,
            icon_requests,
            requested_icons: Vec::new(),
            audio,
            config: Config::default(),
            restore_workspaces: Arc::default(),
        }
    }

    /// 執行中套用設定視窗的修改。
    pub fn change(&mut self, change: Change) {
        change.apply(&mut self.config);
        self.restore_workspaces
            .store(self.config.restore_workspaces, Ordering::Relaxed);
    }

    /// 套用更新。回傳不再使用、需要從 GPUI 釋放的圖示。
    pub fn apply(&mut self, update: Update) -> Vec<Arc<RenderImage>> {
        match update {
            Update::Snapshot(snapshot) => {
                self.snapshot = *snapshot;
                self.request_icons();
            }
            Update::Usage { cpu, memory } => (self.cpu, self.memory) = (cpu, memory),
            Update::Clock(clock) => self.clock = clock,
            Update::Volume(volume) => self.volume = volume,
            Update::Icons(icons) => {
                let old: HashMap<_, _> = std::mem::replace(&mut self.icons, icons);
                return old
                    .into_values()
                    .filter(|image| !self.icons.values().any(|kept| kept == image))
                    .collect();
            }
            // 由呼叫端處理。
            Update::Tray(_) | Update::Switcher | Update::Exit => {}
        }
        Vec::new()
    }

    fn request_icons(&mut self) {
        let mut handles: Vec<i64> = self
            .snapshot
            .monitors
            .iter()
            .flat_map(|monitor| &monitor.workspaces)
            .flat_map(|workspace| &workspace.windows)
            .filter_map(|window| window.handle)
            .collect();
        handles.sort_unstable();
        // 中斷期間保留快取。
        if self.snapshot.connected && handles != self.requested_icons {
            self.requested_icons.clone_from(&handles);
            let _ = self.icon_requests.send(handles);
        }
    }

    pub fn view(&self, device_name: &str) -> View {
        let snapshot = &self.snapshot;
        let workspaces = snapshot
            .monitors
            .iter()
            .find(|monitor| monitor.device_name == device_name)
            .map_or(&[][..], |monitor| &monitor.workspaces);
        // 聚焦視窗的資訊只顯示在它所在螢幕的狀態列。
        let focused = snapshot.focused.as_ref().filter(|focused| {
            workspaces
                .iter()
                .flat_map(|workspace| &workspace.windows)
                .any(|window| window.id == focused.id)
        });

        let mut dock: Vec<DockItem> = workspaces
            .iter()
            .filter(|workspace| workspace.is_displayed)
            .flat_map(|workspace| &workspace.windows)
            .filter(|window| !is_own(window))
            .map(|window| DockItem {
                id: window.id.clone(),
                letter: window
                    .process_name
                    .as_deref()
                    .and_then(|name| name.chars().next())
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string(),
                icon: window
                    .handle
                    .and_then(|handle| self.icons.get(&handle).cloned()),
                focused: focused.is_some_and(|focused| focused.id == window.id),
                minimized: window.is_minimized(),
                tooltip: format!(
                    "{}: {} · {}",
                    window.process_name.as_deref().unwrap_or("?"),
                    window.title.as_deref().unwrap_or_default(),
                    focused
                        .filter(|focused| focused.id == window.id)
                        .map_or_else(|| state_label(window), state_label)
                        .unwrap_or_default(),
                ),
            })
            .collect();
        // 最小化的排在後面；穩定排序保留各組內 GlazeWM 的順序。
        dock.sort_by_key(|item| item.minimized);

        View {
            connected: snapshot.connected,
            paused: snapshot.paused,
            binding_modes: snapshot.binding_modes.clone(),
            vertical: snapshot
                .tiling_direction
                .as_deref()
                .map(|direction| direction == "vertical"),
            window_state: focused.and_then(state_label),
            workspaces: workspaces
                .iter()
                .map(|workspace| WorkspaceButton {
                    name: workspace.name.clone(),
                    label: self.workspace_label(workspace),
                    has_focus: workspace.has_focus,
                    is_displayed: workspace.is_displayed,
                })
                .collect(),
            dock,
            title: focused.and_then(|window| window.title.clone()),
            title_window: focused
                .filter(|window| !is_own(window))
                .map(|window| TitleWindow {
                    id: window.id.clone(),
                    process: window.process_name.clone().unwrap_or_default(),
                }),
            launcher: self.config.launcher.clone(),
            cpu: self.cpu.filter(|_| self.config.show_cpu),
            memory: self.memory.filter(|_| self.config.show_memory),
            volume: self.volume.filter(|_| self.config.show_volume),
            clock: self.clock.clone(),
        }
    }

    fn workspace_label(&self, workspace: &Workspace) -> String {
        let label = workspace
            .display_name
            .clone()
            .unwrap_or_else(|| workspace.name.clone());
        let first = workspace.windows.iter().find(|window| !is_own(window));
        match first.filter(|_| self.config.dynamic_workspace_names) {
            Some(window) => format!("{label} {}", workspace_suffix(window)),
            None => label,
        }
    }

    /// 聚焦工作區所在的螢幕。
    pub fn focused_device(&self) -> Option<String> {
        self.snapshot
            .monitors
            .iter()
            .find(|monitor| monitor.workspaces.iter().any(|w| w.has_focus))
            .map(|monitor| monitor.device_name.clone())
    }

    /// 螢幕目前顯示的工作區標籤與視窗；最小化的在前，其餘保留 GlazeWM 順序。
    pub fn switcher_windows(&self, device_name: &str) -> (String, Vec<&model::Window>) {
        let workspace = self
            .snapshot
            .monitors
            .iter()
            .filter(|monitor| monitor.device_name == device_name)
            .flat_map(|monitor| &monitor.workspaces)
            .find(|workspace| workspace.is_displayed);
        let Some(workspace) = workspace else {
            return Default::default();
        };
        let mut windows: Vec<_> = workspace.windows.iter().filter(|w| !is_own(w)).collect();
        windows.sort_by_key(|window| !window.is_minimized());
        let label = workspace.display_name.as_ref().unwrap_or(&workspace.name);
        (label.clone(), windows)
    }

    pub fn focused_id(&self) -> Option<&str> {
        self.snapshot
            .focused
            .as_ref()
            .map(|window| window.id.as_str())
    }

    /// 匯入或重設後套用整份設定。
    pub fn replace_config(&mut self, config: Config) {
        self.config = config;
        self.restore_workspaces
            .store(self.config.restore_workspaces, Ordering::Relaxed);
    }

    pub fn activate(&self, id: String) {
        let _ = self.requests.send(Request::Activate(id));
    }

    pub fn command(&self, command: String) {
        // 只有在程式結束中，接收端才會關閉。
        let _ = self.requests.send(Request::Command(command));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn lists_minimized_windows_last_in_the_dock() {
        let window = |id: &str, state: &str| {
            let json = format!(r#"{{"id":"{id}","state":{{"type":"{state}"}}}}"#);
            serde_json::from_str::<model::Window>(&json).unwrap()
        };
        let mut app = AppState::new(mpsc::channel().0, mpsc::channel().0, None);
        app.apply(Update::Snapshot(Box::new(Snapshot {
            connected: true,
            monitors: vec![Monitor {
                device_name: "D".to_owned(),
                device_path: None,
                hardware_id: None,
                center: (0, 0),
                workspaces: vec![Workspace {
                    name: "1".to_owned(),
                    display_name: None,
                    has_focus: true,
                    is_displayed: true,
                    windows: vec![
                        window("a", "minimized"),
                        window("b", "tiling"),
                        window("c", "minimized"),
                        window("d", "floating"),
                    ],
                }],
            }],
            ..Snapshot::default()
        })));
        let order: Vec<String> = app.view("D").dock.into_iter().map(|item| item.id).collect();
        assert_eq!(order, ["b", "d", "a", "c"]);
    }
}

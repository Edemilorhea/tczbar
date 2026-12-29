//! `%USERPROFILE%/.config/tczbar/config.toml`（IMPLEMENTATION.md 第 8 節）。

use std::{
    io::{ErrorKind, Write as _},
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Value};

use crate::platform::window::Layout;

const HEIGHT: RangeInclusive<i32> = 24..=200;
const MARGIN_TOP: RangeInclusive<i32> = 0..=100;

/// `tczbar zoom` 與 `tczbar fullscreen` 由誰執行。
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// GlazeWM 的 `toggle-fullscreen`。
    #[default]
    Glazewm,
    Tczbar,
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub height: i32,
    pub margin_top: i32,
    pub zoom: Mode,
    pub fullscreen: Mode,
    pub dock_expanded: bool,
    pub show_cpu: bool,
    pub show_memory: bool,
    pub show_volume: bool,
    pub restore_workspaces: bool,
    pub dynamic_workspace_names: bool,
    /// 搜尋按鈕開啟的啟動器；空字串代表不顯示按鈕。
    pub launcher: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            height: 36,
            margin_top: 2,
            zoom: Mode::default(),
            fullscreen: Mode::default(),
            dock_expanded: false,
            show_cpu: true,
            show_memory: true,
            show_volume: true,
            restore_workspaces: false,
            dynamic_workspace_names: false,
            launcher: String::new(),
        }
    }
}

impl Config {
    pub fn layout(&self) -> Layout {
        Layout {
            margin_top: self.margin_top,
            height: self.height,
        }
    }
}

/// 設定視窗的一項修改。
#[derive(Clone, Copy)]
pub enum Change {
    Zoom(Mode),
    Fullscreen(Mode),
    RestoreWorkspaces(bool),
    DockExpanded(bool),
    ShowCpu(bool),
    ShowMemory(bool),
    ShowVolume(bool),
    DynamicWorkspaceNames(bool),
}

impl Change {
    pub fn apply(self, config: &mut Config) {
        match self {
            Change::Zoom(mode) => config.zoom = mode,
            Change::Fullscreen(mode) => config.fullscreen = mode,
            Change::RestoreWorkspaces(on) => config.restore_workspaces = on,
            Change::DockExpanded(on) => config.dock_expanded = on,
            Change::ShowCpu(on) => config.show_cpu = on,
            Change::ShowMemory(on) => config.show_memory = on,
            Change::ShowVolume(on) => config.show_volume = on,
            Change::DynamicWorkspaceNames(on) => config.dynamic_workspace_names = on,
        }
    }

    fn entry(self) -> (&'static str, Value) {
        let mode = |mode| match mode {
            Mode::Glazewm => Value::from("glazewm"),
            Mode::Tczbar => Value::from("tczbar"),
        };
        match self {
            Change::Zoom(value) => ("zoom", mode(value)),
            Change::Fullscreen(value) => ("fullscreen", mode(value)),
            Change::RestoreWorkspaces(on) => ("restore_workspaces", on.into()),
            Change::DockExpanded(on) => ("dock_expanded", on.into()),
            Change::ShowCpu(on) => ("show_cpu", on.into()),
            Change::ShowMemory(on) => ("show_memory", on.into()),
            Change::ShowVolume(on) => ("show_volume", on.into()),
            Change::DynamicWorkspaceNames(on) => ("dynamic_workspace_names", on.into()),
        }
    }
}

fn parse(text: &str) -> Result<Config, String> {
    let config: Config = toml::from_str(text).map_err(|error| error.to_string())?;
    if !HEIGHT.contains(&config.height) {
        return Err(format!("height 必須在 {HEIGHT:?} 之內"));
    }
    if !MARGIN_TOP.contains(&config.margin_top) {
        return Err(format!("margin_top 必須在 {MARGIN_TOP:?} 之內"));
    }
    Ok(config)
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join(".config/tczbar/config.toml"))
}

fn read_text(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.to_string()),
    }
}

/// 目前檔案的內容；檔案不存在時是預設值。
pub fn read() -> Result<Config, String> {
    match path() {
        Some(path) => parse(&read_text(&path)?),
        None => Ok(Config::default()),
    }
}

/// 檔案不存在時使用預設值，不建立檔案；內容有錯時使用預設值並記錄。
pub fn load() -> Config {
    read().unwrap_or_else(|error| {
        tracing::error!("設定檔無法使用，改用預設值：{error}");
        Config::default()
    })
}

/// 只改一個鍵，保留其他鍵與註解。現有檔案無法解析時不覆寫。
pub fn save(change: Change) -> Result<(), String> {
    let path = path().ok_or("找不到 USERPROFILE")?;
    save_to(&path, change)
}

fn save_to(path: &Path, change: Change) -> Result<(), String> {
    let text = read_text(path)?;
    parse(&text)?;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| error.to_string())?;
    let (key, mut value) = change.entry();
    match document.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            // 保留同一行的註解。
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            document.insert(key, Item::Value(value));
        }
    }

    write_atomic(path, &document.to_string())
}

/// 先寫暫存檔再改名，不會留下寫到一半的檔案。
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        // 附加在原檔名後，匯出到任意檔名時不會撞到別的副檔名。
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, path)
    };
    write().map_err(|error| error.to_string())
}

fn default_text() -> Result<String, String> {
    toml::to_string(&Config::default()).map_err(|error| error.to_string())
}

/// 把目前設定檔的原文寫到 `target`；沒有設定檔時寫出預設值。
pub fn export(target: &Path) -> Result<(), String> {
    let source = path().ok_or("找不到 USERPROFILE")?;
    let text = match std::fs::read_to_string(source) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => default_text()?,
        Err(error) => return Err(error.to_string()),
    };
    write_atomic(target, &text)
}

/// 驗證通過才備份並取代設定檔。
pub fn import(source: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(source).map_err(|error| error.to_string())?;
    replace(&text)
}

/// 備份後寫回預設值。
pub fn reset() -> Result<Config, String> {
    replace(&default_text()?)
}

fn replace(text: &str) -> Result<Config, String> {
    let config = parse(text)?;
    let path = path().ok_or("找不到 USERPROFILE")?;
    back_up(&path).map_err(|error| format!("無法備份：{error}"))?;
    write_atomic(&path, text)?;
    Ok(config)
}

/// 複製到 `config.toml.bak`、`config.toml.bak1`……中第一個不存在的檔名。
fn back_up(path: &Path) -> std::io::Result<()> {
    let content = match std::fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut number = 0u32;
    loop {
        let mut name = path.as_os_str().to_owned();
        name.push(".bak");
        if number > 0 {
            name.push(number.to_string());
        }
        match std::fs::File::create_new(name) {
            Ok(mut file) => return file.write_all(&content).and_then(|()| file.sync_all()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_partial_and_rejects_broken_config() {
        let config = parse("height = 40\nshow_cpu = false\nauto_tiling = true").unwrap();
        assert_eq!(
            (config.height, config.show_cpu, config.margin_top),
            (40, false, 2)
        );
        assert!(parse("height = ").is_err());
        assert!(parse("height = 100000").is_err());
        assert!(parse("margin_top = -1").is_err());
    }

    #[test]
    fn parses_enlarge_modes() {
        let config = parse("").unwrap();
        assert_eq!(
            (config.zoom, config.fullscreen),
            (Mode::Glazewm, Mode::Glazewm)
        );
        let config = parse("zoom = \"tczbar\"\nfullscreen = \"glazewm\"").unwrap();
        assert_eq!(
            (config.zoom, config.fullscreen),
            (Mode::Tczbar, Mode::Glazewm)
        );
        assert!(parse("zoom = \"other\"").is_err());
    }

    #[test]
    fn saves_one_key_and_keeps_the_rest() {
        let directory = std::env::temp_dir().join(format!("tczbar-test-{}", std::process::id()));
        let path = directory.join("config.toml");
        let _ = std::fs::remove_dir_all(&directory);

        save_to(&path, Change::ShowCpu(false)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "show_cpu = false\n"
        );

        let original = "# 說明\nshow_cpu = false # 行尾\nunknown = 1\n\n[extra]\nkey = \"a\"\n";
        std::fs::write(&path, original).unwrap();
        save_to(&path, Change::ShowCpu(true)).unwrap();
        save_to(&path, Change::Zoom(Mode::Tczbar)).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with("# 說明\nshow_cpu = true # 行尾\nunknown = 1\n"));
        assert!(saved.contains("[extra]\nkey = \"a\""));
        assert_eq!(parse(&saved).unwrap().zoom, Mode::Tczbar);

        std::fs::write(&path, "height = ").unwrap();
        assert!(save_to(&path, Change::ShowCpu(true)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "height = ");
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

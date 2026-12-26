//! `%USERPROFILE%/.config/tczbar/config.toml`（IMPLEMENTATION.md 第 8 節）。

use std::{io::ErrorKind, ops::RangeInclusive, path::PathBuf};

use serde::Deserialize;

use crate::platform::window::Layout;

const HEIGHT: RangeInclusive<i32> = 24..=200;
const MARGIN_TOP: RangeInclusive<i32> = 0..=100;

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub height: i32,
    pub margin_top: i32,
    pub dock_expanded: bool,
    pub show_cpu: bool,
    pub show_memory: bool,
    pub show_volume: bool,
    pub restore_workspaces: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            height: 36,
            margin_top: 2,
            dock_expanded: false,
            show_cpu: true,
            show_memory: true,
            show_volume: true,
            restore_workspaces: false,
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

/// 檔案不存在時使用預設值，不建立檔案；內容有錯時使用預設值並記錄。
pub fn load() -> Config {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return Config::default();
    };
    let path = PathBuf::from(home).join(".config/tczbar/config.toml");
    let result = match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text),
        Err(error) if error.kind() == ErrorKind::NotFound => return Config::default(),
        Err(error) => Err(error.to_string()),
    };
    result.unwrap_or_else(|error| {
        tracing::error!("設定檔無法使用，改用預設值：{error}");
        Config::default()
    })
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
}

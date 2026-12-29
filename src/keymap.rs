//! 從 GlazeWM 設定檔讀出快速鍵，翻成快速鍵說明要顯示的內容。

use std::path::PathBuf;

use serde::Deserialize;

pub const CATEGORIES: [&str; 5] = [
    "焦點與導覽",
    "視窗移動與狀態",
    "調整大小",
    "工作區與螢幕",
    "GlazeWM 與工具",
];
const FOCUS: usize = 0;
const WINDOW: usize = 1;
const RESIZE: usize = 2;
const WORKSPACE: usize = 3;
const TOOLS: usize = 4;

pub struct Shortcut {
    /// `CATEGORIES` 的索引。
    pub category: usize,
    pub action: String,
    /// 每組按鍵各自可以觸發。
    pub keys: Vec<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct File {
    keybindings: Vec<Binding>,
    binding_modes: Vec<Mode>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Mode {
    name: String,
    keybindings: Vec<Binding>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Binding {
    commands: Vec<String>,
    bindings: Vec<String>,
}

fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GLAZEWM_CONFIG_PATH") {
        return Some(path.into());
    }
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join(".glzr/glazewm/config.yaml"))
}

/// 讀取目前的設定檔。錯誤訊息直接顯示在視窗中。
pub fn load() -> Result<Vec<Shortcut>, String> {
    let path = path().ok_or("找不到 USERPROFILE")?;
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("無法讀取 {}：{error}", path.display()))?;
    parse(&text)
}

fn parse(text: &str) -> Result<Vec<Shortcut>, String> {
    let file: File = serde_saphyr::from_str(text)
        .map_err(|error| format!("無法解析 GlazeWM 設定檔：{error}"))?;
    let normal = file.keybindings.iter().map(|binding| (None, binding));
    let modes = file.binding_modes.iter().flat_map(|mode| {
        mode.keybindings
            .iter()
            .map(|binding| (Some(mode.name.as_str()), binding))
    });
    let mut shortcuts: Vec<Shortcut> = normal
        .chain(modes)
        .filter(|(_, binding)| !binding.commands.is_empty() && !binding.bindings.is_empty())
        .map(|(mode, binding)| {
            let (category, action) = describe(&binding.commands);
            Shortcut {
                category,
                action: match mode {
                    Some(mode) => format!("{}：{action}", mode_name(mode)),
                    None => action,
                },
                keys: binding
                    .bindings
                    .iter()
                    .map(|keys| key_names(keys))
                    .collect(),
            }
        })
        .collect();
    collapse(&mut shortcuts, "聚焦工作區 ", "");
    collapse(&mut shortcuts, "將視窗移至工作區 ", " 並跟隨");
    Ok(shortcuts)
}

/// 九個只差工作區編號、按鍵也只差數字的項目併成一列。
fn collapse(shortcuts: &mut Vec<Shortcut>, prefix: &str, suffix: &str) {
    let find = |number: u32| {
        let action = format!("{prefix}{number}{suffix}");
        shortcuts.iter().position(|shortcut| {
            shortcut.action == action
                && shortcut.keys.len() == 1
                && shortcut.keys[0].last() == Some(&number.to_string())
        })
    };
    let Some(found) = (1..=9).map(find).collect::<Option<Vec<_>>>() else {
        return;
    };
    let modifiers = |index: usize| {
        let keys = &shortcuts[index].keys[0];
        keys[..keys.len() - 1].to_vec()
    };
    if found
        .iter()
        .any(|&index| modifiers(index) != modifiers(found[0]))
    {
        return;
    }
    let first = &mut shortcuts[found[0]];
    first.action = format!("{prefix}1 至 9{suffix}");
    if let Some(key) = first.keys[0].last_mut() {
        *key = "1…9".to_owned();
    }
    let mut index = 0;
    shortcuts.retain(|_| {
        let keep = !found[1..].contains(&index);
        index += 1;
        keep
    });
}

fn mode_name(mode: &str) -> String {
    match mode {
        "resize" => "調整大小模式".to_owned(),
        "passthrough" => "直通模式".to_owned(),
        other => format!("{other} 模式"),
    }
}

fn describe(commands: &[String]) -> (usize, String) {
    let words: Vec<Vec<&str>> = commands
        .iter()
        .map(|command| command.split_whitespace().collect())
        .collect();
    let words: Vec<&[&str]> = words.iter().map(Vec::as_slice).collect();
    match words.as_slice() {
        [["move", "--workspace", to], ["focus", "--workspace", focus]] if to == focus => {
            return (WORKSPACE, format!("將視窗移至工作區 {to} 並跟隨"));
        }
        [
            ["set-floating", ..],
            ["size", "--width", width, "--height", height],
            ["position", "--centered"],
        ] => return (WINDOW, format!("置中浮動視窗（{width} × {height}）")),
        _ => {}
    }
    let described: Vec<(usize, String)> = commands
        .iter()
        .map(|command| translate(command).unwrap_or_else(|| (TOOLS, command.clone())))
        .collect();
    let category = described.first().map_or(TOOLS, |first| first.0);
    let actions: Vec<String> = described.into_iter().map(|(_, action)| action).collect();
    (category, actions.join("、"))
}

fn translate(command: &str) -> Option<(usize, String)> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let side = |direction: &str| match direction {
        "left" => Some("左"),
        "right" => Some("右"),
        "up" => Some("上"),
        "down" => Some("下"),
        _ => None,
    };
    let fixed = |category, action: &str| Some((category, action.to_owned()));
    match words.as_slice() {
        ["shell-exec", ..] => shell(command),
        ["focus", "--direction", direction] => {
            let target = match *direction {
                "left" => "左側",
                "right" => "右側",
                "up" => "上方",
                "down" => "下方",
                _ => return None,
            };
            Some((FOCUS, format!("聚焦{target}視窗")))
        }
        ["focus", "--workspace", name] => Some((FOCUS, format!("聚焦工作區 {name}"))),
        ["focus", "--recent-workspace"] => fixed(FOCUS, "切換至最近使用的工作區"),
        ["wm-cycle-focus"] => fixed(FOCUS, "在平鋪、浮動與全螢幕之間循環聚焦"),
        ["move", "--direction", direction] => {
            Some((WINDOW, format!("向{}移動視窗", side(direction)?)))
        }
        ["move", "--workspace", name] => Some((WORKSPACE, format!("將視窗移至工作區 {name}"))),
        ["move-workspace", "--direction", direction] => {
            Some((WORKSPACE, format!("將工作區移至{}方螢幕", side(direction)?)))
        }
        ["resize", axis, amount] => {
            let axis = match *axis {
                "--width" => "寬度",
                "--height" => "高度",
                _ => return None,
            };
            let (change, amount) = match amount.split_at_checked(1)? {
                ("-", rest) => ("減少", rest),
                ("+", rest) => ("增加", rest),
                _ => return None,
            };
            Some((RESIZE, format!("{axis}{change} {amount}")))
        }
        ["set-floating", ..] => fixed(WINDOW, "設為浮動視窗"),
        ["toggle-floating", ..] => fixed(WINDOW, "切換浮動"),
        ["toggle-tiling"] => fixed(WINDOW, "切換平鋪"),
        ["toggle-fullscreen"] => fixed(WINDOW, "切換全螢幕"),
        ["toggle-fullscreen", "--maximized"] => fixed(WINDOW, "最大化全螢幕"),
        ["toggle-minimized"] => fixed(WINDOW, "最小化視窗"),
        ["close"] => fixed(WINDOW, "關閉視窗"),
        ["ignore"] => fixed(WINDOW, "停止管理聚焦視窗"),
        ["wm-enable-binding-mode", "--name", mode] => Some(binding_mode("進入", mode)),
        ["wm-disable-binding-mode", "--name", mode] => Some(binding_mode("離開", mode)),
        ["toggle-tiling-direction"] => fixed(TOOLS, "切換平鋪方向"),
        ["wm-toggle-pause"] => fixed(TOOLS, "暫停／繼續 GlazeWM"),
        ["wm-reload-config"] => fixed(TOOLS, "重新載入設定"),
        ["wm-redraw"] => fixed(TOOLS, "重繪視窗"),
        ["wm-exit"] => fixed(TOOLS, "安全結束 GlazeWM"),
        _ => None,
    }
}

fn binding_mode(verb: &str, mode: &str) -> (usize, String) {
    let category = if mode == "resize" { RESIZE } else { TOOLS };
    (category, format!("{verb}{}", mode_name(mode)))
}

/// 認得的 `shell-exec`：tczbar 子命令與工作區視窗輪替腳本。
fn shell(command: &str) -> Option<(usize, String)> {
    let words: Vec<String> = command
        .split_whitespace()
        .map(|word| word.trim_matches(['"', '\'']).to_lowercase())
        .collect();
    let file = |word: &str| word.rsplit(['/', '\\']).next().unwrap_or(word).to_owned();
    let has = |name: &str| words.iter().any(|word| file(word) == name);
    if has("cycle-workspace-window.js") {
        let target = match words.last()?.as_str() {
            "previous" => "上一個",
            "next" => "下一個",
            _ => return None,
        };
        return Some((FOCUS, format!("目前工作區{target}視窗")));
    }
    let program = words
        .iter()
        .position(|word| matches!(file(word).as_str(), "tczbar" | "tczbar.exe"))?;
    let (category, action) = match words.get(program + 1)?.as_str() {
        "zoom" => (WINDOW, "最大化（保留狀態列）"),
        "fullscreen" => (WINDOW, "切換全螢幕"),
        "switcher" => (TOOLS, "開啟目前工作區視窗選擇器"),
        "toggle" => (TOOLS, "切換開發模式與原生模式"),
        _ => return None,
    };
    Some((category, action.to_owned()))
}

/// `alt+oem_open_brackets` → `Alt`、`[`。
fn key_names(binding: &str) -> Vec<String> {
    binding
        .split('+')
        .map(|key| {
            let key = key.trim().to_lowercase();
            let name = match key.as_str() {
                "ctrl" | "control" | "lctrl" => "Ctrl",
                "lalt" => "Alt",
                "lshift" => "Shift",
                "lwin" => "Win",
                "escape" => "Esc",
                "oem_open_brackets" => "[",
                "oem_close_brackets" => "]",
                "oem_semicolon" => ";",
                "oem_quotes" => "'",
                "oem_comma" => ",",
                "oem_period" => ".",
                "oem_question" => "/",
                "oem_pipe" => "\\",
                "oem_plus" => "=",
                "oem_minus" => "-",
                "oem_tilde" => "`",
                _ => {
                    let mut letters = key.chars();
                    return letters.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(letters).collect()
                    });
                }
            };
            name.to_owned()
        })
        .collect()
}

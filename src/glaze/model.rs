//! GlazeWM IPC 的 JSON 型別（IMPLEMENTATION.md 5.1），自行定義。
//! 未知欄位一律忽略。

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::zoom::Enlarged;

/// 命令回應與事件共用的外層。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub message_type: String,
    #[serde(default)]
    pub client_message: Option<String>,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub success: bool,
}

impl Message {
    /// 事件訊息的 `data.eventType`。
    pub fn event_type(&self) -> Option<&str> {
        (self.message_type == "event_subscription")
            .then(|| self.data.get("eventType")?.as_str())
            .flatten()
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Container {
    Monitor,
    Workspace(Workspace),
    Split(Split),
    Window(Window),
    /// 新版本加入的類型，不可讓整份解析失敗。
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    #[serde(default)]
    pub device_name: Option<String>,
    /// 含型號與連接埠。
    #[serde(default)]
    pub device_path: Option<String>,
    /// 型號，例如 `GSM5BF4`。
    #[serde(default)]
    pub hardware_id: Option<String>,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub children: Vec<Container>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub has_focus: bool,
    #[serde(default)]
    pub is_displayed: bool,
    #[serde(default)]
    pub children: Vec<Container>,
}

#[derive(Deserialize)]
pub struct Split {
    #[serde(default)]
    pub children: Vec<Container>,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub id: String,
    #[serde(default)]
    pub handle: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub process_name: Option<String>,
    #[serde(default)]
    pub has_focus: bool,
    #[serde(default)]
    pub state: Option<WindowState>,
    #[serde(default)]
    pub prev_state: Option<WindowState>,
    /// 由 tczbar 推導，只有聚焦視窗會設定。
    #[serde(skip)]
    pub enlarged: Option<Enlarged>,
}

/// 視窗的可見範圍（實體像素，虛擬螢幕座標）。
#[derive(Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Window {
    pub fn is_minimized(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.kind == "minimized")
    }
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct WindowState {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Deserialize)]
pub struct Monitors {
    pub monitors: Vec<Monitor>,
}

#[derive(Deserialize)]
pub struct Focused {
    pub focused: Option<Container>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingModes {
    #[serde(default)]
    pub binding_modes: Vec<BindingMode>,
}

#[derive(Deserialize)]
pub struct BindingMode {
    pub name: String,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilingDirection {
    #[serde(default)]
    pub tiling_direction: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Paused {
    Flag(bool),
    Object { paused: bool },
}

impl Paused {
    pub fn get(&self) -> bool {
        match *self {
            Paused::Flag(paused) | Paused::Object { paused } => paused,
        }
    }
}

/// 解析回應的 `data`。
pub fn parse<T: DeserializeOwned>(data: Value) -> serde_json::Result<T> {
    serde_json::from_value(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITORS: &str = r#"{
      "messageType": "client_response",
      "clientMessage": "query monitors",
      "error": null,
      "success": true,
      "data": {"monitors": [
        {"type": "monitor", "id": "m1", "deviceName": "\\\\.\\DISPLAY1", "dpi": 144, "children": [
          {"type": "workspace", "id": "w1", "name": "1", "displayName": null,
           "hasFocus": true, "isDisplayed": true, "extra": {"a": 1}, "children": [
            {"type": "split", "id": "s1", "children": [
              {"type": "window", "id": "a", "handle": 100, "title": "A", "processName": "app",
               "hasFocus": false, "state": {"type": "minimized"}, "prevState": {"type": "tiling"}},
              {"type": "split", "id": "s2", "children": [
                {"type": "window", "id": "b", "handle": 101, "title": "B", "processName": "app",
                 "hasFocus": true, "state": {"type": "fullscreen", "maximized": true, "shownOnTop": false},
                 "prevState": null, "unknown": 1}
              ]}
            ]},
            {"type": "something_new", "id": "x"}
          ]}
        ]},
        {"type": "monitor", "id": "m2", "deviceName": "\\\\.\\DISPLAY2", "children": [
          {"type": "workspace", "id": "w2", "name": "4", "displayName": "web",
           "hasFocus": false, "isDisplayed": true, "children": []}
        ]}
      ]}
    }"#;

    fn windows<'a>(children: &'a [Container], out: &mut Vec<&'a Window>) {
        for child in children {
            match child {
                Container::Split(split) => windows(&split.children, out),
                Container::Window(window) => out.push(window),
                _ => {}
            }
        }
    }

    #[test]
    fn parses_query_monitors() {
        let message: Message = serde_json::from_str(MONITORS).unwrap();
        assert_eq!(message.client_message.as_deref(), Some("query monitors"));
        let monitors = parse::<Monitors>(message.data).unwrap().monitors;
        assert_eq!(monitors.len(), 2);
        assert_eq!(monitors[0].device_name.as_deref(), Some(r"\\.\DISPLAY1"));

        let Container::Workspace(first) = &monitors[0].children[0] else {
            panic!("not a workspace");
        };
        assert!(first.has_focus && first.is_displayed && first.display_name.is_none());
        let mut found = Vec::new();
        windows(&first.children, &mut found);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].state.as_ref().unwrap().kind, "minimized");
        assert_eq!(found[0].prev_state.as_ref().unwrap().kind, "tiling");
        assert!(found[1].state.as_ref().unwrap().maximized);
        assert!(matches!(first.children[1], Container::Unknown));

        let Container::Workspace(second) = &monitors[1].children[0] else {
            panic!("not a workspace");
        };
        assert_eq!(second.display_name.as_deref(), Some("web"));
    }

    #[test]
    fn parses_event() {
        let message: Message = serde_json::from_str(
            r#"{"messageType":"event_subscription","data":{"eventType":"focus_changed","focusedContainer":{}},
                "error":null,"subscriptionId":"00000000-0000-0000-0000-000000000000","success":true}"#,
        )
        .unwrap();
        assert_eq!(message.event_type(), Some("focus_changed"));
    }

    #[test]
    fn parses_paused_in_both_shapes() {
        for json in ["true", r#"{"paused":true}"#] {
            let data = serde_json::from_str(json).unwrap();
            assert!(parse::<Paused>(data).unwrap().get());
        }
    }
}

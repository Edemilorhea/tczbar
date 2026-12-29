use std::{os::windows::process::CommandExt as _, process::Command};

use gpui::{ClipboardItem, Context, Entity, SharedString, Window, div, prelude::*, px, rgb};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::{theme, tooltip};
use crate::state::{AppState, View};

pub struct Bar {
    pub(super) state: Entity<AppState>,
    pub(super) view: View,
    pub(super) dock_expanded: bool,
    pub(super) menu_open: bool,
    pub(super) device_name: SharedString,
    /// 點標題後展開的視窗控制按鈕。
    title_controls: bool,
}

impl Bar {
    pub fn new(
        device_name: SharedString,
        dock_expanded: bool,
        state: Entity<AppState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = state.read(cx).view(&device_name);
        let device = device_name.clone();
        // 只有本狀態列顯示的內容改變時才重繪。
        cx.observe(&state, move |bar, state, cx| {
            let view = state.read(cx).view(&device_name);
            if view != bar.view {
                // 滑鼠下的項目可能已經消失，不留下它的提示。
                let items = |view: &View| {
                    let dock = view.dock.iter();
                    dock.map(|item| (item.id.clone(), item.minimized))
                        .collect::<Vec<_>>()
                };
                if items(&view) != items(&bar.view) || view.title_window != bar.view.title_window {
                    tooltip::hide_owner(cx.entity_id(), cx);
                }
                if view.title_window.is_none() {
                    bar.title_controls = false;
                }
                bar.view = view;
                cx.notify();
            }
        })
        .detach();
        Self {
            state,
            view,
            dock_expanded,
            menu_open: false,
            device_name: device,
            title_controls: false,
        }
    }

    /// 置中的標題；點擊後在旁邊展開控制按鈕。
    fn title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = self.view.title.clone().map(|title| {
            div()
                .id("title")
                .min_w_0()
                .truncate()
                .child(title)
                .on_click(cx.listener(|bar, _, _, cx| {
                    bar.title_controls = !bar.title_controls && bar.view.title_window.is_some();
                    cx.notify();
                }))
        });
        let controls = self
            .view
            .title_window
            .as_ref()
            .filter(|_| self.title_controls)
            .map(|window| {
                let owner = cx.entity_id();
                let button = |id: &'static str, icon, label: &'static str| {
                    let button = theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
                        .id(id)
                        .child(theme::icon(icon, theme::ICON));
                    tooltip::tip(button, owner, id, label)
                };
                let process = window.process.clone();
                let float = format!("command --id {} toggle-floating", window.id);
                div()
                    .flex()
                    .flex_none()
                    .gap_1()
                    .child(
                        button("copy-process", "icons/copy.svg", "複製程式名稱").on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(process.clone()))
                            },
                        ),
                    )
                    .child(
                        button(
                            "toggle-floating",
                            "icons/picture-in-picture-2.svg",
                            "切換浮動",
                        )
                        .on_click(cx.listener(move |bar, _, _, cx| {
                            bar.state.read(cx).command(float.clone())
                        })),
                    )
                    .child(
                        button("toggle-fullscreen", "icons/maximize.svg", "切換全螢幕")
                            .on_click(|_, _, _| fullscreen()),
                    )
            });
        div()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap_2()
            .children(title)
            .children(controls)
    }
}

/// 沿用 `tczbar fullscreen`，才會依設定的做法執行。
fn fullscreen() {
    let spawned = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg("fullscreen")
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
    });
    if let Err(error) = spawned {
        tracing::warn!("無法切換全螢幕：{error}");
    }
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 邏輯像素；視窗大小或縮放改變時 GPUI 會重新 render。
        let width = f32::from(window.viewport_size().width);
        div()
            .size_full()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(rgb(theme::BACKGROUND))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .font(theme::font())
            .text_size(px(12.))
            .text_color(rgb(theme::TEXT))
            // 左右兩側平分剩餘空間讓標題置中；標題可縮到 0，不會蓋住兩側。
            .child(div().flex_1().flex().child(self.left(width, cx)))
            .child(self.title(cx))
            .child(div().flex_1().flex().justify_end().child(self.right(cx)))
    }
}

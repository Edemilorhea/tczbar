//! 視窗選擇器：列出一個螢幕目前工作區的視窗，用鍵盤或滑鼠切換。

use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle, Window, div,
    prelude::*, px, rgb, rgba,
};

use super::{popup, theme};
use crate::{glaze::model, platform::monitors::scale, state::AppState};

const WIDTH: i32 = 640;
const HEIGHT: i32 = 440;

/// 置中開啟在指定螢幕；`device` 是 `None` 時用聚焦工作區所在的螢幕。
pub fn open(device: Option<String>, state: Entity<AppState>, cx: &mut App) {
    let device = device.or_else(|| state.read(cx).focused_device());
    let Some(monitor) = popup::monitor(device.as_deref()) else {
        tracing::warn!("找不到螢幕，無法開啟視窗選擇器");
        return;
    };
    let rect = monitor.rect;
    let target = popup::area(
        &monitor,
        (rect.left + rect.right - scale(WIDTH, monitor.dpi)) / 2,
        (rect.top + rect.bottom - scale(HEIGHT, monitor.dpi)) / 2,
        WIDTH,
        HEIGHT,
    );
    let device = monitor.device_name.clone();
    popup::open_single(
        monitor,
        target,
        move |window, cx| cx.new(|cx| Switcher::new(device, state, window, cx)),
        cx,
    );
}

struct Switcher {
    state: Entity<AppState>,
    device: String,
    selected: usize,
    scroll: ScrollHandle,
    focus: FocusHandle,
    was_active: bool,
}

struct Row {
    id: String,
    process: String,
    title: String,
    state: String,
    minimized: bool,
    focused: bool,
}

/// 最小化的視窗顯示最小化前的狀態。
fn state_name(window: &model::Window) -> String {
    let previous = window.prev_state.as_ref().filter(|_| window.is_minimized());
    match previous.or(window.state.as_ref()) {
        Some(state) if state.kind == "fullscreen" && state.maximized => "maximized".to_owned(),
        Some(state) => state.kind.clone(),
        None => String::new(),
    }
}

/// 小標籤。
fn badge(background: u32) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px(px(6.))
        .rounded_sm()
        .bg(rgba(background))
        .text_size(px(10.))
}

impl Switcher {
    fn new(
        device: String,
        state: Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |view, window, _| {
            if window.is_window_active() {
                view.was_active = true;
            } else if view.was_active {
                window.remove_window();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            state,
            device,
            selected: 0,
            scroll: ScrollHandle::new(),
            focus,
            was_active: false,
        }
    }

    fn activate(&self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.state.read(cx).activate(id);
        window.remove_window();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            return window.remove_window();
        }
        let (_, windows) = self.state.read(cx).switcher_windows(&self.device);
        let count = windows.len();
        if count == 0 {
            return;
        }
        let current = self.selected.min(count - 1);
        self.selected = match key {
            "down" | "j" => (current + 1) % count,
            "up" | "k" => (current + count - 1) % count,
            "home" => 0,
            "end" => count - 1,
            "enter" => {
                let id = windows[current].id.clone();
                return self.activate(id, window, cx);
            }
            _ => return,
        };
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    fn row(&self, index: usize, row: Row, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = index == self.selected;
        let (background, border) = if selected {
            (rgba(0x5d728726), rgb(theme::PRIMARY))
        } else {
            (rgba(0), rgba(0))
        };
        let initial: String = row
            .process
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();
        let mark = if row.focused {
            Some(theme::icon("icons/check.svg", theme::SUCCESS))
        } else {
            selected.then(|| theme::icon("icons/corner-down-left.svg", theme::PRIMARY_BORDER))
        };
        let id = row.id;
        div()
            .id(("window", index))
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .py(px(10.))
            .rounded_lg()
            .border_1()
            .border_color(border)
            .bg(background)
            // 只在滑鼠移動時改選，鍵盤捲動清單不會被停著的游標蓋過。
            .on_mouse_move(cx.listener(move |view, _, _, cx| {
                if view.selected != index {
                    view.selected = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |view, _, window, cx| view.activate(id.clone(), window, cx)))
            .child(
                div()
                    .size(px(36.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(theme::BUTTON))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme::ICON))
                    .child(initial),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(row.process),
                            )
                            .child(
                                badge(0x5d728740)
                                    .text_color(rgb(theme::PRIMARY_BORDER))
                                    .child(row.state),
                            )
                            .children(row.minimized.then(|| {
                                badge(0x353b45ff)
                                    .text_color(rgb(theme::TEXT_SECONDARY))
                                    .child(
                                        theme::icon("icons/minus.svg", theme::TEXT_SECONDARY)
                                            .size(px(10.)),
                                    )
                                    .child("minimized")
                            })),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .child(row.title),
                    ),
            )
            .children(mark)
    }
}

impl Render for Switcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = self.state.read(cx);
        let focused = app.focused_id();
        let (workspace, windows) = app.switcher_windows(&self.device);
        let rows: Vec<Row> = windows
            .into_iter()
            .map(|window| Row {
                id: window.id.clone(),
                process: window
                    .process_name
                    .clone()
                    .unwrap_or_else(|| "Unknown".to_owned()),
                title: window
                    .title
                    .as_deref()
                    .filter(|title| !title.is_empty())
                    .unwrap_or("（無標題）")
                    .replace(['\r', '\n'], " "),
                state: state_name(window),
                minimized: window.is_minimized(),
                focused: focused == Some(window.id.as_str()),
            })
            .collect();
        self.selected = self.selected.min(rows.len().saturating_sub(1));

        let header = div()
            .h(px(44.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .px_2()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("工作區視窗"),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .child(format!("工作區 {workspace} · 最小化優先")),
                    ),
            )
            .child(
                theme::button(rgba(0), rgba(0))
                    .id("close")
                    .child(theme::icon("icons/x.svg", theme::ICON))
                    .on_click(|_, window, _| window.remove_window()),
            );

        let list = div()
            .id("windows")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let list = if rows.is_empty() {
            list.items_center()
                .justify_center()
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child("目前工作區沒有視窗")
        } else {
            list.children(
                rows.into_iter()
                    .enumerate()
                    .map(|(index, row)| self.row(index, row, cx)),
            )
        };

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(theme::BACKGROUND))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .font(theme::font())
            .text_size(px(12.))
            .text_color(rgb(theme::TEXT))
            .child(header)
            .child(list)
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .text_size(px(11.))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child("↑ ↓ / J K 選擇")
                    .child("Enter 開啟 · Esc 關閉"),
            )
    }
}

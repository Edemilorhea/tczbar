//! 狀態列的滑鼠提示。GPUI 內建的提示限制在視窗內，36px 的狀態列放不下，
//! 因此另開不取得焦點、滑鼠穿透的小視窗。

use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, EntityId, Global, MouseButton, SharedString,
    StatefulInteractiveElement, TextRun, Window, WindowHandle, div, prelude::*, px, rgb,
};

use super::{popup, theme};
use crate::platform::{
    monitors::{self, scale},
    window,
};

const DELAY: Duration = Duration::from_millis(400);
const CHECK: Duration = Duration::from_millis(200);
const HEIGHT: i32 = 24;
const MAX_WIDTH: f32 = 480.;

/// 狀態列與該列內的項目。
type Key = (EntityId, SharedString);

#[derive(Default)]
struct Tooltip {
    key: Option<Key>,
    /// 每次顯示或隱藏加一，過時的工作藉此放棄。
    generation: u64,
    window: Option<WindowHandle<Tip>>,
}

impl Global for Tooltip {}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .px_2()
            .bg(rgb(theme::BUTTON))
            .border_1()
            .border_color(rgb(theme::BUTTON_BORDER))
            .font(theme::font())
            .text_size(px(12.))
            .text_color(rgb(theme::TEXT))
            .child(div().min_w_0().truncate().child(self.0.clone()))
    }
}

/// 滑鼠停留時在項目下方顯示 `text`；離開或按下時收起。
pub fn tip<E: StatefulInteractiveElement>(
    element: E,
    owner: EntityId,
    key: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> E {
    let key: Key = (owner, key.into());
    let text: SharedString = text.into();
    element
        .on_hover(move |hovered, window, cx| {
            if *hovered {
                show(key.clone(), text.clone(), window, cx);
            } else if cx.default_global::<Tooltip>().key.as_ref() == Some(&key) {
                hide(cx);
            }
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| hide(cx))
}

/// 狀態列內容改變、項目可能消失時呼叫。
pub fn hide_owner(owner: EntityId, cx: &mut App) {
    let key = cx.default_global::<Tooltip>().key.as_ref();
    if key.is_some_and(|key| key.0 == owner) {
        hide(cx);
    }
}

fn hide(cx: &mut App) {
    let tooltip = cx.default_global::<Tooltip>();
    tooltip.generation += 1;
    tooltip.key = None;
    if let Some(handle) = tooltip.window.take() {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

fn show(key: Key, text: SharedString, window: &mut Window, cx: &mut App) {
    hide(cx);
    let Ok(bar) = popup::hwnd(window) else {
        return;
    };
    // 視窗標題可能含換行。
    let text = SharedString::from(text.replace(['\r', '\n'], " "));
    let run = TextRun {
        len: text.len(),
        font: theme::font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.clone(), px(12.), &[run], None);
    // 左右內距加外框。
    let width = (f32::from(line.width).ceil() + 20.).min(MAX_WIDTH) as i32;

    let tooltip = cx.default_global::<Tooltip>();
    tooltip.key = Some(key);
    let generation = tooltip.generation;
    cx.spawn(async move |cx| {
        let current = |cx: &mut App| cx.default_global::<Tooltip>().generation == generation;
        // 滑鼠仍在狀態列上時回傳位置。
        let over_bar = || {
            let (cursor, rect) = (window::cursor()?, window::rect_of(bar)?);
            let inside = (rect.left..rect.right).contains(&cursor.x)
                && (rect.top..rect.bottom).contains(&cursor.y);
            inside.then_some((cursor, rect))
        };

        cx.background_executor().timer(DELAY).await;
        if !cx.update(current) {
            return;
        }
        let Some((cursor, rect)) = over_bar() else {
            return;
        };
        let Ok(monitor) = monitors::at(cursor) else {
            return;
        };
        let target = popup::area(
            &monitor,
            cursor.x - scale(width, monitor.dpi) / 2,
            rect.bottom + scale(2, monitor.dpi),
            width,
            HEIGHT,
        );
        let opened = popup::open(
            &monitor,
            target,
            true,
            move |_, cx| cx.new(|_| Tip(text)),
            cx,
        )
        .await;
        let handle = match opened {
            Ok((handle, _)) => handle,
            Err(error) => {
                tracing::warn!("無法顯示滑鼠提示：{error:#}");
                return;
            }
        };
        if !cx.update(current) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            return;
        }
        cx.update(|cx| cx.default_global::<Tooltip>().window = Some(handle));
        // 離開事件可能遺失（例如狀態列被移除），定期確認，避免提示殘留。
        loop {
            cx.background_executor().timer(CHECK).await;
            if !cx.update(current) {
                return;
            }
            if over_bar().is_none() {
                cx.update(hide);
                return;
            }
        }
    })
    .detach();
}

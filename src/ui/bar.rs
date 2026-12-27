use gpui::{Context, Entity, SharedString, Window, div, prelude::*, px, rgb};

use super::theme;
use crate::state::{AppState, View};

pub struct Bar {
    pub(super) state: Entity<AppState>,
    pub(super) view: View,
    pub(super) dock_expanded: bool,
    pub(super) menu_open: bool,
}

impl Bar {
    pub fn new(
        device_name: SharedString,
        dock_expanded: bool,
        state: Entity<AppState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = state.read(cx).view(&device_name);
        // 只有本狀態列顯示的內容改變時才重繪。
        cx.observe(&state, move |bar, state, cx| {
            let view = state.read(cx).view(&device_name);
            if view != bar.view {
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
        }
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
            .child(div().min_w_0().truncate().children(self.view.title.clone()))
            .child(div().flex_1().flex().justify_end().child(self.right(cx)))
    }
}

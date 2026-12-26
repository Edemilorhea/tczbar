//! 目前工作區的視窗圖示。

use gpui::{Context, div, img, prelude::*, px, rgb, rgba};

use super::{bar::Bar, theme};
use crate::state::DockItem;

const ITEM: f32 = 28.;
const GAP: f32 = 4.;
const MAX_WIDTH: f32 = 352.;

impl Bar {
    pub(super) fn dock(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.view.dock.len();
        let chevron = if self.dock_expanded {
            "icons/chevron-left.svg"
        } else {
            "icons/chevron-right.svg"
        };
        let toggle = theme::button(rgb(theme::BUTTON), rgba(0))
            .id("dock-toggle")
            .child(theme::icon(chevron, theme::ICON))
            .child(count.to_string())
            .on_click(cx.listener(|bar, _, _, cx| {
                bar.dock_expanded = !bar.dock_expanded;
                cx.notify();
            }));

        // 明確的寬度：捲動容器沒有最小寬度，否則長標題會把它壓扁。
        let width = (count as f32 * (ITEM + GAP) - GAP).min(MAX_WIDTH);
        let rail = (self.dock_expanded && count > 0).then(|| {
            div()
                .id("dock")
                .w(px(width))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(GAP))
                // 只開水平捲動時，GPUI 會把垂直滾輪換成水平捲動。
                .overflow_x_scroll()
                .children(
                    self.view
                        .dock
                        .iter()
                        .enumerate()
                        .map(|(index, item)| self.dock_item(index, item)),
                )
        });

        div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .child(toggle)
            .children(rail)
    }

    fn dock_item(&self, index: usize, item: &DockItem) -> impl IntoElement + use<> {
        let border = if item.focused {
            rgb(theme::PRIMARY)
        } else {
            rgba(0)
        };
        let content = match &item.icon {
            Some(icon) => img(icon.clone())
                .size(px(16.))
                .grayscale(item.minimized)
                .into_any_element(),
            None => div().child(item.letter.clone()).into_any_element(),
        };
        let state = self.state.clone();
        let id = item.id.clone();

        theme::button(rgb(theme::BUTTON), border)
            .id(("window", index))
            .relative()
            .w(px(ITEM))
            .px_0()
            .when(item.minimized, |button| button.opacity(0.5))
            .child(content)
            .when(item.focused, |button| {
                button.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(3.))
                        .bg(rgb(theme::PRIMARY)),
                )
            })
            .on_click(move |_, _, cx| state.read(cx).activate(id.clone()))
    }
}

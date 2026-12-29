//! 目前工作區的視窗圖示。

use gpui::{Context, div, img, prelude::*, px, rgb, rgba};

use super::{bar::Bar, theme, tooltip};
use crate::state::DockItem;

const ITEM: f32 = 28.;
const GAP: f32 = 4.;
const MAX_WIDTH: f32 = 352.;
const DIVIDER: f32 = 1.;
/// 圖示區最多佔狀態列寬度的比例，小螢幕才留得下標題。
const MAX_SHARE: f32 = 0.2;

/// 圖示列的寬度；超出上限的圖示用滾輪捲動。
fn rail_width(count: usize, divided: bool, bar_width: f32) -> f32 {
    let divider = if divided { DIVIDER + GAP } else { 0. };
    let content = count as f32 * (ITEM + GAP) - GAP + divider;
    content.min(MAX_WIDTH).min(bar_width * MAX_SHARE).max(0.)
}

impl Bar {
    pub(super) fn dock(&self, bar_width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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

        let toggle = tooltip::tip(toggle, cx.entity_id(), "dock-toggle", "展開／收合視窗圖示");

        // 兩組都有視窗時，在第一個最小化視窗前放分隔線。
        let split = self
            .view
            .dock
            .iter()
            .position(|item| item.minimized)
            .filter(|&index| index > 0);
        // 明確的寬度：捲動容器沒有最小寬度，否則長標題會把它壓扁。
        let width = rail_width(count, split.is_some(), bar_width);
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
                .children(self.view.dock.iter().enumerate().flat_map(|(index, item)| {
                    let divider = (split == Some(index)).then(|| {
                        div()
                            .flex_none()
                            .w(px(DIVIDER))
                            .h(px(16.))
                            .bg(rgb(theme::BUTTON_BORDER))
                            .into_any_element()
                    });
                    let item = self.dock_item(index, item, cx).into_any_element();
                    divider.into_iter().chain([item])
                }))
        });

        div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .child(toggle)
            .children(rail)
    }

    fn dock_item(
        &self,
        index: usize,
        item: &DockItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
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

        let button = theme::button(rgb(theme::BUTTON), border)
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
            .on_click(move |_, _, cx| state.read(cx).activate(id.clone()));
        let key = format!("window-{}", item.id);
        tooltip::tip(button, cx.entity_id(), key, item.tooltip.clone())
    }
}

#[cfg(test)]
mod tests {
    // 不用 `super::*`：會帶入 gpui 的 `test` 巨集。
    use super::rail_width;

    #[test]
    fn limits_the_rail_width_by_content_and_bar_width() {
        assert_eq!(rail_width(3, false, 2752.), 92.);
        assert_eq!(rail_width(3, true, 2752.), 97.);
        assert_eq!(rail_width(20, false, 2752.), 352.);
        assert_eq!(rail_width(20, true, 2752.), 352.);
        assert_eq!(rail_width(20, false, 1280.), 256.);
        assert_eq!(rail_width(20, true, 1280.), 256.);
    }
}

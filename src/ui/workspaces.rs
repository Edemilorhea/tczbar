//! 左側：暫停、按鍵模式、平鋪方向、視窗狀態與工作區。

use gpui::{Context, FontWeight, div, prelude::*, px, rgb, rgba};

use super::{bar::Bar, theme, tooltip};

impl Bar {
    fn command_on_click(
        &self,
        command: String,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        let state = self.state.clone();
        move |_, _, cx| state.read(cx).command(command.clone())
    }

    /// 包住所有工作區的膠囊形外框。
    fn workspaces(&self) -> impl IntoElement + use<> {
        div()
            .h(px(28.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(4.))
            .rounded_full()
            .border_1()
            .border_color(rgb(theme::BORDER))
            .bg(rgb(theme::WORKSPACES_BACKGROUND))
            .children(
                self.view
                    .workspaces
                    .iter()
                    .enumerate()
                    .map(|(index, workspace)| {
                        let (background, border) = if workspace.has_focus {
                            (rgb(theme::PRIMARY), rgb(theme::PRIMARY_BORDER))
                        } else if workspace.is_displayed {
                            (rgba(0), rgb(theme::PRIMARY_BORDER))
                        } else {
                            (rgba(0), rgba(0))
                        };
                        let command = format!("command focus --workspace {}", workspace.name);
                        // 點擊範圍是外框的完整內高，不只中間的圓形。
                        div()
                            .id(("workspace", index))
                            .h_full()
                            .flex()
                            .items_center()
                            .on_click(self.command_on_click(command))
                            .child(
                                div()
                                    .h(px(18.))
                                    .min_w(px(18.))
                                    .px(px(4.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(border)
                                    .bg(background)
                                    .when(
                                        !workspace.has_focus && !workspace.is_displayed,
                                        |shape| shape.text_color(rgb(theme::TEXT_SECONDARY)),
                                    )
                                    .max_w(px(160.))
                                    .child(
                                        div().min_w_0().truncate().child(workspace.label.clone()),
                                    ),
                            )
                    }),
            )
    }

    pub(super) fn left(&self, bar_width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = &self.view;
        let button = || theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER));
        let row = div().flex().items_center().gap_2();
        if !view.connected {
            return row.child(
                div()
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child("GlazeWM 未連線"),
            );
        }

        row.when(view.paused, |row| {
            row.child(
                button()
                    .id("paused")
                    .child("PAUSED")
                    .on_click(self.command_on_click("command wm-toggle-pause".to_owned())),
            )
        })
        .children(
            view.binding_modes
                .iter()
                .map(|mode| button().child(mode.clone())),
        )
        .children(view.vertical.map(|vertical| {
            let name = if vertical {
                "icons/chevron-down.svg"
            } else {
                "icons/chevron-right.svg"
            };
            let direction = button()
                .id("direction")
                .child(theme::icon(name, theme::ICON))
                .on_click(self.command_on_click("command toggle-tiling-direction".to_owned()));
            tooltip::tip(direction, cx.entity_id(), "direction", "切換平鋪方向")
        }))
        .children(view.window_state.clone().map(|state| {
            theme::button(rgb(0x000000), rgb(0x000000))
                .font_weight(FontWeight::SEMIBOLD)
                .child(state)
        }))
        .when(!view.workspaces.is_empty(), |row| {
            row.child(self.workspaces())
        })
        .child(self.dock(bar_width, cx))
    }
}

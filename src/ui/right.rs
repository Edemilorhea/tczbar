//! 右側：CPU、記憶體、音量、時間與電源選單。

use gpui::{Context, ScrollEvent, div, prelude::*, px, rgb, rgba};

use super::{bar::Bar, settings, theme};
use crate::platform::power::{self, Action};

/// 百分比文字。
fn stat(name: &'static str, percent: u8) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(theme::icon(name, theme::ICON))
        .child(format!("{percent}%"))
}

impl Bar {
    pub(super) fn right(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = &self.view;
        let volume = view.volume.map(|volume| {
            let name = if volume.muted {
                "icons/volume-x.svg"
            } else {
                "icons/volume-2.svg"
            };
            stat(name, volume.percent)
                .id("volume")
                .h(px(28.))
                .on_click(cx.listener(|bar, _, _, cx| {
                    if let Some(audio) = &bar.state.read(cx).audio {
                        audio.toggle_mute();
                    }
                }))
                .on_scroll(cx.listener(|bar, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(20.)).y;
                    if delta != px(0.)
                        && let Some(audio) = &bar.state.read(cx).audio
                    {
                        audio.step(delta > px(0.));
                    }
                }))
        });

        div()
            .flex()
            .items_center()
            .gap_2()
            .children(view.cpu.map(|cpu| stat("icons/cpu.svg", cpu)))
            .children(
                view.memory
                    .map(|memory| stat("icons/memory-stick.svg", memory)),
            )
            .children(volume)
            .child(div().child(view.clock.clone()))
            .when(self.menu_open, |row| row.child(self.power_menu(cx)))
            .child(
                theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
                    .id("settings")
                    .child(theme::icon("icons/settings.svg", theme::ICON))
                    .on_click(cx.listener(|bar, _, window, cx| {
                        let display = window.display(cx).map(|display| display.id());
                        settings::open(display, bar.state.clone(), cx);
                    })),
            )
            .child(
                theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
                    .id("power")
                    .child(theme::icon("icons/power.svg", theme::DANGER))
                    .on_click(cx.listener(|bar, _, _, cx| {
                        bar.menu_open = !bar.menu_open;
                        cx.notify();
                    })),
            )
    }

    fn power_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let option = |id: &'static str, icon, color, label: &'static str, action: Action| {
            theme::button(rgba(0), rgba(0))
                .id(id)
                .child(theme::icon(icon, color))
                .child(label)
                .on_click(cx.listener(move |bar, _, _, cx| {
                    power::run(action);
                    // 排定關機後保留選單，讓「取消關機」就在旁邊。
                    bar.menu_open = matches!(action, Action::ShutdownInOneMinute);
                    cx.notify();
                }))
        };

        div()
            .flex()
            .items_center()
            .gap_1()
            .child(option(
                "shutdown",
                "icons/power.svg",
                theme::DANGER,
                "關機（1 分鐘）",
                Action::ShutdownInOneMinute,
            ))
            .child(option(
                "cancel",
                "icons/x.svg",
                theme::ICON,
                "取消關機",
                Action::CancelShutdown,
            ))
            .child(option(
                "sleep",
                "icons/moon.svg",
                theme::ICON,
                "睡眠",
                Action::Sleep,
            ))
            .child(option(
                "hibernate",
                "icons/snowflake.svg",
                theme::ICON,
                "休眠",
                Action::Hibernate,
            ))
    }
}

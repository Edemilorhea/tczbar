//! 右側：CPU、記憶體、音量、時間與電源選單。

use gpui::{Context, Div, ScrollEvent, Stateful, div, prelude::*, px, rgb, rgba};

use super::{bar::Bar, settings, shortcuts, switcher, theme, tooltip};
use crate::platform::{
    power::{self, Action},
    shell,
};

/// 百分比文字。
fn stat(name: &'static str, percent: u8) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(theme::icon(name, theme::ICON))
        .child(format!("{percent}%"))
}

/// 右側只有圖示的按鈕。
fn icon_button(id: &'static str, icon: &'static str, color: u32) -> Stateful<Div> {
    theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
        .id(id)
        .child(theme::icon(icon, color))
}

impl Bar {
    pub(super) fn right(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = &self.view;
        let owner = cx.entity_id();
        let volume = view.volume.map(|volume| {
            let name = if volume.muted {
                "icons/volume-x.svg"
            } else {
                "icons/volume-2.svg"
            };
            let volume = stat(name, volume.percent)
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
                }));
            tooltip::tip(volume, owner, "volume", "音量：點擊靜音，滾輪調整")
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
            .children((!view.launcher.is_empty()).then(|| {
                let launcher = view.launcher.clone();
                let button = icon_button("search", "icons/search.svg", theme::ICON)
                    .on_click(move |_, _, _| shell::open(launcher.clone()));
                tooltip::tip(button, owner, "search", "搜尋")
            }))
            .child(tooltip::tip(
                icon_button("switcher", "icons/list.svg", theme::ICON).on_click(cx.listener(
                    |bar, _, _, cx| {
                        let device = bar.device_name.to_string();
                        switcher::open(Some(device), bar.state.clone(), cx);
                    },
                )),
                owner,
                "switcher",
                "視窗選擇器",
            ))
            .child(tooltip::tip(
                icon_button("shortcuts", "icons/keyboard.svg", theme::ICON).on_click(
                    cx.listener(|bar, _, window, cx| shortcuts::open(&bar.device_name, window, cx)),
                ),
                owner,
                "shortcuts",
                "快速鍵說明",
            ))
            .child(tooltip::tip(
                icon_button("settings", "icons/settings.svg", theme::ICON).on_click(cx.listener(
                    |bar, _, window, cx| {
                        let display = window.display(cx).map(|display| display.id());
                        settings::open(display, bar.state.clone(), cx);
                    },
                )),
                owner,
                "settings",
                "設定",
            ))
            .child(tooltip::tip(
                icon_button("power", "icons/power.svg", theme::DANGER).on_click(cx.listener(
                    |bar, _, _, cx| {
                        bar.menu_open = !bar.menu_open;
                        cx.notify();
                    },
                )),
                owner,
                "power",
                "電源",
            ))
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

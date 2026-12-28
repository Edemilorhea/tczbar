//! 設定視窗。同時只有一個；關閉它不會結束程式。

use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, Entity, Global, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};

use super::theme;
use crate::{
    config::{self, Change, Config, Mode},
    state::AppState,
};

#[derive(Default)]
struct Open {
    window: Option<WindowHandle<SettingsView>>,
    opening: bool,
}

impl Global for Open {}

/// 開啟設定視窗，已開啟時帶到前面。`display` 是 `None` 時使用主螢幕。
pub fn open(display: Option<DisplayId>, state: Entity<AppState>, cx: &mut App) {
    let open = cx.default_global::<Open>();
    let (window, opening) = (open.window, open.opening);
    if opening
        || window.is_some_and(|window| {
            window
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        })
    {
        return;
    }
    cx.default_global::<Open>().opening = true;

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            display,
            size(px(440.), px(380.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("tczbar 設定".into()),
            ..Default::default()
        }),
        is_resizable: false,
        display_id: display,
        ..Default::default()
    };
    let task = cx.open_window(options, move |window, cx| {
        window.activate_window();
        cx.new(|cx| SettingsView::new(state, cx))
    });
    cx.spawn(async move |cx| {
        let window = task
            .await
            .inspect_err(|error| tracing::error!("無法開啟設定視窗：{error:#}"))
            .ok();
        cx.update(|cx| {
            *cx.default_global::<Open>() = Open {
                window,
                opening: false,
            };
        });
    })
    .detach();
}

struct SettingsView {
    state: Entity<AppState>,
    /// 檔案中的值。
    config: Config,
    error: Option<String>,
}

impl SettingsView {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let (config, error) = match config::read() {
            Ok(config) => (config, None),
            Err(error) => (state.read(cx).config, Some(error)),
        };
        Self {
            state,
            config,
            error,
        }
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        let mut changed = self.config;
        change.apply(&mut changed);
        // 點選目前的值不寫檔。
        if changed == self.config {
            return;
        }
        match config::save(change) {
            Ok(()) => {
                self.config = changed;
                self.error = None;
                self.state.update(cx, |app, cx| {
                    app.change(change);
                    cx.notify();
                });
            }
            Err(error) => {
                tracing::warn!("無法儲存設定：{error}");
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    fn row(
        &self,
        label: &'static str,
        choices: [(&'static str, Change); 2],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let buttons = choices.map(|(text, change)| {
            // 套用後沒有改變，代表就是目前的值。
            let mut changed = self.config;
            change.apply(&mut changed);
            let (background, border) = if changed == self.config {
                (theme::PRIMARY, theme::PRIMARY_BORDER)
            } else {
                (theme::BUTTON, theme::BUTTON_BORDER)
            };
            theme::button(rgb(background), rgb(border))
                .id(gpui::SharedString::from(format!("{label}-{text}")))
                .child(text)
                .on_click(cx.listener(move |view, _, _, cx| view.change(change, cx)))
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(label)
            .child(div().flex().gap_1().children(buttons))
    }

    fn toggle(
        &self,
        label: &'static str,
        change: fn(bool) -> Change,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.row(label, [("開", change(true)), ("關", change(false))], cx)
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = |change: fn(Mode) -> Change| {
            [
                ("GlazeWM 內建", change(Mode::Glazewm)),
                ("tczbar", change(Mode::Tczbar)),
            ]
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(rgb(theme::BACKGROUND))
            .font(theme::font())
            .text_size(px(13.))
            .text_color(rgb(theme::TEXT))
            .child(self.row("Alt+Z 放大", modes(Change::Zoom), cx))
            .child(self.row("Alt+F 全螢幕", modes(Change::Fullscreen), cx))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child("WinRust 0.8.9 會把 GlazeWM 內建全螢幕的視窗縮小。"),
            )
            .child(self.toggle("插回螢幕後搬回工作區", Change::RestoreWorkspaces, cx))
            .child(self.toggle("啟動時展開視窗圖示", Change::DockExpanded, cx))
            .child(self.toggle("顯示 CPU", Change::ShowCpu, cx))
            .child(self.toggle("顯示記憶體", Change::ShowMemory, cx))
            .child(self.toggle("顯示音量", Change::ShowVolume, cx))
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::DANGER))
                    .child(format!("設定檔沒有儲存：{error}"))
            }))
    }
}

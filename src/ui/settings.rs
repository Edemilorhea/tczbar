//! 設定視窗。同時只有一個；關閉它不會結束程式。

use std::path::PathBuf;

use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, Entity, Global, PathPromptOptions,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb,
    size,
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
            size(px(440.), px(560.)),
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
    /// 匯出、匯入、重設的結果與是否成功。
    status: Option<(String, bool)>,
    /// 重設要再按一次確認。
    confirm_reset: bool,
}

impl SettingsView {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let (config, error) = match config::read() {
            Ok(config) => (config, None),
            Err(error) => (state.read(cx).config.clone(), Some(error)),
        };
        Self {
            state,
            config,
            error,
            status: None,
            confirm_reset: false,
        }
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE").map_or_else(PathBuf::new, PathBuf::from);
        let chosen = cx.prompt_for_new_path(&home, Some("tczbar-config.toml"));
        cx.spawn(async move |view, cx| {
            let result = match chosen.await {
                Ok(Ok(Some(path))) => config::export(&path),
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => Err(format!("{error:#}")),
            };
            let _ = view.update(cx, |view, cx| {
                view.status = Some(match result {
                    Ok(()) => ("已匯出".to_owned(), true),
                    Err(error) => (format!("匯出失敗：{error}"), false),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("匯入".into()),
        });
        cx.spawn(async move |view, cx| {
            let result = match chosen.await {
                Ok(Ok(Some(paths))) => match paths.first() {
                    Some(path) => config::import(path),
                    None => return,
                },
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => Err(format!("{error:#}")),
            };
            let _ = view.update(cx, |view, cx| view.replaced("匯入", result, cx));
        })
        .detach();
    }

    /// 匯入或重設之後套用到執行中的狀態列。
    fn replaced(&mut self, action: &str, result: Result<Config, String>, cx: &mut Context<Self>) {
        self.status = Some(match result {
            Ok(config) => {
                self.config = config.clone();
                self.error = None;
                self.state.update(cx, |app, cx| {
                    app.replace_config(config);
                    cx.notify();
                });
                let note = "height、margin_top、dock_expanded 重新啟動 tczbar 後生效。";
                (format!("已{action}。{note}"), true)
            }
            Err(error) => {
                tracing::warn!("無法{action}設定");
                (format!("{action}失敗：{error}"), false)
            }
        });
        cx.notify();
    }

    fn button(
        &self,
        label: &'static str,
        action: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
            .id(label)
            .child(label)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.confirm_reset = false;
                action(view, cx);
                cx.notify();
            }))
    }

    fn file_actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = div().flex().items_center().gap_1();
        if self.confirm_reset {
            return row
                .child("確定重設為預設值？")
                .child(self.button(
                    "確定重設",
                    |view, cx| view.replaced("重設", config::reset(), cx),
                    cx,
                ))
                .child(self.button("取消", |_, _| {}, cx));
        }
        row.child(self.button("匯出設定", Self::export, cx))
            .child(self.button("匯入設定", Self::import, cx))
            .child(self.button("重設", |view, _| view.confirm_reset = true, cx))
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        let mut changed = self.config.clone();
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
            let mut changed = self.config.clone();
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
            .child(self.toggle("工作區顯示視窗名稱", Change::DynamicWorkspaceNames, cx))
            .child(self.file_actions(cx))
            .children(self.status.clone().map(|(message, success)| {
                let color = if success {
                    theme::SUCCESS
                } else {
                    theme::DANGER
                };
                div()
                    .text_size(px(11.))
                    .text_color(rgb(color))
                    .child(message)
            }))
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::DANGER))
                    .child(format!("設定檔沒有儲存：{error}"))
            }))
    }
}

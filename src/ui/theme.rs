//! 顏色、字型與圖示（IMPLEMENTATION.md 7.2）。

use std::borrow::Cow;

use gpui::{
    App, AssetSource, Div, Font, FontFallbacks, Rgba, SharedString, Svg, div, prelude::*, px, rgb,
    svg,
};

pub const BACKGROUND: u32 = 0x24282d;
/// 工作區外框的底色。
pub const WORKSPACES_BACKGROUND: u32 = 0x090b0f;
pub const BORDER: u32 = 0x343b47;
pub const BUTTON: u32 = 0x353b45;
pub const BUTTON_BORDER: u32 = 0x4e5663;
pub const PRIMARY: u32 = 0x5d7287;
pub const PRIMARY_BORDER: u32 = 0x718aa3;
pub const TEXT: u32 = 0xedeef0;
pub const TEXT_SECONDARY: u32 = 0xcaced4;
pub const ICON: u32 = 0xa9aeb8;
pub const DANGER: u32 = 0xbf616a;
pub const SUCCESS: u32 = 0xa3be8c;

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../../assets/", $path)) as &[u8])),*]
    };
}

const ICONS: &[(&str, &[u8])] = assets![
    "icons/check.svg",
    "icons/chevron-down.svg",
    "icons/chevron-left.svg",
    "icons/chevron-right.svg",
    "icons/copy.svg",
    "icons/corner-down-left.svg",
    "icons/cpu.svg",
    "icons/keyboard.svg",
    "icons/list.svg",
    "icons/maximize.svg",
    "icons/memory-stick.svg",
    "icons/minus.svg",
    "icons/moon.svg",
    "icons/picture-in-picture-2.svg",
    "icons/power.svg",
    "icons/search.svg",
    "icons/settings.svg",
    "icons/snowflake.svg",
    "icons/volume-2.svg",
    "icons/volume-x.svg",
    "icons/x.svg",
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|&(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|&(name, _)| name.into())
            .collect())
    }
}

/// 載入內嵌字型。失敗時文字改用系統的後備字型。
pub fn load_fonts(cx: &App) {
    let fonts = vec![
        Cow::Borrowed(&include_bytes!("../../assets/fonts/GeistMono-Regular.ttf")[..]),
        Cow::Borrowed(&include_bytes!("../../assets/fonts/GeistMono-SemiBold.ttf")[..]),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        tracing::warn!("無法載入內嵌字型：{error:#}");
    }
}

/// 英數字用 Geist Mono，中文用 Microsoft JhengHei UI。
pub fn font() -> Font {
    let mut font = gpui::font("Geist Mono");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Microsoft JhengHei UI".to_owned(),
    ]));
    font
}

pub fn icon(name: &'static str, color: u32) -> Svg {
    svg()
        .path(name)
        .size(px(14.))
        .flex_none()
        .text_color(rgb(color))
}

/// 高 28px 的按鈕外形。
pub fn button(background: Rgba, border: Rgba) -> Div {
    div()
        .h(px(28.))
        .min_w(px(28.))
        .px_2()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(background)
}

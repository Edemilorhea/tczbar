//! 快速鍵說明：內容來自目前的 GlazeWM 設定檔，可用搜尋框篩選。

use std::ops::Range;

use gpui::{
    App, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, FontWeight,
    KeyDownEvent, Pixels, Point, UTF16Selection, Window, canvas, div, prelude::*, px, rgb, rgba,
};

use super::{popup, theme};
use crate::{
    keymap::{self, CATEGORIES, Shortcut},
    platform::{monitors::scale, window},
};

const WIDTH: i32 = 680;
const HEIGHT: i32 = 620;

/// 開在指定螢幕的狀態列下方，水平靠近滑鼠所在的按鈕。
pub fn open(device: &str, bar: &Window, cx: &mut App) {
    let Some(monitor) = popup::monitor(Some(device)) else {
        tracing::warn!("找不到螢幕，無法開啟快速鍵說明");
        return;
    };
    let center = window::cursor().map_or(monitor.rect.right, |cursor| cursor.x);
    let bar_bottom = popup::hwnd(bar)
        .ok()
        .and_then(window::rect_of)
        .map_or(monitor.rect.top, |rect| rect.bottom);
    let target = popup::area(
        &monitor,
        center - scale(WIDTH, monitor.dpi) / 2,
        bar_bottom + scale(2, monitor.dpi),
        WIDTH,
        HEIGHT,
    );
    popup::open_single(
        monitor,
        target,
        |window, cx| cx.new(|cx| Guide::new(window, cx)),
        cx,
    );
}

struct Guide {
    shortcuts: Result<Vec<Shortcut>, String>,
    query: String,
    /// 輸入法組字中的範圍（位元組）。
    marked: Option<Range<usize>>,
    focus: FocusHandle,
    was_active: bool,
}

/// UTF-16 位置換成位元組位置。
fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (index, character) in text.char_indices() {
        if units >= utf16 {
            return index;
        }
        units += character.len_utf16();
    }
    text.len()
}

fn utf16_offset(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

impl Guide {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |view, window, _| {
            if window.is_window_active() {
                view.was_active = true;
            } else if view.was_active {
                window.remove_window();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            shortcuts: keymap::load(),
            query: String::new(),
            marked: None,
            focus,
            was_active: false,
        }
    }

    /// 輸入法指定的範圍、組字範圍，或字串結尾。
    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| {
                let end = byte_offset(&self.query, range.end);
                byte_offset(&self.query, range.start).min(end)..end
            })
            .or_else(|| self.marked.clone())
            .unwrap_or(self.query.len()..self.query.len())
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.marked = None;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "escape" => return window.remove_window(),
            "backspace" => {
                self.query.pop();
                self.marked = None;
            }
            "v" if keystroke.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.query.extend(text.chars().filter(|c| !c.is_control()));
                    self.marked = None;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn search_box(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let focus = self.focus.clone();
        // 輸入法只能在繪製階段登記。
        let input = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let text = if self.query.is_empty() {
            div()
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child("搜尋按鍵、動作或分類")
        } else {
            // 游標固定在結尾。
            div().child(format!("{}|", self.query))
        };
        div()
            .h(px(36.))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_lg()
            .border_1()
            .border_color(rgb(theme::BORDER))
            .bg(rgb(theme::BUTTON))
            .child(theme::icon("icons/search.svg", theme::ICON))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(text.truncate())
                    .child(input),
            )
            .children((!self.query.is_empty()).then(|| {
                div()
                    .id("clear")
                    .child(theme::icon("icons/x.svg", theme::ICON))
                    .on_click(cx.listener(|view, _, _, cx| view.clear(cx)))
            }))
    }

    /// 符合搜尋的項目，依分類分組。
    fn groups(&self) -> Vec<(&'static str, Vec<&Shortcut>)> {
        let Ok(shortcuts) = &self.shortcuts else {
            return Vec::new();
        };
        let query = self.query.trim().to_lowercase();
        CATEGORIES
            .iter()
            .enumerate()
            .filter_map(|(index, &category)| {
                let matches: Vec<&Shortcut> = shortcuts
                    .iter()
                    .filter(|shortcut| shortcut.category == index)
                    .filter(|shortcut| {
                        let keys = |separator| {
                            let sets = shortcut.keys.iter().map(|keys| keys.join(separator));
                            sets.collect::<Vec<_>>().join(" ")
                        };
                        [
                            category.to_owned(),
                            shortcut.action.clone(),
                            keys(" "),
                            keys(" + "),
                            keys("+"),
                        ]
                        .iter()
                        .any(|value| value.to_lowercase().contains(&query))
                    })
                    .collect();
                (!matches.is_empty()).then_some((category, matches))
            })
            .collect()
    }
}

fn keycaps(keys: &[Vec<String>]) -> impl IntoElement + use<> {
    let separator = |text: &'static str| div().text_color(rgb(theme::TEXT_SECONDARY)).child(text);
    let sets = keys.iter().enumerate().map(|(set, keys)| {
        let caps = keys.iter().enumerate().flat_map(|(index, key)| {
            let plus = (index > 0).then(|| separator("+").into_any_element());
            let cap = div()
                .px(px(6.))
                .rounded_sm()
                .border_1()
                .border_color(rgb(theme::BUTTON_BORDER))
                .bg(rgb(theme::BUTTON))
                .text_size(px(10.))
                .child(key.clone())
                .into_any_element();
            plus.into_iter().chain([cap])
        });
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .children((set > 0).then(|| separator("/")))
            .children(caps)
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(6.))
        .children(sets)
}

fn group(category: &'static str, shortcuts: &[&Shortcut]) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(rgb(theme::BORDER))
        .child(
            div()
                .h(px(32.))
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .bg(rgb(theme::BUTTON))
                .font_weight(FontWeight::SEMIBOLD)
                .child(category)
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .child(format!("{} 項", shortcuts.len())),
                ),
        )
        .children(shortcuts.iter().map(|shortcut| {
            div()
                .min_h(px(40.))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_3()
                .py(px(6.))
                .border_t_1()
                .border_color(rgb(theme::BORDER))
                .child(div().w(px(260.)).flex_none().child(shortcut.action.clone()))
                .child(keycaps(&shortcut.keys))
        }))
}

impl Render for Guide {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.shortcuts.as_ref().map_or(0, Vec::len);
        let header = div()
            .h(px(40.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .px_2()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(theme::icon("icons/keyboard.svg", theme::PRIMARY_BORDER))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("GlazeWM 快速鍵"),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .rounded_sm()
                            .bg(rgb(theme::BUTTON))
                            .text_size(px(10.))
                            .child(count.to_string()),
                    ),
            )
            .child(
                theme::button(rgba(0), rgba(0))
                    .id("close")
                    .child(theme::icon("icons/x.svg", theme::ICON))
                    .on_click(|_, window, _| window.remove_window()),
            );

        let list = div()
            .id("shortcuts")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll();
        let groups = self.groups();
        let list = match &self.shortcuts {
            Err(error) => list.text_color(rgb(theme::DANGER)).child(error.clone()),
            Ok(_) if groups.is_empty() => list
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child("找不到符合的快速鍵")
                .children((!self.query.is_empty()).then(|| {
                    theme::button(rgb(theme::BUTTON), rgb(theme::BUTTON_BORDER))
                        .id("clear-search")
                        .child("清除搜尋")
                        .on_click(cx.listener(|view, _, _, cx| view.clear(cx)))
                })),
            Ok(_) => list.children(
                groups
                    .iter()
                    .map(|(category, shortcuts)| group(category, shortcuts)),
            ),
        };

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .bg(rgb(theme::BACKGROUND))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .font(theme::font())
            .text_size(px(12.))
            .text_color(rgb(theme::TEXT))
            .child(header)
            .child(self.search_box(cx))
            .child(list)
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .text_size(px(11.))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child("輸入即可篩選")
                    .child("Esc 關閉"),
            )
    }
}

impl EntityInputHandler for Guide {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        Some(self.query[self.target(Some(range))].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = utf16_offset(&self.query, self.query.len());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let marked = self.marked.as_ref()?;
        Some(utf16_offset(&self.query, marked.start)..utf16_offset(&self.query, marked.end))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let target = self.target(range);
        self.query.replace_range(target, &text);
        self.marked = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.target(range);
        let start = target.start;
        self.query.replace_range(target, new_text);
        self.marked = (!new_text.is_empty()).then(|| start..start + new_text.len());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // 輸入法候選視窗放在搜尋框旁。
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

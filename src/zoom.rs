//! `tczbar zoom` 與 `tczbar fullscreen` 的目標範圍與判定，子命令與狀態列標籤共用。
//! 兩者在 GlazeWM 中都是範圍等於目標的浮動視窗。

use windows::Win32::Foundation::RECT;

use crate::platform::{
    frame,
    monitors::{Monitor, scale},
    window::Layout,
};

/// 判斷範圍相符的容許誤差（實體像素）。
const TOLERANCE: i32 = 4;
/// WinRust 0.8.9 會縮小長寬都比螢幕大 8 到 32 px 的視窗，所以外框高度最多多 7 px。
const MAX_OVERSIZE: i32 = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Enlarged {
    /// 填滿狀態列下方。
    Zoomed,
    /// 覆蓋整個螢幕，包含狀態列。
    Fullscreen,
}

pub fn target(
    kind: Enlarged,
    monitor: &Monitor,
    layout: Layout,
    handle: i64,
) -> windows::core::Result<RECT> {
    Ok(match kind {
        Enlarged::Zoomed => {
            let reserved = scale(layout.reserved(), monitor.dpi);
            below_bar(monitor.rect, monitor.work, reserved)
        }
        Enlarged::Fullscreen => cover(monitor.rect, frame::invisible_height(handle)?),
    })
}

/// 狀態列保留區以下、到工作區下緣的範圍。
fn below_bar(monitor: RECT, work: RECT, reserved: i32) -> RECT {
    RECT {
        left: work.left,
        top: work.top.max(monitor.top + reserved),
        right: work.right,
        bottom: work.bottom,
    }
}

/// 從螢幕上緣起的可見範圍。只縮高度，且不超過螢幕高度。
fn cover(monitor: RECT, invisible_height: i32) -> RECT {
    let excess = (invisible_height - MAX_OVERSIZE).max(0);
    RECT {
        bottom: monitor.bottom - excess,
        ..monitor
    }
}

pub fn is_close(a: RECT, b: RECT) -> bool {
    [
        a.left - b.left,
        a.top - b.top,
        a.right - b.right,
        a.bottom - b.bottom,
    ]
    .iter()
    .all(|difference| difference.abs() <= TOLERANCE)
}

/// 視窗目前屬於哪一種放大；一般視窗回傳 `None`。
pub fn classify(
    window: &str,
    rect: RECT,
    monitor: &Monitor,
    layout: Layout,
    handle: i64,
) -> Option<Enlarged> {
    [Enlarged::Fullscreen, Enlarged::Zoomed]
        .into_iter()
        .find(|&kind| {
            // 其他狀態不必量測。
            window == "floating"
                && target(kind, monitor, layout, handle).is_ok_and(|target| is_close(rect, target))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: RECT = RECT {
        left: -2560,
        top: -753,
        right: 0,
        bottom: 2127,
    };

    #[test]
    fn covers_the_monitor_within_the_outer_height_limit() {
        assert_eq!(cover(MONITOR, 0), MONITOR);
        for (border, gap) in [(8, 1), (9, 2)] {
            let target = cover(MONITOR, border);
            assert_eq!(
                target,
                RECT {
                    bottom: MONITOR.bottom - gap,
                    ..MONITOR
                }
            );
        }
    }

    #[test]
    fn tells_fullscreen_zoomed_and_floating_apart_on_a_monitor_with_negative_origin() {
        let fullscreen = cover(MONITOR, 9);
        // 150%：保留高度 40 換算為 60。
        let zoomed = below_bar(MONITOR, MONITOR, 60);
        assert_eq!(
            zoomed,
            RECT {
                top: -693,
                ..MONITOR
            }
        );
        assert!(!is_close(zoomed, fullscreen));
        let moved = RECT {
            left: zoomed.left + 100,
            right: zoomed.right + 100,
            ..zoomed
        };
        assert!(!is_close(moved, zoomed) && !is_close(moved, fullscreen));
    }
}

//! 視窗圖示（IMPLEMENTATION.md 7.3）。專用執行緒讀取，不可在 GPUI 主執行緒呼叫。

use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
        Graphics::Gdi::*,
        System::Threading::*,
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    },
    core::{PCWSTR, PWSTR},
};

const TIMEOUT_MS: u32 = 100;
const MAX_SIZE: i32 = 256;

/// HWND 對應的圖示；沒有圖示的視窗不在其中。
pub type Icons = HashMap<i64, Arc<RenderImage>>;

struct Cached {
    /// HWND 可能被重複使用。
    process: u32,
    icon: Option<Arc<RenderImage>>,
}

/// 傳入所有視窗的 HWND。圖示集合改變時呼叫 `publish`，回傳 `false` 時結束。
pub fn start(mut publish: impl FnMut(Icons) -> bool + Send + 'static) -> Sender<Vec<i64>> {
    let (sender, receiver) = mpsc::channel::<Vec<i64>>();
    thread::spawn(move || {
        let mut cache: HashMap<i64, Cached> = HashMap::new();
        let mut published = Icons::new();
        while let Ok(mut windows) = receiver.recv() {
            while let Ok(newer) = receiver.try_recv() {
                windows = newer;
            }
            cache.retain(|handle, _| windows.contains(handle));
            for handle in windows {
                let hwnd = HWND(handle as isize as *mut _);
                let mut process = 0;
                // SAFETY: 無效的 handle 只會回傳 0。
                unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
                // 新視窗可能稍後才設定圖示，沒讀到的在下次清單改變時再試。
                if cache
                    .get(&handle)
                    .is_none_or(|c| c.process != process || c.icon.is_none())
                {
                    let icon = load(hwnd, process);
                    cache.insert(handle, Cached { process, icon });
                }
            }
            let icons: Icons = cache
                .iter()
                .filter_map(|(&handle, cached)| Some((handle, cached.icon.clone()?)))
                .collect();
            if icons != published {
                published = icons.clone();
                if !publish(icons) {
                    return;
                }
            }
        }
    });
    sender
}

/// 先問視窗，再讀執行檔；都沒有時畫面顯示程式名稱首字。
fn load(hwnd: HWND, process: u32) -> Option<Arc<RenderImage>> {
    window_icon(hwnd)
        .and_then(render)
        .or_else(|| executable_icon(process))
}

/// 回傳的 icon 屬於該視窗，不可銷毀。
fn window_icon(hwnd: HWND) -> Option<HICON> {
    for kind in [ICON_BIG, ICON_SMALL2] {
        let mut result = 0usize;
        // SAFETY: 有逾時，沒有回應的視窗不會卡住。
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                TIMEOUT_MS,
                Some(&mut result),
            )
        };
        if sent.0 == 0 {
            break;
        }
        if result != 0 {
            return Some(HICON(result as *mut _));
        }
    }
    // SAFETY: 無效的 handle 只會回傳 0。
    let class = unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) };
    (class != 0).then_some(HICON(class as *mut _))
}

fn executable_icon(process: u32) -> Option<Arc<RenderImage>> {
    let mut path = [0u16; 1024];
    // SAFETY: 緩衝區長度隨指標傳入；handle 與 icon 在離開前釋放。
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut length = path.len() as u32;
        let queried = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        queried.ok()?;

        let mut icon = HICON::default();
        ExtractIconExW(PCWSTR(path.as_ptr()), 0, Some(&mut icon), None, 1);
        if icon.is_invalid() {
            return None;
        }
        let image = render(icon);
        let _ = DestroyIcon(icon);
        image
    }
}

fn render(icon: HICON) -> Option<Arc<RenderImage>> {
    let mut info = ICONINFO::default();
    // SAFETY: GetIconInfo 產生的兩個 bitmap 由本函式刪除。
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        let image = bgra(info.hbmColor, info.hbmMask);
        for bitmap in [info.hbmColor, info.hbmMask] {
            if !bitmap.is_invalid() {
                let _ = DeleteObject(bitmap.into());
            }
        }
        image
    }
}

/// GPUI 的 `RenderImage` 使用 BGRA，所以不需要交換色版。
fn bgra(color: HBITMAP, mask: HBITMAP) -> Option<Arc<RenderImage>> {
    if color.is_invalid() {
        return None;
    }
    let mut bitmap = BITMAP::default();
    // SAFETY: 大小與指標一致。
    let read = unsafe {
        GetObjectW(
            color.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bitmap).cast()),
        )
    };
    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    if read == 0 || !(1..=MAX_SIZE).contains(&width) || !(1..=MAX_SIZE).contains(&height) {
        return None;
    }

    let mut pixels = bits(color, width, height)?;
    // 舊式圖示沒有 alpha，改用遮罩（白色代表透明）。
    if pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        let mask = bits(mask, width, height)?;
        let masks = mask.as_chunks::<4>().0;
        for (pixel, mask) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(masks) {
            pixel[3] = if mask[0] == 0 { 255 } else { 0 };
        }
    }
    let image = RgbaImage::from_raw(width as u32, height as u32, pixels)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

/// 以由上到下的 32 位元讀出 bitmap。
fn bits(bitmap: HBITMAP, width: i32, height: i32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: 緩衝區大小符合上面指定的格式；DC 在離開前釋放。
    let lines = unsafe {
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        lines
    };
    (lines == height).then_some(pixels)
}

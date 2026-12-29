# tczbar 實作規格

tczbar 是 GlazeWM 專用的頂端狀態列，用 Rust 和 GPUI 開發，用來取代 Zebar。它不依賴 Windows Explorer 的停靠登記（AppBar），所以在 Windows Explorer 和 WinRust 下使用同一套做法。

專案資料夾為 `TCZBAR`。執行檔、GitHub 儲存庫與 Scoop 套件名稱都用小寫 `tczbar`。

## 1. 先看這裡

**使用情境：** 按下 `Ctrl+Alt+G`，GlazeWM 啟動，每個螢幕上方出現一條 tczbar。再按一次，GlazeWM 和 tczbar 都關閉，回到原生 Windows 操作。

**實作順序：**

1. M0：建立專案，做出每個螢幕一條的空白狀態列。
2. M1：接上 GlazeWM，顯示並切換工作區。
3. M2：補齊視窗圖示、系統資訊與電源選單。
4. M3：加入模式切換與視窗放大。
5. M4：發布到 Scoop。
6. M5：換掉 Zebar。

每個里程碑都有驗收條件。前一個里程碑通過後，才開始下一個。M5 之前不修改現有的 GlazeWM 與 Zebar 設定。

### 1.1 已確定的決定

| 項目 | 決定 | 理由 |
|---|---|---|
| 視窗管理器 | 沿用 GlazeWM 3.10.1 | 自製的相容性成本太高 |
| 介面框架 | GPUI 0.3.0，鎖定版本 | 尚未到 1.0，改版可能不相容 |
| 上方空間 | 由 GlazeWM 的 `outer_gap.top` 保留 `40px` | 不需要 Explorer |
| 停靠登記 | 不使用 `SHAppBarMessage` | WinRust 停掉 Explorer 後會登記失敗 |
| 發布 | GitHub Release 加 `Edemilorhea/scoop-bucket` | 與 `tcmux` 相同 |
| 授權 | MIT | 見 2.3 的 GPL 限制 |

### 1.2 第一版範圍

**包含：**

- 工作區編號、切換工作區。
- 目前工作區的視窗圖示，點擊後聚焦。
- 聚焦視窗的標題與狀態（`TILING`、`FLOATING`、`FULLSCREEN`、`MAXIMIZED`、`MINIMIZED`）。
- `PAUSED` 與按鍵模式標示、平鋪方向切換。
- CPU、記憶體、音量、日期與時間。
- 電源選單：1 分鐘後關機、睡眠、休眠。
- 開發模式與原生模式切換。

**之後加入：**

- 視窗選擇器：按鈕或 `tczbar switcher` 開啟，640×440，置中；列出該螢幕目前工作區的視窗。
- 快速鍵說明：讀取目前的 GlazeWM 設定檔，可搜尋，680×620。
- 滑鼠提示：另開不取得焦點、滑鼠穿透的小視窗（GPUI 內建提示限制在 36px 的狀態列內）。
- 標題區視窗控制：複製程式名稱、切換浮動、切換全螢幕。
- 動態工作區名稱、搜尋（啟動器）按鈕、設定匯出／匯入／重設。

**0.1.3 加入：** tczbar 自己的系統匣圖示與設定視窗（見 8.1）。

**不移植：** 天氣、媒體播放、其他程式的系統匣圖示、電池、腳本啟動器。這些是目前 Zebar 有、tczbar 不會有的功能。其他程式的系統匣圖示仍可在 WinRust 或 Windows 工作列使用。

## 2. 已知事實

### 2.1 已在這台電腦實測（2026-12-25）

測試環境為 Windows 組建 26300，加上 WinRust v0.8.9，Explorer 不是目前的殼層。

- `gpui 0.3.0` 無法用 Rust 1.99.1 編譯，錯誤是 `trim_prefix_suffix` 尚未穩定。用 nightly 1.102.0（2026-11-13）可以編譯。
- GPUI 官方儲存庫的 `rust-toolchain.toml` 指定 1.100.0。**本專案尚未用 1.100.0 試過，M0 的第一步就是確認它。**
- GPUI 的 `WindowKind::PopUp` 預設帶有置頂屬性和標題列外框，視窗會比指定範圍大。必須用 Win32 修正，做法見 4.1。
- 修正後，兩個螢幕的位置與縮放都正確，啟動時沒有搶走焦點：

| 螢幕 | 縮放 | 狀態列範圍（實體像素） |
|---|---|---|
| `\\.\DISPLAY2`，3440×1440，原點 (0, 0) | 125% | (0, 2) 至 (3440, 47) |
| `\\.\DISPLAY1`，2560×2880，原點 (-2560, -731) | 150% | (-2560, -728) 至 (0, -674) |

### 2.2 尚未驗證

| 項目 | 驗證時機 |
|---|---|
| 點擊狀態列時，原視窗是否保持焦點 | M0 |
| `show: false` 建立視窗，修正外框後再顯示 | M0 |
| 睡眠喚醒、拔插螢幕、變更縮放 | M1 |
| `set-floating` 的座標與尺寸單位 | M3 |
| 在 Windows Explorer 下執行 | M5，在另一台電腦測試 |

### 2.3 限制

- **原生最大化會蓋住 tczbar。** `outer_gap` 只影響平鋪視窗。tczbar 會自動修正最大化視窗（見 4.4），也可以用 `tczbar zoom` 放大視窗（見 6.2）。
- **不要改用 `SPI_SETWORKAREA`。** 從 WinRust 的原始碼可知，它的工作列也會設定工作區域，並在數值被改變時改回來。若與 `outer_gap` 併用，上方空間還會重複計算。
- **GlazeWM 採用 GPL-3.0。** 不要依賴或複製 `wm-common`、`wm-ipc-client`。請依第 5 節自行定義需要的 JSON 型別。

## 3. 專案架構

```text
GlazeWM (ws://127.0.0.1:6123)
   │ 事件                    ▲ 查詢與命令
   ▼                         │
事件執行緒 ──「需要更新」──▶ 查詢執行緒
                             │ Snapshot
系統資訊執行緒 ──────────────┤
                             ▼
                    GPUI 主執行緒（AppState）
                             │
                 每個螢幕一個 Bar 視窗
```

```text
tczbar/
├─ .github/workflows/release.yml
├─ assets/            字型、SVG 圖示與授權檔
├─ src/
│  ├─ main.rs         進入點
│  ├─ cli.rs          子命令、單一執行個體
│  ├─ config.rs       讀取 config.toml
│  ├─ state.rs        AppState 與畫面資料
│  ├─ glaze/
│  │  ├─ model.rs     IPC 的 JSON 型別
│  │  └─ client.rs    連線、訂閱、重新連線
│  ├─ platform/
│  │  ├─ window.rs    外框、位置、Z 順序
│  │  ├─ monitors.rs  列舉螢幕與縮放
│  │  ├─ icons.rs     視窗圖示與快取
│  │  ├─ stats.rs     CPU、記憶體
│  │  ├─ audio.rs     音量
│  │  └─ power.rs     關機、睡眠、休眠
│  └─ ui/             bar、workspaces、dock、right
├─ Cargo.toml
├─ Cargo.lock         必須提交
├─ rust-toolchain.toml
├─ LICENSE
└─ README.md
```

`rust-toolchain.toml`：

```toml
[toolchain]
channel = "1.100.0"
profile = "minimal"
components = ["rustfmt", "clippy"]
```

`Cargo.toml` 的起點：

```toml
[package]
name = "tczbar"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]
gpui = "=0.3.0"
gpui_platform = "=0.3.0"
raw-window-handle = "0.6"

[dependencies.windows]
version = "0.62"
features = [
    "Win32_Foundation",
    "Win32_Graphics_Gdi",
    "Win32_UI_HiDpi",
    "Win32_UI_WindowsAndMessaging",
]

[profile.release]
lto = true
codegen-units = 1
```

用 `cargo add` 加入 `serde`（含 `derive`）、`serde_json`、`toml`、`tungstenite`、`anyhow`、`tracing` 與 `tracing-subscriber`。其他 `windows` 功能在用到時再加。

## 4. 狀態列視窗

### 4.1 建立與修正

每個螢幕建立一個 GPUI 視窗，使用下列選項：

- `kind: WindowKind::PopUp`、`titlebar: None`、`focus: false`、`show: false`。
- `is_movable`、`is_resizable`、`is_minimizable` 都設為 `false`。
- `display_id` 設為對應的螢幕。

取得 HWND 後執行修正。下列呼叫已在原型驗證，DPI 改為動態取得：

```rust
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

/// 移除外框與置頂屬性，並以實體像素放到螢幕上緣。
unsafe fn place_bar(hwnd: HWND, monitor: HMONITOR) -> windows::core::Result<()> {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
        let scale = |v: i32| v * dpi as i32 / 96;
        let r = info.rcMonitor;

        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0)) | WS_POPUP.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = (ex & !WS_EX_WINDOWEDGE.0) | WS_EX_NOACTIVATE.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);

        SetWindowPos(
            hwnd,
            Some(HWND_NOTOPMOST),
            r.left,
            r.top + scale(2),
            r.right - r.left,
            scale(36),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
}
```

原型在視窗開啟 500 ms 後才執行修正。正式版應在顯示前修正，再用 `SW_SHOWNOACTIVATE` 顯示。如果這個順序無效，退回先顯示再修正。

### 4.2 位置與層級

- 上邊距 `2px` 加高度 `36px` 加下邊距 `2px`，合計 `40px`，都會乘上螢幕縮放。
- GlazeWM 已啟用 `scale_with_dpi`，所以 `outer_gap.top: '40px'` 會得到相同高度。
- 狀態列不置頂，讓全螢幕影片與遊戲能正常蓋過它。

### 4.3 螢幕變更

每秒用 `EnumDisplayMonitors` 比對螢幕的裝置名稱、範圍與 DPI：

- 新增螢幕時，建立狀態列。
- 移除螢幕時，關閉對應的狀態列。
- 範圍或 DPI 改變時，重新執行 `place_bar`。

用裝置名稱（例如 `\\.\DISPLAY1`）對應 GlazeWM 回傳的 `deviceName`。不要用座標或順序對應。

### 4.4 最大化視窗

視窗最大化時，tczbar 把它的上緣移到狀態列下方，讓狀態列保持可見：

- 只處理有 `WS_MAXIMIZE` 樣式、而且範圍蓋住狀態列的視窗。
- 不處理全螢幕視窗，也不處理使用者自行移到頂端的浮動視窗。
- 不可與 GlazeWM 反覆互相調整位置。同一個視窗在 2 秒內修正 3 次仍無效時，暫停 10 秒再試。系統拒絕移動的視窗（例如以系統管理員身分執行）則不再嘗試。

## 5. GlazeWM 連線

### 5.1 協定

連線到 `ws://127.0.0.1:6123`，以純文字傳送命令，回應為 JSON。

| 用途 | 傳送內容 |
|---|---|
| 訂閱全部事件 | `sub --events all` |
| 取得螢幕、工作區與視窗 | `query monitors` |
| 取得聚焦項目 | `query focused` |
| 取得暫停狀態、按鍵模式、平鋪方向 | `query paused`、`query binding-modes`、`query tiling-direction` |
| 切換工作區 | `command focus --workspace 1` |
| 聚焦視窗 | `command focus --container-id <ID>` |
| 還原最小化視窗 | `command --id <ID> toggle-minimized` |
| 切換平鋪方向 | `command toggle-tiling-direction` |
| 解除暫停 | `command wm-toggle-pause` |

命令回應與事件的格式：

```json
{"messageType":"client_response","clientMessage":"query paused","data":false,"error":null,"success":true}
```

```json
{"messageType":"event_subscription","data":{"eventType":"focus_changed","focusedContainer":{}},"error":null,"subscriptionId":"<UUID>","success":true}
```

用 `clientMessage` 判斷 `data` 的型別。JSON 型別要忽略未知欄位，並讓非必要欄位可為空值。

`query monitors` 回傳巢狀結構：螢幕 → 工作區 → 視窗或分割容器。需要的欄位如下：

- 螢幕：`id`、`deviceName`、`children`。
- 工作區：`id`、`name`、`displayName`、`hasFocus`、`isDisplayed`、`children`。
- 視窗：`id`、`handle`、`title`、`processName`、`hasFocus`、`state`、`prevState`。
- 分割容器：遞迴讀取 `children`。

### 5.2 更新方式

使用兩條連線：

1. **事件連線**只負責訂閱。收到事件後，通知查詢執行緒更新。
2. **查詢連線**依序傳送查詢與使用者命令。

查詢執行緒的規則：

- 合併 30 ms 內的更新通知，再查詢一次完整狀態。
- 每 250 ms 查詢一次 `query focused`。現有 Zebar 元件也這樣做，因為視窗狀態改變時不一定有事件。
- 每 2 秒查詢一次完整狀態，避免漏掉事件後畫面停在舊資料。
- 資料沒有改變時，不重繪。

### 5.3 連線中斷

- 每秒重新連線，連上後重新訂閱並查詢完整狀態。
- 中斷期間保留狀態列，工作區區塊顯示「GlazeWM 未連線」。
- 收到 `application_exiting` 時，tczbar 結束。
- 連線中斷超過 10 秒，且 `glazewm.exe` 不存在時，tczbar 結束。

### 5.4 不自動切換平鋪方向

視窗排列完全由 GlazeWM 和使用者的快速鍵決定。tczbar 只在使用者點擊方向按鈕時傳送 `command toggle-tiling-direction`。

2026-12-26 實測，連續開啟 4 個視窗時，目前的 Zebar 沒有切換方向，所以 tczbar 不需要接手這件事。

### 5.5 插回螢幕後搬回工作區

拔掉螢幕時，GlazeWM 會把該螢幕的工作區搬到其他螢幕，插回後不會搬回來。設定 `restore_workspaces = true` 後，由 tczbar 搬回。預設為 `false`。

- 只搬回因螢幕移除而被搬走的工作區。使用者自己搬動的工作區不處理。
- 用 `devicePath` 和 `hardwareId` 辨認螢幕，不用 `DISPLAY1` 這類名稱，因為換環境後同一個名稱可能是另一個螢幕。
- 原本的螢幕接回來時，搬回原本的螢幕。螢幕清單穩定 1 秒後才搬。
- 原本的螢幕沒有回來，但接上了新的螢幕時，搬到新的螢幕。螢幕清單穩定 3 秒後才搬，讓較晚亮起的原螢幕優先。
- 有多個新螢幕時，依左右順序分配。新螢幕較少時，多出來的工作區留在目前的螢幕。
- 工作區已經在新的螢幕上時，不再搬動。
- 搬完後，焦點回到原本聚焦的視窗。
- 記錄只保留在記憶體中，tczbar 結束後失效。

## 6. 命令列與模式切換

### 6.1 命令

| 命令 | 行為 |
|---|---|
| `tczbar` 或 `tczbar start` | 啟動狀態列。已在執行時直接結束 |
| `tczbar quit` | 結束執行中的 tczbar |
| `tczbar toggle` | 切換開發模式與原生模式 |
| `tczbar zoom` | 放大聚焦視窗，再執行一次就回到平鋪 |
| `tczbar fullscreen` | 讓聚焦視窗蓋住整個螢幕與狀態列，再執行一次就回到平鋪 |
| `tczbar switcher` | 觸發具名事件 `Local\tczbar-switcher`，由執行中的 tczbar 開啟視窗選擇器。沒有執行中的 tczbar 時直接成功結束 |
| `tczbar --version` | 顯示版本 |

- 用具名 mutex `Local\tczbar` 確保只有一個執行個體，用具名事件傳送結束要求。
- `switcher` 在觸發事件前呼叫 `AllowSetForegroundWindow`，讓選擇器取得鍵盤焦點。事件為自動重設。沒有更新到含此指令版本的電腦，不會開啟選擇器。
- 程式使用 `windows` 子系統，避免出現主控台視窗。執行 `--version` 時，先附加到父行程的主控台。

### 6.2 行為

**`toggle`：**

- `glazewm.exe` 執行中：執行 `glazewm command wm-exit`。GlazeWM 結束後，tczbar 依 5.3 結束。
- `glazewm.exe` 未執行：執行 `glazewm start`。GlazeWM 的 `startup_commands` 會啟動 tczbar。
- 不要強制終止 GlazeWM，否則其他工作區的視窗可能維持隱藏。

**`zoom` 與 `fullscreen` 的做法由設定決定，預設都是 `glazewm`：**

| 設定 | `glazewm`（預設） | `tczbar` |
|---|---|---|
| `zoom` | `toggle-fullscreen --maximized` | 下述的 `zoom` |
| `fullscreen` | `toggle-fullscreen` | 下述的 `fullscreen` |

以下說明設為 `tczbar` 時的行為。

**`zoom`：** 把聚焦視窗設為浮動，並填滿狀態列下方的空間。使用 `set-floating` 的 `--x-pos`、`--y-pos`、`--width`、`--height`。如果視窗已由 `zoom` 放大，執行 `set-tiling`。

放大後的視窗在 GlazeWM 中仍是浮動，但狀態列顯示 `MAXIMIZED`。

**`fullscreen`：** 把聚焦視窗設為浮動，並蓋住整個螢幕，包括狀態列。狀態列的狀態顯示為 `FULLSCREEN`。

- 不使用 GlazeWM 的 `toggle-fullscreen`。WinRust 0.8.9 會把長寬都比螢幕大 8 到 32 像素的有框視窗縮回去，GlazeWM 隨即離開全螢幕。WinRust 沒有關閉這項行為的設定。
- 視窗含隱形邊框的高度，最多只能比螢幕多 7 像素，所以底部會留下約 1 到 2 像素的縫。
- WinRust 修正後，可以改回 `toggle-fullscreen`。

**快速鍵：** `Ctrl+Alt+G` 由 PowerToys 鍵盤管理員設定，執行 `tczbar toggle`。GlazeWM 關閉後收不到自己的快速鍵，所以不能由 GlazeWM 設定。

## 7. 畫面

### 7.1 版面

```text
┌────────────────────────────────────────────────────────────────────────┐
│ [PAUSED][方向][TILING] 1 2 3 [›4] ▣▣▣   視窗標題   CPU MEM 音量 時間 ⏻ │
└────────────────────────────────────────────────────────────────────────┘
```

- 每條狀態列只顯示自己螢幕的工作區與視窗。
- 視窗標題置中。空間不足時截斷，不能蓋住左右兩側。
- 視窗圖示區可收合，最大寬度為狀態列寬度的 20%，且不超過 `352px`。超出時用滾輪捲動。
- 最小化視窗的圖示變淡，並排在開啟中的視窗後面。兩組都有視窗時，中間顯示一條細分隔線。點擊時先還原，再聚焦。
- 時間格式為 `週五 12/25 17:39`。

### 7.2 外觀

顏色取自目前的 Zebar 主題：

| 用途 | 色碼 |
|---|---|
| 背景（不透明，取自 Zebar 的實際畫面） | `#24282d` |
| 工作區外圈底色 | `#090b0f` |
| 邊框 | `#343b47` |
| 按鈕 | `#353b45` |
| 按鈕邊框 | `#4e5663` |
| 主要色、主要邊框 | `#5d7287`、`#718aa3` |
| 文字、次要文字 | `#edeef0`、`#caced4` |
| 圖示 | `#a9aeb8` |
| 成功、警告、危險 | `#a3be8c`、`#d08770`、`#bf616a` |

- 英數字使用 Geist Mono，中文使用 Microsoft JhengHei UI。內嵌字型時，一併附上授權檔。
- 介面圖示使用 Lucide 的 SVG，並附上授權檔。

### 7.3 資料來源

| 項目 | 做法 | 更新頻率 |
|---|---|---|
| CPU | `GetSystemTimes` 的兩次差值 | 2 秒 |
| 記憶體 | `GlobalMemoryStatusEx` | 2 秒 |
| 音量 | `IAudioEndpointVolume`。滾輪調整，點擊靜音 | 變更通知 |
| 時間 | `GetLocalTime` | 對齊每分鐘開始 |
| 視窗圖示 | 先用 `WM_GETICON`，再讀執行檔圖示，最後顯示程式名稱首字 | 依 HWND 快取 |

`WM_GETICON` 必須用 `SendMessageTimeoutW` 傳送，避免沒有回應的程式卡住 tczbar。圖示不可在 GPUI 主執行緒讀取。

### 7.4 電源選單

點擊電源按鈕後，在狀態列內展開三個選項，不另開視窗：

- 關機（1 分鐘）：`shutdown /s /t 60`。展開期間提供「取消關機」，執行 `shutdown /a`。
- 睡眠：`SetSuspendState`。
- 休眠：`shutdown /h`，需要 Windows 已啟用休眠。

現有的 `SleepHelper.exe` 靠模擬 `Win+X` 選單進入睡眠，在 WinRust 下未必有效，所以不沿用。若 `SetSuspendState` 在這台電腦不能正確睡眠，再另外處理。

## 8. 設定與記錄

設定檔為 `%USERPROFILE%/.config/tczbar/config.toml`。檔案不存在時使用預設值，不自動建立。

```toml
height = 36
margin_top = 2
dock_expanded = false
restore_workspaces = false
zoom = "glazewm"
fullscreen = "glazewm"
show_cpu = true
show_memory = true
show_volume = true
dynamic_workspace_names = false
launcher = ""
```

- 設定檔有錯誤時，使用預設值並寫入記錄檔，不可導致無法啟動。
- 直接修改檔案後，重新啟動 tczbar 才會生效。`zoom` 與 `fullscreen` 例外，下次按鍵就生效。從設定視窗修改時，見 8.1。
- 如果改變 `height` 或 `margin_top`，也要調整 GlazeWM 的 `outer_gap.top`。
- 記錄檔為 `%LOCALAPPDATA%/tczbar/tczbar.log`。超過 1 MB 時，只保留前一份。
- 記錄檔不可寫入視窗標題，因為標題可能含有私人內容。

### 8.1 系統匣與設定視窗

- 系統匣圖示的右鍵選單有「設定」「重新啟動 tczbar」「結束 tczbar」。工作列重新啟動後，要重新加入圖示。
- 狀態列右側的齒輪按鈕開啟同一個設定視窗。同時只有一個設定視窗。
- 可切換 `zoom`、`fullscreen`、`restore_workspaces`、`dock_expanded`、`show_cpu`、`show_memory`、`show_volume`、`dynamic_workspace_names`。`launcher` 只能編輯檔案。
- 匯出設定檔原文（沒有檔案時寫出預設值）；匯入前用同一套解析驗證；重設要二次確認。
- 匯入與重設前備份為 `config.toml.bak`（不覆蓋舊備份，依序加數字），備份失敗就中止；以暫存檔改名寫入。`height`、`margin_top`、`dock_expanded` 重新啟動後生效。
- 修改後立即存檔並生效。`dock_expanded` 只在下次啟動時生效。
- 存檔時保留其他設定與註解。設定檔無法解析時不覆寫，並在視窗顯示錯誤。
- 不提供按鍵組合與狀態列高度，因為兩者都要和 GlazeWM 設定一起修改。

## 9. 里程碑與驗收

### M0：視窗

1. 建立專案，用 Rust 1.100.0 編譯。如果失敗，改試 1.101.0，並更新 `rust-toolchain.toml`。
2. 每個螢幕顯示一條狀態列，左右各有一段文字和一個測試按鈕。

**驗收：**

- [ ] 兩個螢幕的狀態列都橫跨整個寬度，沒有外框，也沒有偏移。
- [ ] 啟動 tczbar 和點擊按鈕後，原視窗仍有焦點。
- [ ] 全螢幕影片會蓋過狀態列。
- [ ] 狀態列不出現在工作列和 `Alt+Tab`。

**停止條件：** 如果點擊時無法保留焦點，或混合縮放無法修正，停止使用 GPUI，改用 Direct2D 和 DirectWrite 繪圖。`platform/` 與 `glaze/` 可以沿用。

### M1：工作區

測試期間先暫時關閉 Zebar，不修改設定檔。

- [ ] 切換工作區後，畫面在 100 ms 內更新。
- [ ] 每條狀態列只顯示自己螢幕的工作區。
- [ ] 重新啟動 GlazeWM 後，tczbar 會自動重新連線。
- [ ] 拔插螢幕、變更縮放、睡眠喚醒後，5 秒內回到正確位置。
- [ ] 在兩個螢幕最大化視窗時，狀態列都保持可見；全螢幕影片仍會蓋過狀態列。
- [ ] `glaze/model.rs` 有單元測試，使用移除私人標題的 `query monitors` 範例。

### M2：完整功能

- [ ] 1.2 列出的項目全部可用，模式切換除外。
- [ ] 與目前的 Zebar 並排截圖，配色、間距與字級相近。
- [ ] 連續開啟 4 個視窗，tczbar 不會自行改變平鋪方向，排列與 Zebar 相同。
- [ ] 閒置 5 分鐘的平均 CPU 低於 1%，發行版的工作集低於 100 MB。
- [ ] 某個程式沒有回應時，tczbar 仍可操作。

### M3：模式切換

- [ ] 連續執行 `tczbar toggle` 10 次，沒有殘留的 tczbar 或 GlazeWM 行程。
- [ ] 切回原生模式後，所有工作區的視窗都看得到。
- [ ] `tczbar zoom` 在兩個螢幕都不會蓋住狀態列。

### M4：Scoop

- [ ] 依第 10 節安裝、更新、解除安裝都成功。

### M5：換掉 Zebar

- [ ] 依第 11 節切換後，連續使用 3 天沒有需要手動修復的問題。
- [ ] 在使用 Windows Explorer 的另一台電腦通過 M0 與 M1 的驗收。

## 10. 發布到 Scoop

### 10.1 前置條件

- GitHub 儲存庫 `Edemilorhea/tczbar` 必須公開。Scoop 無法直接下載私人儲存庫的發行檔。
- 版本號使用 `0.1.0` 格式，Git 標籤為 `v0.1.0`，並與 `Cargo.toml` 相同。

### 10.2 發行流程

`.github/workflows/release.yml`：

```yaml
name: Release

on:
  push:
    tags: ["v*"]

permissions:
  contents: write

jobs:
  release:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v7

      - name: Check version
        shell: pwsh
        run: |
          $version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
          if ("v$version" -ne $env:GITHUB_REF_NAME) { throw "Tag does not match Cargo.toml: $version" }

      - name: Test and build
        shell: pwsh
        run: |
          cargo test --locked
          if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
          cargo build --release --locked
          if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

      - name: Package and publish
        shell: pwsh
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          $zip = "tczbar-$($env:GITHUB_REF_NAME.Substring(1))-x64.zip"
          Compress-Archive -Path target/release/tczbar.exe, LICENSE, README.md -DestinationPath $zip
          $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
          "$hash  $zip" | Set-Content "$zip.sha256"
          gh release create $env:GITHUB_REF_NAME $zip "$zip.sha256" --generate-notes
```

如果有內嵌字型或圖示，把它們的授權檔也放進壓縮檔。

### 10.3 Scoop 資訊清單

在 `Edemilorhea/scoop-bucket` 新增 `bucket/tczbar.json`：

```json
{
    "version": "0.1.0",
    "description": "Top status bar for GlazeWM that works with or without Windows Explorer",
    "homepage": "https://github.com/Edemilorhea/tczbar",
    "license": "MIT",
    "architecture": {
        "64bit": {
            "url": "https://github.com/Edemilorhea/tczbar/releases/download/v0.1.0/tczbar-0.1.0-x64.zip",
            "hash": "<發行檔的 SHA256>"
        }
    },
    "bin": "tczbar.exe",
    "checkver": "github",
    "autoupdate": {
        "architecture": {
            "64bit": {
                "url": "https://github.com/Edemilorhea/tczbar/releases/download/v$version/tczbar-$version-x64.zip",
                "hash": {
                    "url": "$url.sha256"
                }
            }
        }
    }
}
```

第一次發布時，把 `<發行檔的 SHA256>` 換成 `.sha256` 檔案裡的值。

### 10.4 每次發布

1. 更新 `Cargo.toml` 的版本，執行 `cargo check` 更新 `Cargo.lock`，然後提交。
2. 建立並推送標籤，例如 `v0.1.1`。
   預期結果：GitHub Release 出現 `.zip` 和 `.sha256`。
3. 在 `scoop-bucket` 的本機儲存庫根目錄更新資訊清單：

   ```powershell
   & "$(scoop prefix scoop)/bin/checkver.ps1" -App tczbar -Dir ./bucket -Update
   ```

   預期結果：`bucket/tczbar.json` 的 `version`、`url` 和 `hash` 都已更新。
4. 檢查差異，然後提交並推送。
5. 測試更新：

   ```powershell
   tczbar quit
   scoop update
   scoop update tczbar
   tczbar --version
   ```

更新前必須先結束 tczbar，因為 Windows 不允許覆寫執行中的執行檔。

第一次安裝：

```powershell
scoop bucket add edemilorhea https://github.com/Edemilorhea/scoop-bucket
scoop install edemilorhea/tczbar
```

## 11. 換掉 Zebar

GlazeWM 設定由 chezmoi 管理，兩台電腦共用。**兩台都裝好 tczbar 之後才能套用**，否則沒有 tczbar 的電腦會失去狀態列。

修改 `dot_glzr/glazewm/config.yaml.tmpl`：

| 設定 | 修改 |
|---|---|
| `startup_commands` | 改為 `shell-exec --hide-window tczbar start` |
| `shutdown_commands` | 改為 `shell-exec --hide-window tczbar quit` |
| `gaps.outer_gap.top` | `0px` 改為 `40px` |
| `window_rules` | 新增規則，忽略 `window_process: { equals: 'tczbar' }` |
| `alt+z` | 改為執行 `tczbar zoom` |
| `alt+f` | 改為執行 `tczbar fullscreen` |
| `alt+shift+w` | 移除，或改為重新啟動 tczbar |
| `alt+shift+g` | 改為執行 `shell-exec --hide-window tczbar switcher` |

**`alt+shift+g` 不可保留原本的做法：** 它會進入 `window-switcher` 按鍵模式，由 Zebar 開啟選擇器。沒有 Zebar 時，畫面不會出現選擇器，其他快速鍵卻會停用，直到按下 `Esc`。改用 `tczbar switcher`，不使用按鍵模式。沒有更新到含此指令版本的電腦，不會開啟選擇器。

切換步驟：

1. 在兩台電腦安裝 tczbar。
2. 修改 chezmoi 來源檔並套用。
3. 在 PowerToys 設定 `Ctrl+Alt+G`。
4. 執行 `tczbar toggle` 兩次，讓 GlazeWM 重新啟動。
5. 確認沒有 `zebar.exe` 行程，而且兩個螢幕都有 tczbar。

**退回方式：** 還原 `config.yaml.tmpl` 並套用。在 WinRust 下退回 Zebar 時，仍要關閉 `dockToEdge` 並保留 `40px` 間距，否則 Zebar 一樣無法停靠。M5 通過前，不要移除 Zebar 或它的設定。

## 12. 給實作代理的規則

- 依里程碑順序實作。每個里程碑完成後，回報驗收結果，未測試的項目要寫明。
- 不升級 GPUI，除非使用者要求。
- 不加入 1.2 以外的功能。
- 所有 `unsafe` 集中在 `platform/`。
- 建立 GitHub 儲存庫、推送標籤、修改 `scoop-bucket` 或 chezmoi 前，先取得使用者同意。
- 測試時只結束自己啟動的行程，不強制終止 GlazeWM。

## 13. 參考資料

- [GPUI](https://github.com/zed-industries/gpui)
- [GlazeWM 3.10.1](https://github.com/glzr-io/glazewm/tree/v3.10.1)
- [Scoop 資訊清單說明](https://github.com/ScoopInstaller/Scoop/wiki/App-Manifests)
- 目前的 Zebar 介面原始碼：`~/.glzr/zebar/overline-TC/custom-src`

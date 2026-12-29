# tczbar

GlazeWM 專用的頂端狀態列，用 Rust 和 GPUI 開發。它不使用 Windows 的停靠登記（AppBar），上方空間由 GlazeWM 保留。

每個螢幕各有一條狀態列，內容包括：

- 工作區、目前工作區的視窗圖示、聚焦視窗的標題與狀態
- 暫停、按鍵模式、平鋪方向
- CPU、記憶體、音量、日期與時間
- 電源選單：1 分鐘後關機、取消關機、睡眠、休眠
- 視窗選擇器：清單圖示按鈕或 `tczbar switcher`。最小化的視窗排在前面；`↑` `↓` 或 `K` `J` 選擇，`Home`、`End` 跳到頭尾，`Enter` 或點擊開啟，`Esc` 關閉
- 快速鍵說明：鍵盤圖示按鈕。每次開啟時讀取目前的 GlazeWM 設定檔（環境變數 `GLAZEWM_CONFIG_PATH`，否則 `%USERPROFILE%/.glzr/glazewm/config.yaml`），可搜尋
- 視窗圖示與只有圖示的按鈕有滑鼠提示
- 點擊置中的標題，展開「複製程式名稱」「切換浮動」「切換全螢幕」三個按鈕
- 可讓工作區標籤帶上視窗名稱（設定 `dynamic_workspace_names`）
- 可設定搜尋按鈕開啟你的啟動器（設定 `launcher`）

## 需求

- 64 位元 Windows
- [GlazeWM](https://github.com/glzr-io/glazewm) 3.10.1，`glazewm` 必須在 `PATH` 中

## 安裝

```powershell
scoop bucket add edemilorhea https://github.com/Edemilorhea/scoop-bucket
scoop install edemilorhea/tczbar
```

更新前先結束 tczbar，因為 Windows 不允許覆寫執行中的執行檔：

```powershell
tczbar quit
scoop update
scoop update tczbar
```

## 指令

| 指令 | 行為 |
|---|---|
| `tczbar` 或 `tczbar start` | 啟動狀態列。已在執行時直接結束 |
| `tczbar quit` | 結束執行中的 tczbar |
| `tczbar toggle` | GlazeWM 執行中就結束它，否則啟動它 |
| `tczbar zoom` | 放大聚焦視窗，再執行一次回復。做法由設定 `zoom` 決定 |
| `tczbar fullscreen` | 讓聚焦視窗全螢幕，再執行一次回復。做法由設定 `fullscreen` 決定 |
| `tczbar switcher` | 要求執行中的 tczbar 開啟視窗選擇器，開在聚焦工作區的螢幕。沒有執行中的 tczbar 時什麼都不做 |
| `tczbar --version` | 顯示版本 |

沒有更新到含 `switcher` 指令版本的電腦，按下綁定的快速鍵不會開啟選擇器。

`toggle` 不會強制終止 GlazeWM。GlazeWM 結束後，仍被隱藏的視窗會由 tczbar 顯示出來。

`zoom` 與 `fullscreen` 有兩種做法：

| 值 | `tczbar zoom` | `tczbar fullscreen` |
|---|---|---|
| `glazewm`（預設） | GlazeWM 的 `toggle-fullscreen --maximized` | GlazeWM 的 `toggle-fullscreen` |
| `tczbar` | 浮動視窗填滿狀態列下方，再執行一次回到平鋪 | 浮動視窗覆蓋整個螢幕（包含狀態列），再執行一次回到平鋪 |

WinRust 0.8.9 會把 GlazeWM 內建全螢幕的視窗縮小。遇到這個問題時，把 `fullscreen` 改為 `tczbar`。

## 系統匣與設定視窗

tczbar 在系統匣有自己的圖示。右鍵選單有「設定」、「重新啟動 tczbar」、「結束 tczbar」；按兩下開啟設定視窗。每條狀態列右端的齒輪按鈕開啟同一個設定視窗。

設定視窗的修改會立即寫入設定檔並套用。`dock_expanded` 在下次啟動時生效。

設定視窗也可以匯出、匯入與重設設定：

- 匯出：把目前設定檔的原文存到你選的檔案；沒有設定檔時寫出預設值。
- 匯入：先驗證內容，有錯誤時顯示訊息且不做任何修改。
- 重設：再按一次確認後寫回預設值。
- 匯入與重設前，原設定檔會備份為同資料夾的 `config.toml.bak`（已存在時用 `.bak1`、`.bak2`……），備份失敗就中止。
- 匯入或重設後立即套用；`height`、`margin_top`、`dock_expanded` 要重新啟動 tczbar。

## 設定

設定檔是 `%USERPROFILE%/.config/tczbar/config.toml`。檔案不存在時使用預設值。直接編輯檔案後要重新啟動 tczbar；`zoom` 與 `fullscreen` 在下次按鍵時生效。`height` 與 `margin_top` 只能編輯檔案修改。

| 鍵 | 預設值 | 說明 |
|---|---|---|
| `zoom` | `"glazewm"` | `"glazewm"` 或 `"tczbar"` |
| `fullscreen` | `"glazewm"` | `"glazewm"` 或 `"tczbar"` |
| `height` | `36` | 狀態列高度，24 到 200 |
| `margin_top` | `2` | 上邊距，0 到 100 |
| `dock_expanded` | `false` | 啟動時展開視窗圖示區 |
| `show_cpu` | `true` | 顯示 CPU |
| `show_memory` | `true` | 顯示記憶體 |
| `show_volume` | `true` | 顯示音量 |
| `restore_workspaces` | `false` | 接回螢幕後，把工作區搬回原本的螢幕 |
| `dynamic_workspace_names` | `false` | 工作區有視窗時，標籤後面加上第一個視窗的名稱（標題最後一段 `-` 或 `—` 之後的文字），例如 `1 Chrome` |
| `launcher` | `""` | 搜尋按鈕開啟的啟動器：執行檔、`.lnk` 或 URI。空字串不顯示按鈕。只能編輯檔案修改，重新啟動後生效。Windows 路徑用單引號字串，例如 `'C:\Tools\launcher.lnk'` |

`restore_workspaces` 只搬回因拔掉螢幕而被 GlazeWM 移走、且仍有視窗的工作區；原本的螢幕沒有接回、但接上其他螢幕時，依左右順序搬到新螢幕。紀錄只存在記憶體中，tczbar 重新啟動後失效。

GlazeWM 的 `gaps.outer_gap.top` 要等於 `margin_top + height + 2`（預設 `40px`）。改了 `height` 或 `margin_top`，也要一起修改它。

設定檔有錯誤時，tczbar 使用預設值。記錄檔是 `%LOCALAPPDATA%/tczbar/tczbar.log`，不含視窗標題。

## GlazeWM 設定範例

| 設定 | 值 |
|---|---|
| `startup_commands` | `shell-exec --hide-window tczbar start` |
| `shutdown_commands` | `shell-exec --hide-window tczbar quit` |
| `gaps.outer_gap.top` | `40px` |
| `window_rules` | 忽略 `window_process: { equals: 'tczbar' }` |
| 按鍵綁定（例如 `alt+z`） | `shell-exec --hide-window tczbar zoom` |
| 按鍵綁定（例如 `alt+f`） | `shell-exec --hide-window tczbar fullscreen` |
| 按鍵綁定（例如 `alt+shift+g`） | `shell-exec --hide-window tczbar switcher` |

視窗選擇器不使用 GlazeWM 的按鍵模式。沒有更新到含 `switcher` 指令版本的電腦，不會開啟選擇器。

GlazeWM 結束後收不到自己的快速鍵。要用快速鍵執行 `tczbar toggle`，請用其他工具設定，例如 PowerToys 鍵盤管理員。

## 已知限制

- 原生最大化的視窗會自動移到狀態列下方。以系統管理員身分執行的視窗無法移動。
- 強制終止 tczbar 時，被移動過的最大化視窗不會還原。
- 解除視窗隱藏使用 Windows 沒有公開文件的介面，Windows 更新後可能失效。失敗時只寫入記錄檔。
- `restore_workspaces` 只通過單元測試，尚未實際拔插螢幕驗證。
- 電源選單的關機、睡眠與休眠尚未實測。
- 不支援高 DPI 的舊程式，平鋪時可能會蓋住狀態列。這是 GlazeWM 的定位問題。
- `fullscreen = "tczbar"` 時，視窗下緣可能留 1 到 2 px 空隙：WinRust 會縮小比螢幕大太多的視窗，因此高度要扣掉看不見的邊框。
- 不顯示其他程式的系統匣圖示，也沒有天氣、媒體播放與電池資訊。

## 從原始碼建置

需要 `rustup`。版本由 `rust-toolchain.toml` 指定。

```powershell
cargo build --release
```

執行檔位於 `target/release/tczbar.exe`。

## 授權

- tczbar：MIT，見 `LICENSE`
- Geist Mono 字型：SIL Open Font License 1.1，見 `assets/fonts/OFL.txt`
- Lucide 圖示：見 `assets/icons/LICENSE`

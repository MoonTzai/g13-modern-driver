<div align="center">

# Logitech G13 Modern Dual-Mode Driver

**Modern Windows 11 Open-Source Driver, 12px CJK LCD Suite, Synced Lyrics & RP2040 Hardware Bridge**

[中文说明](#中文说明) · [English Documentation](#english-documentation) · [Releases](https://github.com/MoonTzai/g13-modern-driver/releases)

</div>

---

<a id="中文说明"></a>
## 中文说明

专为 Windows 11 打造的罗技 G13 现代化开源驱动、中文 12px 点阵 LCD 副屏与硬件桥接套件。采用 **「模式 1（零驱动原生 HID / WinUSB）+ 模式 2（RP2040 硬件桥接）」双模融合架构**，可与官方 LGS（例如 **G710** `046D:C24D`）零冲突共存。

### 11 大 LCD 副屏页面（侧栏支持逐页独立开关）

| 页码 | 页面名称 | 功能亮点 |
| :---: | :--- | :--- |
| **01** | **键位 HUD** | 中文 12px 键位短标签（支持独立键帽框 / 满宽紧凑 2 样式）、按 **`BD`** 切换查看 `G1–G14` / `G15–G22 + 拇指键`、OW2 `1:1` 竞技锁、《光·遇》M3 专属 3×5 琴盘 |
| **02** | **音乐歌词（SMTC）** | 通用支持网易云/QQ 音乐/Spotify/Apple Music/PotPlayer/浏览器网页播放器；**12px 反白顶栏显示真实中/英文歌名 + `MM:SS/MM:SS` 完整时长**；自动联网拉取 LRC 同步歌词（`LRCLIB` → `网易云` 回退缓存），支持**「当前+下句预告」与「上句+当前」**两种排版（长句自动折行静止显示） |
| **03** | **万年历 & 当地天气** | 主动定位或手动检索全球中英文城市（Open-Meteo 免 API Key，WinHTTP 自动继承系统代理）；离线 1900–2100 精准历法引擎（中国农历/干支节气、日本和历、泰国佛历、伊斯兰历、公历 ISO 周数）+ 14×14 手绘天气图标 |
| **04** | **系统与温控监控** | 零内核驱动、兼容 Win11 HVCI 与反作弊：CPU 占用/60 秒波形图、内存占用、**NVIDIA GPU 温度/占用/显卡风扇（`nvml.dll`）**、**CPU 温度 & 主板风扇 RPM（COM WMI：优先 LibreHardwareMonitor/OHM → 自动回退 ACPI）**、**实时下行/上行网速（`iphlpapi.dll`）** |
| **05** | **自选行情滚动条** | 免 API Key（Yahoo Finance v8，支持系统代理）；默认内置 **黄金 `GC=F`、美元汇率 `USDCNY=X`、上证 `000001.SS`、深证 `399001.SZ`、标普500 `^GSPC`、纳斯达克 `^IXIC`、恒生 `^HSI`**，网页端自由增删任意代码，LCD 自动分页轮播 |
| **06** | **倒计时定时器** | 默认 5 分钟，网页端支持自定义分/秒与预设（`1/3/5/10/25` 分）；LCD 居中 2× 超大像素数字 + 进度条；到时自动唤醒切屏、反白闪烁 + 红橙背光交替提醒 |
| **07** | **打字猫（Bongo Cat）** | 被动 Win32 Raw Input（无全局钩子、反作弊友好、**不记录键位内容**），同步统计 G13 与主键盘敲键总数及实时 KPM，3 帧像素小猫左右拍爪 |
| **08** | **剪贴板预览** | 零开销监听 `GetClipboardSequenceNumber()`，自动保留最近 3 条复制文本并在 LCD 滚动预览 |
| **09** | **摇杆与按键遥测** | 实时显示摇杆坐标十字准星、当前模式、ViGEmBus XInput 状态及当前按下键位 |
| **10** | **AI Agent 状态接口** | 预留 `http://127.0.0.1:19130/agent/status` 与 `scripts/notify_agent.ps1`，随时对接 Antigravity / Codex / DSH |
| **11** | **贪吃蛇（Snake）** | `52×10` 复古点阵小游戏，直接用 G13 拇指摇杆操控（游玩时自动屏蔽 WASD/XInput 输出防误打字），`BD` 开始/暂停、`L3` 重开、`L4` 切三档速度 |

### 系统通用默认配置 & 单手鼠标模式
- **全局默认「系统通用 (`SYSTEM`)」三层对称方案**：M1 (`EDIT` 安全高频编辑)、M2 (`WEB` 网页导航与 Win11 分屏)、M3 (`MEDIA` 居中 3×2 音量与媒体控制)，默认摇杆映射为 **方向键**；
- **可选单手「模拟鼠标 (`MOUS`)」摇杆模式**：按 `L3` 或在网页端切换后，摇杆平滑控制光标，**`ThumbLeft` 自动变身鼠标左键、`ThumbDown` 自动变身鼠标右键**，切回方向键后无缝恢复 `Enter` / `Alt+Tab`。

### 全新 LGS 风格 Web Studio 控制台 (`http://127.0.0.1:19130/`)
- **高精对称梯形 G13 交互键位图**：还原实机 V 字斜边梯形键（`G8/G14`、`G15/G19`、`G20/G22`）、`G4/G10/G11/G12` WASD 定位标记、`M1–M3` 模式条与右侧独立拇指摇杆模块；支持直接录制物理按键/组合键（含 `Esc` 等特殊键）。
- **2× 点对点高清 LCD 镜像（`320×86px`）**：像素与中文点阵零模糊，支持实物亮底/暗色发光切换、与物理 `L1/L2` 双向高亮同步，以及每个 LCD 页面的独立启用/跳过开关。
- **中英双语切换开关**：顶栏右上角一键切换 **`中文 / EN`**，偏好自动保存至浏览器本地。
- **RGB 色彩校准与四阶段防烧屏护屏**：Gamma 2.2 + 三通道白平衡校正；漂移屏保（首行带 `YYYY-MM-DD HH:MM:SS` 公元日期）→ 20% 降亮 → 全清屏休眠 → 周期反色洗屏；**屏保/休眠期间按 `L1–L4` 仅负责唤醒回原页面，不误触翻页或切模式**。

### 快速上手
1. **启动驱动**：双击 **`启动G13驱动(管理员).bat`**（会自动替换 `target_next\release` 的新版并以管理员运行），浏览器打开 **`http://127.0.0.1:19130/`**。
2. **开启《文明 6》等游戏灯光联动（零改动游戏目录）**：
   - 双击 **`scripts\启用游戏灯光联动(管理员).bat`**（通过注册表 `CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary` 指向 `target\release\LogitechLed.dll` 透明双发代理，原样转发给 LGS 原厂 DLL 保留其他罗技 RGB 设备灯效，同时经 UDP `127.0.0.1:19131` 同步 G13；休眠时收到灯光指令会自动唤醒屏幕）。
   - 随时还原：双击 **`scripts\还原原厂灯光SDK(管理员).bat`**。
3. **开启《光·遇》真 XInput 模拟摇杆**：`winget install -e --id ViGEm.ViGEmBus`（默认右摇杆，可切左摇杆；Alt-Tab 不掉物理手柄）。
4. **与老版 LGS（如 G710）彻底隔离**：用 [Zadig](https://zadig.akeo.ie/) 将 **仅 G13 (`046D:C21C`)** 换绑为 `WinUSB`（切勿误选 G710 `046D:C24D`）。

### 实体按键导航（屏幕下方 L1–L4 & BD）

| 按键 | 常规页面 | 音乐歌词页（SMTC） | 倒计时页（Timer） | 万年历 / 行情页 |
| :--- | :--- | :--- | :--- | :--- |
| **`L1` / `L2`** | 上一页 / 下一页（跳过已关闭页） | 上一页 / 下一页 | 上一页 / 下一页 | 上一页 / 下一页 |
| **`BD`** | 预留动作 | **播放 / 暂停** | **开始 / 暂停 / 停止提醒** | **立即刷新天气 / 行情** |
| **`L3`** | 循环切换摇杆模式 | **上一曲** | **重置时长** | 同左 |
| **`L4`** | 一键校准摇杆中心点 | **下一曲** | **快速 +1 分钟** | **立即刷新天气 / 行情** |
| **`M1`–`M3`** | 切换配置档第 1–3 层 | 同左 | 同左 | 同左 |

> 屏保/低亮/休眠期间按下 **`L1–L4`** 仅唤醒回原页面，不触发翻页或切模式。

---

<a id="english-documentation"></a>
## English Documentation

A modern open-source Windows 11 driver, 12px CJK pixel-font LCD suite, synced lyrics display, and RP2040 hardware bridge for the **Logitech G13** (`046D:C21C`). Designed with a **dual-mode architecture** (**Mode 1: Driverless Native HID / WinUSB** + **Mode 2: RP2040 Hardware Bridge**) so it coexists cleanly with legacy **Logitech Gaming Software (LGS)** used by devices such as the **G710** (`046D:C24D`).

### 11 LCD Pages (Individually Toggleable)

| # | Page | Highlights |
| :---: | :--- | :--- |
| **01** | **Keymap HUD** | Crisp 12px CJK key labels (`Classic Boxed` / `Compact Full-Width` styles), press **`BD`** to flip `G1–G14` ↔ `G15–G22 + Thumb`, OW2 `1:1` badge, Sky CotL 3×5 piano |
| **02** | **Music & Lyrics (SMTC)** | Universal support for Spotify, Apple Music, NetEase, QQ Music, PotPlayer & browsers; **12px inverted header with real CJK/ASCII title + `MM:SS/MM:SS`**; automatic LRC synced lyrics (`LRCLIB` → `NetEase` fallback) with selectable **`Current + Next` / `Previous + Current`** 2-row modes (long lines wrap statically) |
| **03** | **Almanac & Weather** | User-initiated geolocation or manual city search (keyless Open-Meteo via WinHTTP respecting Windows system proxy); offline 1900–2100 multi-calendar engine (Chinese Lunar, Japanese Wareki, Thai Buddhist, Islamic Hijri, ISO Week) + 14×14 pixel weather icons |
| **04** | **System Monitor** | Kernel-driver-free & HVCI/anti-cheat safe: CPU load + 60s sparkline, RAM, **NVIDIA GPU temp/load/fan % (`nvml.dll`)**, **CPU temp & fan RPM (COM WMI: LibreHardwareMonitor/OHM → ACPI fallback)**, **live network down/up speed (`iphlpapi.dll`)** |
| **05** | **Market Ticker** | Keyless Yahoo Finance v8 quotes (auto-inherits system proxy); defaults to **Gold (`GC=F`), USD/CNY (`USDCNY=X`), SSE (`000001.SS`), SZSE (`399001.SZ`), S&P 500 (`^GSPC`), NASDAQ (`^IXIC`), Hang Seng (`^HSI`)**; fully editable in Web Studio |
| **06** | **Countdown Timer** | Default 5 min, web-configurable min/sec & presets (`1/3/5/10/25m`); large centered 2× pixel digits + progress bar; auto-wakes & flashes LCD/RGB on finish |
| **07** | **Bongo Cat** | Passive Win32 Raw Input (no global hooks, zero keylogging) counting G13 + main keyboard strokes & live KPM with animated 3-frame pixel-art cat |
| **08** | **Clipboard Preview** | Zero-overhead `GetClipboardSequenceNumber()` listener showing the latest 3 copied text snippets on LCD and Web Studio |
| **09** | **Telemetry** | Live analog joystick crosshair, mode badge, ViGEmBus XInput state, and currently pressed keys |
| **10** | **AI Agent API** | Ready-to-use `http://127.0.0.1:19130/agent/status` & `scripts/notify_agent.ps1` hook |
| **11** | **Snake Mini-Game** | Playable `52×10` retro Snake controlled directly by the G13 thumb stick (suppresses WASD/XInput while playing); `BD` Start/Pause, `L3` Restart, `L4` Speed |

### Default `SYSTEM` Profile & One-Handed Mouse Mode
- **3-Layer Symmetric `SYSTEM` Default**: M1 (`EDIT` safe daily editing), M2 (`WEB` browser tabs & Win11 window snap), M3 (`MEDIA` centered 3×2 volume & playback deck), with **Arrow Keys** as the default stick mode.
- **Optional Analog `Mouse` Stick Mode**: Switch via `L3` or Web Studio for smooth quadratic cursor control — **`ThumbLeft` = Left Click, `ThumbDown` = Right Click** while active.

### LGS-Style Web Studio (`http://127.0.0.1:19130/`)
- **Symmetric Beveled G13 Diagram**: High-contrast interactive vector G13 chassis matching real V-tapered trapezoidal keys (`G8/G14`, `G15/G19`, `G20/G22`), `M1–M3` mode strip, bezel controls, and thumb joystick pod with live physical key recorder (supports `Esc`, chords, and special keys).
- **2× Pixel-Perfect LCD Mirror (`320×86px`)**: Exact integer scaling synced live with physical `L1/L2` pages, authentic positive/dark preview toggle, and **per-page enable/skip switches**.
- **ZH / EN Language Toggle**: One-click **`中文 / EN`** switcher in the top bar, persisted in `localStorage`.
- **RGB Calibration & 4-Stage Anti-Burn-In**: Gamma 2.2 + white balance calibration; drifting clock screensaver with **`YYYY-MM-DD HH:MM:SS`** date → 20% dim → sleep clear → periodic pixel-wash; **`L1–L4` wake safely without triggering page/mode actions while idle**.

### Quick Start
1. **Launch**: Double-click **`启动G13驱动(管理员).bat`** (auto-swaps `target_next\release\g13-daemon.exe` and starts elevated), then open **`http://127.0.0.1:19130/`**.
2. **Game RGB Sync (Civ VI & all Logitech LED SDK games — zero game folder edits)**:
   - Run **`scripts\启用游戏灯光联动(管理员).bat`** to point `HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary` to our transparent dual-forward proxy `target\release\LogitechLed.dll`.
   - Every `LogiLed*` call is forwarded verbatim to the untouched original LGS DLL (preserving all other Logitech RGB devices) and mirrored over non-blocking UDP `127.0.0.1:19131` (<0.05ms) to wake and drive your G13 live.
   - Revert anytime with **`scripts\还原原厂灯光SDK(管理员).bat`**.
3. **Sky CotL / Analog XInput Stick**: `winget install -e --id ViGEm.ViGEmBus` (defaults to Right Stick, switchable to Left Stick; keeps physical Xbox controllers stable on Alt-Tab).
4. **Isolate G13 from Legacy LGS (e.g. G710)**: Use [Zadig](https://zadig.akeo.ie/) to bind **only G13 (`046D:C21C`)** to `WinUSB` (do NOT touch G710 `046D:C24D`).

### Hardware Navigation (`L1–L4` & `BD`)

| Button | Standard Pages | Music & Lyrics (SMTC) | Timer | Almanac / Market |
| :--- | :--- | :--- | :--- | :--- |
| **`L1` / `L2`** | Prev / Next enabled LCD page | Prev / Next page | Prev / Next page | Prev / Next page |
| **`BD`** | Contextual action | **Play / Pause** | **Start / Pause / Dismiss** | **Refresh Weather / Quotes** |
| **`L3`** | Cycle joystick mode | **Previous Track** | **Reset Timer** | Same as default |
| **`L4`** | Recalibrate stick center | **Next Track** | **+1 Minute** | **Refresh Weather / Quotes** |
| **`M1`–`M3`** | Switch profile layers 1–3 | Same | Same | Same |

> Mode 2 RP2040 hardware bridge firmware source: [firmware/g13-bridge-rp2040/README.md](firmware/g13-bridge-rp2040/README.md).

---

## License & Disclaimer

Licensed under the **[MIT License](LICENSE)**.

- This is an independent community open-source project and is not affiliated with, authorized, or endorsed by Logitech.
- All trademarks (Logitech, G13, G710, LGS, Adobe, Civilization VI, Overwatch 2, Sky: Children of the Light) belong to their respective owners.
- No proprietary Logitech drivers, DLLs, or third-party font files are bundled in this repository (`LogitechLed.dll` is an independent transparent forwarding proxy, and CJK glyphs are rendered at runtime via Windows GDI).
- **Anti-cheat note**: Software input injection (`SendInput`) in competitive games such as Overwatch 2 carries inherent risk; use `pure_one_to_one = true` or upgrade to the Mode 2 RP2040 hardware bridge.

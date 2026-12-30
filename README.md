# Logitech G13 Modern Dual-Mode Driver (Windows 11 + RP2040 Bridge)

专为 Windows 11 打造的罗技 G13 现代化开源驱动、中文 12px 点阵 LCD 副屏与硬件桥接套件。采用 **「模式 1（零驱动原生 HID / WinUSB）+ 模式 2（RP2040 硬件桥接）」双模融合架构**，可与官方 LGS（例如 **G710** `046D:C24D`）零冲突共存。

---

## 核心特性

### 10 大 LCD 副屏页面（侧栏支持逐页独立开关）

| 页码 | 页面名称 | 功能亮点 |
| :---: | :--- | :--- |
| **01** | **键位 HUD** | 中文 12px 键位短标签、瞬时切层指示、OW2 `1:1` 竞技锁徽章、《光·遇》M3 专属 3×5 十五键琴盘 |
| **02** | **音乐歌词（SMTC）** | 通用支持网易云/QQ 音乐/Spotify/Apple Music/PotPlayer/浏览器网页播放器；**12px 反白顶栏显示真实中/英文歌名 + `MM:SS/MM:SS` 完整时长**；自动联网拉取 LRC 同步歌词（`LRCLIB` → `网易云` 回退缓存），**智能自适应双行排版**（长句自动折行静止显示、短句显示下一句预告） |
| **03** | **万年历 & 当地天气** | 主动定位或手动检索全球中英文城市（Open-Meteo 免 API Key，WinHTTP 自动继承系统代理）；离线 1900–2100 精准历法引擎（中国农历/干支节气、日本和历、泰国佛历、伊斯兰历、公历 ISO 周数）+ 14×14 手绘天气图标 |
| **04** | **系统与温控监控** | 零内核驱动、兼容 Win11 HVCI 与反作弊：CPU 占用/60 秒波形图、内存占用、**NVIDIA GPU 温度/占用/显卡风扇（`nvml.dll`）**、**CPU 温度 & 主板风扇 RPM（COM WMI：优先 LibreHardwareMonitor/OHM → 自动回退 ACPI）**、**实时下行/上行网速（`iphlpapi.dll`）** |
| **05** | **自选行情滚动条** | 免 API Key（Yahoo Finance v8，支持系统代理）；默认内置 **黄金 `GC=F`、美元汇率 `USDCNY=X`、上证 `000001.SS`、深证 `399001.SZ`、标普500 `^GSPC`、纳斯达克 `^IXIC`、恒生 `^HSI`**，网页端自由增删任意代码，LCD 自动分页轮播 |
| **06** | **倒计时定时器** | 默认 5 分钟，网页端支持自定义分/秒与预设（`1/3/5/10/25` 分）；LCD 居中 2× 超大像素数字 + 进度条；到时自动唤醒切屏、反白闪烁 + 红橙背光交替提醒 |
| **07** | **打字猫（Bongo Cat）** | 被动 Win32 Raw Input（无全局钩子、反作弊友好、**不记录键位内容**），同步统计 G13 与主键盘敲键总数及实时 KPM，3 帧像素小猫左右拍爪 |
| **08** | **剪贴板预览** | 零开销监听 `GetClipboardSequenceNumber()`，自动保留最近 3 条复制文本并在 LCD 滚动预览 |
| **09** | **摇杆与按键遥测** | 实时显示摇杆坐标十字准星、当前模式、ViGEmBus XInput 状态及当前按下键位 |
| **10** | **AI Agent 状态接口** | 预留 `http://127.0.0.1:19130/agent/status` 与 `scripts/notify_agent.ps1`，随时对接 Antigravity / Codex / DSH |

### 全新 LGS 风格 Web Studio 控制台 (`http://127.0.0.1:19130/`)
- **高精对称梯形 G13 交互键位图**：还原实机 V 字斜边梯形键（`G8/G14`、`G15/G19`、`G20/G22`）、`G4/G10/G11/G12` WASD 定位标记、`M1–M3` 模式条、顶屏控制键与右侧独立拇指摇杆模块；支持直接录制物理按键/组合键（含 `Esc` 等特殊键）。
- **2× 点对点高清 LCD 镜像（`320×86px`）**：像素与中文点阵零模糊，支持实物亮底/暗色发光切换、与物理 `L1/L2` 双向高亮同步，以及每个 LCD 页面的独立启用/跳过开关。
- **RGB 色彩校准与四阶段防烧屏护屏**：Gamma 2.2 + 三通道白平衡校正；漂移屏保（首行带 **`YYYY-MM-DD HH:MM:SS` 公元日期**）→ 20% 降亮 → 全清屏休眠 → 周期反色洗屏；**屏保/休眠期间按 `L1–L4` 仅负责唤醒回原页面，不误触翻页或切模式**。

### 场景深度适配
- **Adobe 全系列（PS / PR / AE）**：前台进程自动切换配置与主题色，摇杆变身无级变速穿梭轮（Analog Shuttle），支持 `LayerHold` 瞬时切层 + 中文 HUD。
- **《光·遇》PC 版**：原生 **ViGEmBus Xbox 360 (XInput) 模拟摇杆**（默认右摇杆，可切换左摇杆，Alt-Tab 不掉物理手柄）+ **M3 专属 3×5 十五键乐器琴盘层**。
- **《文明 6》及所有罗技 LED SDK 游戏联动**：内置零延迟 **`LogitechLed.dll` 透明双发代理**（详见下文），同时保留其他罗技 RGB 设备原厂灯效与 G13 实时同步。
- **《守望先锋 2》**：`pure_one_to_one = true` 纯净 1:1 竞技锁（架构层禁宏防误判）；搭配模式 2 RP2040 盒子可输出纯物理 USB HID 报文。
- **模式 2（RP2040 硬件桥接固件）**：完整 TinyUSB + Pico-PIO-USB 源码见 [firmware/g13-bridge-rp2040/README.md](firmware/g13-bridge-rp2040/README.md)。

---

## 快速上手

### 1. 直接启动（推荐管理员方式，支持提权游戏按键注入）
```powershell
# 推荐：双击启动（会自动替换 target_next\release 的新版并以管理员运行）
.\启动G13驱动(管理员).bat

# 安全试运行（不向系统发送按键，仅体验 LCD/歌词/监控/Web控制台）
.\target\release\g13-daemon.exe --dry-run

# 自动化实机冒烟测试
.\target\release\g13-daemon.exe --smoke-test
```
启动后在浏览器打开 **`http://127.0.0.1:19130/`**，右下角青色托盘图标支持一键**开机自启**、热重载配置与退出。

### 2. 开启《文明 6》等游戏灯光联动（零改动游戏目录，透明双发代理）
新版不再需要往游戏目录手动塞 `LogitechLedEnginesWrapper.dll`！《文明 6》及绝大多数支持 Logitech LED SDK 的游戏都会通过系统注册表加载 LGS 的 `LogitechLed.dll`：

```text
HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary
```

只需一键运行脚本即可完成重定向（**完全不修改原厂 LGS 文件，也不修改游戏目录，Steam 更新不怕覆盖**）：
- **启用联动**：双击 **`scripts\启用游戏灯光联动(管理员).bat`**
- **随时还原**：双击 **`scripts\还原原厂灯光SDK(管理员).bat`**

代理库 `target\release\LogitechLed.dll` 会把游戏发出的所有 `LogiLed*` 指令：
1. **原样转发**给原厂 `C:\Program Files\Logitech Gaming Software\SDK\LED\x64\LogitechLed.dll`（以后接入任何其他罗技 RGB 鼠标/键盘/耳机，特效 100% 保留）；
2. **同步抄送**一份 6 字节非阻塞 UDP 包至 `127.0.0.1:19131`（延迟 `<0.05ms`），实时驱动 G13 背光变色。

### 3. 开启《光·遇》真 XInput 模拟摇杆（一次性安装微软签名 ViGEmBus）
```powershell
winget install -e --id ViGEm.ViGEmBus
```
（也可从 GitHub Releases 下载：`https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0`）

### 4. 与罗技 LGS（如 G710 键盘）共存且彻底消除 LGS 干扰（WinUSB 隔离）
如果你同时插着需要老版 LGS（如 9.02.65）的 **G710**，只需一次性把 **仅 G13 (`046D:C21C`)** 换绑为微软自带 `WinUSB`：
1. 打开免费开源工具 **[Zadig](https://zadig.akeo.ie/)**（`winget install -e --id akeo.ie.Zadig`）；
2. 菜单 **`Options` → 勾选 `List All Devices`**；
3. 选中 **`Logitech G13`**，**务必核对 USB ID 为 `046D C21C`**（⚠️ 不要选成 G710 的 `046D C24D`！）；
4. 目标驱动选择 **`WinUSB`**，点击 **`Replace Driver`**；
5. 重启 `g13-daemon.exe`，控制台顶部徽章变为绿色 **`WinUSB (LGS 已隔离)`**，此后 LGS 永不再抢屏/抢灯/抢键。

---

## 实体按键导航（屏幕下方 L1–L4 & BD）

| 按键 | 常规页面 | 音乐歌词页（SMTC） | 倒计时页（Timer） | 万年历 / 行情页 |
| :--- | :--- | :--- | :--- | :--- |
| **`L1` / `L2`** | 上一页 / 下一页（自动跳过已关闭页面） | 上一页 / 下一页 | 上一页 / 下一页 | 上一页 / 下一页 |
| **`BD`** | 预留动作 | **播放 / 暂停** | **开始 / 暂停 / 停止提醒** | **立即刷新天气 / 行情** |
| **`L3`** | 循环切换摇杆模式 | **上一曲** | **重置时长** | 同左 |
| **`L4`** | 一键重新校准摇杆中心点 | **下一曲** | **快速 +1 分钟** | **立即刷新天气 / 行情** |
| **`M1`–`M3`** | 切换当前配置的 1–3 层键位 | 同左 | 同左 | 同左 |

> **屏保防误触**：当屏幕处于漂移屏保、20% 低亮或全清屏休眠状态时，按下 **`L1–L4`** 仅会唤醒并恢复休眠前的原页面，不会误触翻页或切模式。

---

## 开源协议与免责声明

本项目基于 **[MIT License](LICENSE)** 开源。

- 本项目为社区独立开发的开源项目，与 Logitech（罗技）及其任何子公司均无关联、未经其授权或背书。
- 文中提及的 Logitech、G13、G710、LGS、Adobe、Civilization VI、Overwatch 2、Sky: Children of the Light 等商标及名称均归其各自权利人所有。
- 本仓库**不包含**任何罗技官方驱动、专有 DLL 或第三方字体文件（中文点阵调用 Windows 系统 GDI，`LogitechLed.dll` 为独立实现的透明转发代理）。
- **关于竞技游戏反作弊**：在《守望先锋 2》等反作弊游戏中使用软件层模拟输入（`SendInput`）仍需用户自行评估风险；建议使用 `pure_one_to_one = true` 纯净 1:1 模式，或升级至模式 2（RP2040 硬件桥接）。

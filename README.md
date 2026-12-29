# Logitech G13 Modern Dual-Mode Driver v0.2 (Windows 11 + RP2040 Bridge)

专为 Windows 11 打造的罗技 G13 现代化开源驱动、中文 LCD 副屏与硬件桥接套件。采用 **「模式 1（零驱动原生 HID）+ 模式 2（RP2040 硬件桥接）」双模融合架构**，完全隔离 **G710 (`046d:c24d`)**，与官方 LGS 零冲突。

---

## 核心特性（v0.2）

- **零驱动原生直连（无需 Zadig / WinUSB）**：通过 Windows 原生 `hid.dll` 直驱 `046d:c21c`，100% 兼容 Win11 内存完整性（HVCI），自带休眠/唤醒自动重连与重刷机制（彻底告别 LGS 唤醒闪屏假死）。
- **清晰中文 12px 点阵 LCD + 通用音乐副屏（SMTC）& 实时音频频谱**：
  - 调用 Windows GDI `SimSun` 12px 原始手工点阵（零外部字体体积），清晰显示中文歌名、中文键位标签与跑马灯滚动。
  - 接入 Windows **SMTC 系统媒体接口**，像标准多媒体键盘一样**通用支持所有播放器**（网易云音乐、QQ 音乐、Spotify、Apple Music、PotPlayer、foobar2000 以及 Chrome/Edge 网页里的 B 站/YouTube 等）。
  - 新增 **WASAPI Loopback 实时 20 段音频频谱跳动条**（纯 Rust 256 点 FFT，30–60 FPS 跟随系统一切音频跳动），暂停时自动回退显示歌手与时间进度。
  - 在音乐副屏页面下，屏幕下方实体键自动变身媒体控制器：**`BD` 播放/暂停、`L3` 上一曲、`L4` 下一曲**。
- **万年历 & 当地天气 LCD 副屏（免 API Key）**：
  - 支持 **主动点击自动定位**（绝不后台偷跑定位）或 **手动搜索全球任意中英文城市**（基于 Open-Meteo 免费接口，通过 Windows 原生 WinHTTP 自动继承系统代理）。
  - 内置 1900–2100 离线精准历法引擎，按地区自动适配习俗历：**中国农历 + 干支生肖 + 24 节气/传统节日**、**日本和历（令和）+ 六曜**、**伊斯兰希吉来历**、**泰国佛历**、**公历 ISO 周数**，同时显示目标城市真实当地时间与 14×14 像素天气图标。
  - 支持在网页端设置**启动默认首页**以及可选**记忆上次关闭页面**。
- **实时系统监控（CPU / RAM / NVIDIA GPU 温度 / 实时网速）**：低开销 Win32 + 动态加载 `nvml.dll` + `iphlpapi.dll`，在 160×43 屏幕上同屏绘制实时 CPU 60 秒波形图、内存占用、NVIDIA 显卡温度/占用以及下行/上行实时网速。
- **自选行情滚动条（股票 / 黄金 / 汇率 / 加密）**：免 API Key，支持网页端自由增删任意标的（默认黄金 `GC=F`、美元汇率 `USDCNY=X`、上证指数 `000001.SS`），LCD 自动分页轮播。
- **倒计时定时器（默认 5 分钟，网页端与实体键双控）**：支持网页端自定义分/秒或一键预设（1/3/5/10/25 分），LCD 超大 2x 像素数字显示 + 进度条，时间到自动切屏并反白闪烁 + RGB 背光呼吸警示（`BD` 开始/暂停/停止提醒、`L3` 重置、`L4` 快速 +1 分钟）。
- **打字猫（Bongo Cat）+ 今日敲键统计 & 实时手速 KPM**：基于被动 Win32 Raw Input（无全局钩子、反作弊友好、不记录按键内容），G13 与主键盘敲击时像素小猫实时左右拍爪，统计今日总敲键数与实时 KPM。
- **剪贴板最新内容预览**：基于零开销 `GetClipboardSequenceNumber`，复制任意文本即在 LCD 与网页端实时预览最近 3 条剪贴板记录。
- **G13 Studio 图形化控制面板 & 系统托盘开机自启**：
  - 内置系统托盘图标（双击打开控制面板，右键可一键勾选**开机自启**、热重载配置或退出）。
  - 浏览器访问 **`http://127.0.0.1:19130/`** 即可使用可视化改键界面、**实时 160×43 LCD 镜像画布**、RGB 调色盘、死区调节与一键保存热重载 `config.toml`。
- **场景深度适配**：
  - **Adobe 全系列（PS / PR / AE）**：前台进程自动切换配置与主题色，摇杆变身无级变速穿梭轮（Analog Shuttle），支持 `LayerHold` 瞬时切层 + 中文 HUD。
  - **《光·遇》PC 版**：原生 **ViGEmBus Xbox 360 (XInput) 模拟左摇杆**（自动按需插拔虚拟手柄）+ **M3 专属 3×5 十五键乐器琴盘层**。
  - **《文明 6》灯光联动**：附带零延迟代理库 `target\release\LogitechLedEnginesWrapper.dll`，同时把游戏灯光转发给原厂 LGS（保留 G710 灯光）与 G13 守护进程（UDP `127.0.0.1:19131`）。
  - **《守望先锋 2》**：`pure_one_to_one = true` 纯净 1:1 竞技锁（架构层禁宏防误判）；搭配模式 2 RP2040 盒子可实现纯物理 USB HID 报文输出。
  - **AI Agent 接口预留**：保留 `http://127.0.0.1:19130/agent/status` 与 `scripts/notify_agent.ps1`，随时对接 Antigravity / Codex / DSH。
- **模式 2（RP2040 硬件桥接固件）**：完整 TinyUSB + Pico-PIO-USB 源码见 [firmware/g13-bridge-rp2040/README.md](firmware/g13-bridge-rp2040/README.md)。

---

## 快速上手

### 1. 直接启动（带系统托盘 + 控制面板）
```powershell
# 正式运行（自动弹出系统托盘，浏览器打开 http://127.0.0.1:19130/）
.\target\release\g13-daemon.exe

# 安全试运行（不向系统发送按键，仅体验 LCD/音乐/监控/Web控制台）
.\target\release\g13-daemon.exe --dry-run

# 自动化实机冒烟测试
.\target\release\g13-daemon.exe --smoke-test
```

### 2. 开启《光·遇》真 XInput 模拟摇杆（一次性安装微软签名 ViGEmBus）
```powershell
winget install -e --id ViGEm.ViGEmBus
```
（也可直接从 GitHub Releases 下载官方安装包：`https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0`）
安装后无需改任何配置，进入《光·遇》或切到 `xinput` 摇杆模式时，`g13-daemon` 会自动接入虚拟 Xbox 360 手柄。

### 3. 开启《文明 6》原汁原味灯光联动（同时保留 G710 灯光）
1. 找到《文明 6》安装目录下的 `LogitechLedEnginesWrapper.dll`（通常在 `Base\Binaries\Win64Steam\` 或 `Win64EOS\`）。
2. 将原文件重命名为 **`LogitechLedEnginesWrapper.orig.dll`**（务必保留，用于继续驱动 G710！）。
3. 将本仓库编译生成的 **`target\release\LogitechLedEnginesWrapper.dll`** 复制到该目录即可。

### 4. 与罗技 LGS（如 G710 键盘）共存且彻底消除 LGS 干扰（WinUSB 隔离）
如果你同时插着需要老版 LGS（如 9.02.65）的 **G710**，LGS 会抢占 G13 的原生 HID 接口。只需一次性把 **仅 G13 (`046D:C21C`)** 换绑为微软自带 `WinUSB`，即可让 LGS 彻底看不见 G13，而 G710 100% 不受影响：
1. 下载并打开免费开源工具 **[Zadig](https://zadig.akeo.ie/)**（也可用 `winget install -e --id akeo.ie.Zadig`）；
2. 点击顶部菜单 **`Options` → 勾选 `List All Devices`**；
3. 在下拉列表选中 **`Logitech G13`**，**务必核对 USB ID 为 `046D C21C`**（⚠️ 千万不要误选成 G710 的 `046D C24D`！）；
4. 右侧目标驱动选择 **`WinUSB`**，点击 **`Replace Driver`**；
5. 重启 `g13-daemon.exe`，控制台顶部徽章会自动变为绿色 **`模式1 WinUSB (LGS已隔离 ✓)`**，此后 LGS 永不再抢屏/抢灯/抢键。
   *(随时可逆：在设备管理器卸载 G13 设备并勾选“删除驱动程序软件”，重新插拔即可秒恢复原厂 HID。)*

---

## 实体按键导航（屏幕下方 L1–L4 & BD）

| 按键 | 常规页面 | 音乐频谱页（SMTC） | 倒计时页（Timer） | 万年历 / 行情页 |
| :--- | :--- | :--- | :--- | :--- |
| **`L1` / `L2`** | 上一页 / 下一页（10 大 LCD 页面循环） | 上一页 / 下一页 | 上一页 / 下一页 | 上一页 / 下一页 |
| **`BD`** | 预留动作 | **播放 / 暂停** | **开始 / 暂停 / 关闭到时提醒** | **立即刷新天气 / 行情** |
| **`L3`** | 循环切换摇杆模式（WASD / XInput / Shuttle / 关闭） | **上一曲** | **重置时长** | 同左 |
| **`L4`** | 一键重新校准摇杆中心点 | **下一曲** | **快速 +1 分钟** | **立即刷新天气 / 行情** |
| **`M1`–`M3`** | 切换当前配置的 1–3 层键位 | 同左 | 同左 | 同左 |

---

## 开源协议与免责声明

本项目基于 **[MIT License](LICENSE)** 开源。

- 本项目为社区独立开发的开源项目，与 Logitech（罗技）及其任何子公司均无关联、未经其授权或背书。
- 文中提及的 Logitech、G13、G710、LGS、Adobe、Civilization VI、Overwatch 2、Sky: Children of the Light 等商标及名称均归其各自权利人所有。
- 本仓库不包含任何罗技官方驱动、专有 DLL 或第三方字体文件（中文点阵在运行时调用 Windows 系统 GDI，文明 6 LED 代理为独立实现的转发库）。
- **关于竞技游戏反作弊**：在《守望先锋 2》等反作弊游戏中使用软件层模拟输入（`SendInput`）仍需用户自行评估风险；建议使用 `pure_one_to_one = true` 纯净 1:1 模式，或升级至模式 2（RP2040 硬件桥接）。

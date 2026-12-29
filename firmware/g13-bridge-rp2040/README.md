# G13 Hardware Bridge Firmware (Mode 2 — RP2040)

将罗技 G13 插在本开发板上，再由本开发板接入 PC，实现 **纯物理免驱复合 USB 设备（1000Hz 标准键盘 + 模拟手柄）+ 60FPS LCD/RGB 透传**，与 `g13-daemon` 无缝双模融合。

## 推荐免焊开发板
1. **Waveshare RP2040-PiZero**（默认编译目标，PIO USB 在 GPIO 6/7，配一根 Type-C 转 USB-A 母转接头即可）
2. **Adafruit Feather RP2040 with USB Type A Host**（原生板载 USB-A Host 母座 + 5V 升压供电，编译时加 `-DG13_BOARD_FEATHER_HOST=1`）

## 编译步骤（Pico SDK + Pico-PIO-USB）

```powershell
# 1. 安装 Raspberry Pi Pico SDK 并克隆 Pico-PIO-USB
git clone https://github.com/sekigon-gonnoc/Pico-PIO-USB.git

# 2. 设置环境变量并编译 UF2 固件
$env:PICO_SDK_PATH = "C:\pico-sdk"
$env:PICO_PIO_USB_DIR = "C:\Pico-PIO-USB"
cmake -B build -G Ninja
cmake --build build
```

将生成的 `build/g13_bridge_rp2040.uf2` 拖入按住 `BOOTSEL` 挂载的 `RPI-RP2` 盘即可完成烧录。

## 与 PC 端 `g13-daemon` 自动融合
插上开发板后查看设备管理器中新增的 COM 口（例如 `COM5`），设置环境变量后启动守护进程：
```powershell
$env:G13_BRIDGE_PORT = "COM5"
.\target\release\g13-daemon.exe
```
`g13-daemon` 握手 `Ping -> Pong` 后会自动切换到 **`HardwareBridge (BRG)` 模式**：
- 自动关闭 PC 端 `SendInput` 与 `ViGEmBus`（所有按键与摇杆由 RP2040 纯物理硬件直出，BIOS/守望先锋 2 完全无注入标记）；
- 继续通过 CDC 通道以最高 60 FPS 推送中文 LCD（动态键位 HUD / 通用 SMTC 音乐 / 系统监控）与文明 6 RGB 灯光！

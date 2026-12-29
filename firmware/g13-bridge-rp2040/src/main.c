/**
 * Mode 2: Logitech G13 Hardware USB-to-USB Bridge Firmware (RP2040 + TinyUSB + Pico-PIO-USB)
 *
 * Core 0: TinyUSB Device to PC (Standard HID Keyboard @ 1000Hz + Analog Gamepad + CDC Control)
 * Core 1: PIO-USB Host to Logitech G13 (046d:c21c) — reads 8B input reports, sends RGB/M-LED/992B LCD
 *
 * Benefits:
 * - Zero drivers required on Windows 11, BIOS, macOS, Linux, Steam Deck
 * - Pure physical USB HID packets (zero SendInput injection flag -> Overwatch 2 Warden safe)
 * - Full compatibility with PC `g13-daemon` over CDC for 60FPS CJK LCD, SMTC music & Civ6 RGB!
 */

#include <string.h>
#include "pico/stdlib.h"
#include "pico/multicore.h"
#include "hardware/clocks.h"
#include "pio_usb.h"
#include "tusb.h"
#include "bridge_proto.h"

static volatile bool g13_mounted = false;
static volatile uint8_t g13_dev_addr = 0;
static volatile uint8_t g13_instance = 0;

static volatile uint8_t active_profile = 0;
static volatile uint8_t active_layer = 0;
static volatile bool pure_one_to_one_lock = false;

// Pending commands from PC CDC -> Core 1 USB Host
static volatile bool lcd_dirty = false;
static uint8_t lcd_report[G13_LCD_REPORT_LEN];

static volatile bool rgb_dirty = false;
static uint8_t rgb_report[5] = { 0x07, 0, 180, 255, 0 };

static volatile bool mled_dirty = false;
static uint8_t mled_report[5] = { 0x05, 0x01, 0, 0, 0 };

// Default onboard pure 1:1 HID keymap (G1..G22) so the keyboard works even in BIOS without PC daemon!
static const uint8_t onboard_keymap_base[22] = {
    HID_KEY_ESCAPE, HID_KEY_1, HID_KEY_Q, HID_KEY_W, HID_KEY_E, HID_KEY_R, HID_KEY_T,
    HID_KEY_TAB,    HID_KEY_2, HID_KEY_A, HID_KEY_S, HID_KEY_D, HID_KEY_F, HID_KEY_G,
    HID_KEY_SHIFT_LEFT, HID_KEY_Z, HID_KEY_X, HID_KEY_C, HID_KEY_V,
    HID_KEY_CONTROL_LEFT, HID_KEY_ALT_LEFT, HID_KEY_SPACE
};

// ---------------- Core 1: PIO-USB Host talking to Logitech G13 ----------------

static void core1_host_main(void) {
    sleep_ms(20);
    pio_usb_configuration_t pio_cfg = PIO_USB_DEFAULT_CONFIG;
    pio_cfg.pin_dp = G13_PIO_DP_PIN;
    tuh_configure(1, TUH_CFGID_RPI_PIO_USB_CONFIGURATION, &pio_cfg);
    tuh_init(1);

    while (true) {
        tuh_task();

        if (g13_mounted) {
            if (rgb_dirty) {
                rgb_dirty = false;
                tuh_hid_set_report(g13_dev_addr, g13_instance, 0x07, HID_REPORT_TYPE_FEATURE,
                                   rgb_report, sizeof(rgb_report));
            }
            if (mled_dirty) {
                mled_dirty = false;
                tuh_hid_set_report(g13_dev_addr, g13_instance, 0x05, HID_REPORT_TYPE_FEATURE,
                                   mled_report, sizeof(mled_report));
            }
            if (lcd_dirty) {
                lcd_dirty = false;
                lcd_report[0] = 0x03;
                memset(&lcd_report[1], 0, 31);
                tuh_hid_send_report(g13_dev_addr, g13_instance, 0x03, lcd_report, sizeof(lcd_report));
            }
        }
    }
}

void tuh_hid_mount_cb(uint8_t dev_addr, uint8_t instance, uint8_t const *desc_report, uint16_t desc_len) {
    (void)desc_report;
    (void)desc_len;
    uint16_t vid, pid;
    tuh_vid_pid_get(dev_addr, &vid, &pid);
    if (vid == G13_VID && pid == G13_PID) {
        g13_dev_addr = dev_addr;
        g13_instance = instance;
        g13_mounted = true;
        rgb_dirty = true;
        mled_dirty = true;
        tuh_hid_receive_report(dev_addr, instance);
    }
}

void tuh_hid_umount_cb(uint8_t dev_addr, uint8_t instance) {
    if (dev_addr == g13_dev_addr && instance == g13_instance) {
        g13_mounted = false;
    }
}

void tuh_hid_report_received_cb(uint8_t dev_addr, uint8_t instance, uint8_t const *report, uint16_t len) {
    if (dev_addr == g13_dev_addr && instance == g13_instance && len >= 8) {
        // 1. Emit physical 6KRO standard USB Keyboard report directly to PC!
        uint8_t keycodes[6] = { 0 };
        uint8_t modifiers = 0;
        uint8_t kcount = 0;

        uint32_t gmask = (uint32_t)report[3] | ((uint32_t)report[4] << 8) | ((uint32_t)(report[5] & 0x3F) << 16);
        for (int i = 0; i < 22; i++) {
            if (gmask & (1u << i)) {
                uint8_t kc = onboard_keymap_base[i];
                if (kc == HID_KEY_CONTROL_LEFT) modifiers |= KEYBOARD_MODIFIER_LEFTCTRL;
                else if (kc == HID_KEY_SHIFT_LEFT) modifiers |= KEYBOARD_MODIFIER_LEFTSHIFT;
                else if (kc == HID_KEY_ALT_LEFT) modifiers |= KEYBOARD_MODIFIER_LEFTALT;
                else if (kcount < 6) keycodes[kcount++] = kc;
            }
        }
        if (tud_hid_n_ready(0)) {
            tud_hid_n_keyboard_report(0, 0, modifiers, keycodes);
        }

        // 2. Emit physical Analog Gamepad report for thumbstick (Sky: CotL 360 flight!)
        if (tud_hid_n_ready(1)) {
            hid_gamepad_report_t pad = { 0 };
            pad.x = (int8_t)((int)report[1] - 128);
            pad.y = (int8_t)((int)report[2] - 128);
            if (report[7] & 0x08) pad.buttons |= GAMEPAD_BUTTON_THUMBL;
            tud_hid_n_report(1, 0, &pad, sizeof(pad));
        }

        // 3. Mirror raw 8B input to PC daemon over CDC (so L1-L4 LCD OSD & live UI work seamlessly)
        if (tud_cdc_connected()) {
            uint8_t pkt[16];
            size_t n = bridge_encode(CMD_INPUT_REPORT, report, 8, pkt);
            tud_cdc_write(pkt, n);
            tud_cdc_write_flush();
        }
    }
    tuh_hid_receive_report(dev_addr, instance);
}

// ---------------- Core 0: PC CDC Control Receiver (bridge_proto) ----------------

static uint8_t rx_buf[1024];
static size_t rx_len = 0;

static void handle_bridge_frame(uint8_t cmd, const uint8_t *payload, uint16_t len) {
    switch (cmd) {
        case CMD_PING: {
            uint8_t pong[12];
            uint8_t ver[2] = { 0x01, g13_mounted ? 1 : 0 };
            size_t n = bridge_encode(CMD_PONG, ver, 2, pong);
            tud_cdc_write(pong, n);
            tud_cdc_write_flush();
            break;
        }
        case CMD_PUSH_LCD_FULL:
            if (len == G13_LCD_BYTES) {
                memcpy(&lcd_report[32], payload, G13_LCD_BYTES);
                lcd_dirty = true;
            }
            break;
        case CMD_SET_RGB:
            if (len >= 3) {
                rgb_report[0] = 0x07;
                rgb_report[1] = payload[0];
                rgb_report[2] = payload[1];
                rgb_report[3] = payload[2];
                rgb_report[4] = 0x00;
                rgb_dirty = true;
            }
            break;
        case CMD_SET_MLEDS:
            if (len >= 1) {
                mled_report[0] = 0x05;
                mled_report[1] = payload[0];
                mled_dirty = true;
            }
            break;
        case CMD_SET_ACTIVE_PROFILE:
            if (len >= 2) {
                active_profile = payload[0];
                active_layer = payload[1];
            }
            break;
        case CMD_SET_PURE_LOCK:
            if (len >= 1) {
                pure_one_to_one_lock = (payload[0] != 0);
            }
            break;
        default:
            break;
    }
}

static void poll_cdc_rx(void) {
    while (tud_cdc_available()) {
        uint8_t chunk[64];
        uint32_t count = tud_cdc_read(chunk, sizeof(chunk));
        if (rx_len + count > sizeof(rx_buf)) {
            rx_len = 0;
        }
        memcpy(&rx_buf[rx_len], chunk, count);
        rx_len += count;

        // Parse framed packets [0xA5, 0x5A, cmd, len_lo, len_hi, payload..., crc8]
        while (rx_len >= BRIDGE_HEADER_LEN + 1) {
            if (rx_buf[0] != BRIDGE_SYNC_0 || rx_buf[1] != BRIDGE_SYNC_1) {
                memmove(rx_buf, &rx_buf[1], --rx_len);
                continue;
            }
            uint16_t plen = (uint16_t)rx_buf[3] | ((uint16_t)rx_buf[4] << 8);
            size_t total = BRIDGE_HEADER_LEN + (size_t)plen + 1;
            if (plen > G13_LCD_BYTES) {
                rx_len = 0;
                break;
            }
            if (rx_len < total) break;

            uint8_t crc = bridge_crc8(&rx_buf[2], (size_t)plen + 3);
            if (crc == rx_buf[5 + plen]) {
                handle_bridge_frame(rx_buf[2], &rx_buf[5], plen);
            }
            memmove(rx_buf, &rx_buf[total], rx_len - total);
            rx_len -= total;
        }
    }
}

// Required TinyUSB HID device callbacks
uint16_t tud_hid_get_report_cb(uint8_t inst, uint8_t id, hid_report_type_t type, uint8_t *buf, uint16_t reqlen) {
    (void)inst; (void)id; (void)type; (void)buf; (void)reqlen;
    return 0;
}
void tud_hid_set_report_cb(uint8_t inst, uint8_t id, hid_report_type_t type, uint8_t const *buf, uint16_t len) {
    (void)inst; (void)id; (void)type; (void)buf; (void)len;
}

int main(void) {
    // Pico-PIO-USB requires system clock to be a multiple of 12MHz (120MHz recommended)
    set_sys_clock_khz(120000, true);

#if G13_VBUS_EN_PIN >= 0
    gpio_init(G13_VBUS_EN_PIN);
    gpio_set_dir(G13_VBUS_EN_PIN, GPIO_OUT);
    gpio_put(G13_VBUS_EN_PIN, 1); // Enable 5V boost for G13 USB-A Host port
#endif

    multicore_launch_core1(core1_host_main);
    tud_init(0);

    while (true) {
        tud_task();
        poll_cdc_rx();
    }
}

#include "tusb.h"

// Custom open-source VID/PID (pid.codes test range) — zero conflict with Logitech LGS & G710!
#define BRIDGE_VID 0x1209
#define BRIDGE_PID 0xG130_HEX
#undef BRIDGE_PID
#define BRIDGE_PID 0x6130

enum {
    ITF_NUM_HID_KBD = 0,
    ITF_NUM_HID_GAMEPAD,
    ITF_NUM_CDC,
    ITF_NUM_CDC_DATA,
    ITF_NUM_TOTAL
};

static const tusb_desc_device_t desc_device = {
    .bLength            = sizeof(tusb_desc_device_t),
    .bDescriptorType    = TUSB_DESC_DEVICE,
    .bcdUSB             = 0x0200,
    .bDeviceClass       = TUSB_CLASS_MISC,
    .bDeviceSubClass    = MISC_SUBCLASS_COMMON,
    .bDeviceProtocol    = MISC_PROTOCOL_IAD,
    .bMaxPacketSize0    = CFG_TUD_ENDPOINT0_SIZE,
    .idVendor           = BRIDGE_VID,
    .idProduct          = BRIDGE_PID,
    .bcdDevice          = 0x0100,
    .iManufacturer      = 0x01,
    .iProduct           = 0x02,
    .iSerialNumber      = 0x03,
    .bNumConfigurations = 0x01
};

uint8_t const *tud_descriptor_device_cb(void) {
    return (uint8_t const *)&desc_device;
}

static const uint8_t desc_hid_kbd[] = { TUD_HID_REPORT_DESC_KEYBOARD() };
static const uint8_t desc_hid_pad[] = { TUD_HID_REPORT_DESC_GAMEPAD() };

uint8_t const *tud_hid_descriptor_report_cb(uint8_t instance) {
    return (instance == 0) ? desc_hid_kbd : desc_hid_pad;
}

#define CONFIG_TOTAL_LEN (TUD_CONFIG_DESC_LEN + TUD_HID_DESC_LEN + TUD_HID_DESC_LEN + TUD_CDC_DESC_LEN)

static const uint8_t desc_configuration[] = {
    TUD_CONFIG_DESCRIPTOR(1, ITF_NUM_TOTAL, 0, CONFIG_TOTAL_LEN, 0x00, 500),
    TUD_HID_DESCRIPTOR(ITF_NUM_HID_KBD, 0, HID_ITF_PROTOCOL_KEYBOARD, sizeof(desc_hid_kbd), 0x81, 16, 1),
    TUD_HID_DESCRIPTOR(ITF_NUM_HID_GAMEPAD, 0, HID_ITF_PROTOCOL_NONE, sizeof(desc_hid_pad), 0x82, 16, 1),
    TUD_CDC_DESCRIPTOR(ITF_NUM_CDC, 4, 0x83, 8, 0x04, 0x84, 64),
};

uint8_t const *tud_descriptor_configuration_cb(uint8_t index) {
    (void)index;
    return desc_configuration;
}

static const char *string_desc_arr[] = {
    (const char[]){0x09, 0x04},
    "G13 Modern OpenSource",
    "G13 Hardware Bridge (KBD+PAD+LCD)",
    "G13-RP2040-001",
    "G13 Bridge Control CDC",
};

static uint16_t _desc_str[40];

uint16_t const *tud_descriptor_string_cb(uint8_t index, uint16_t langid) {
    (void)langid;
    uint8_t chr_count;
    if (index == 0) {
        memcpy(&_desc_str[1], string_desc_arr[0], 2);
        chr_count = 1;
    } else {
        if (index >= sizeof(string_desc_arr) / sizeof(string_desc_arr[0])) return NULL;
        const char *str = string_desc_arr[index];
        chr_count = (uint8_t)strlen(str);
        if (chr_count > 38) chr_count = 38;
        for (uint8_t i = 0; i < chr_count; i++) _desc_str[1 + i] = str[i];
    }
    _desc_str[0] = (uint16_t)((TUSB_DESC_STRING << 8) | (2 * chr_count + 2));
    return _desc_str;
}

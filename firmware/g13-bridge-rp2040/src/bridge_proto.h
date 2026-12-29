#ifndef G13_BRIDGE_PROTO_H
#define G13_BRIDGE_PROTO_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

// Wire-compatible with Rust `g13-core::bridge_proto`!
#define BRIDGE_SYNC_0      0xA5
#define BRIDGE_SYNC_1      0x5A
#define BRIDGE_HEADER_LEN  5
#define G13_LCD_BYTES      960
#define G13_LCD_REPORT_LEN 992

#define G13_VID            0x046D
#define G13_PID            0xC21C

typedef enum {
    CMD_PING               = 0x01,
    CMD_PONG               = 0x02,
    CMD_PUSH_LCD_FULL      = 0x10,
    CMD_SET_RGB            = 0x11,
    CMD_SET_MLEDS          = 0x12,
    CMD_SET_ACTIVE_PROFILE = 0x20,
    CMD_SET_PURE_LOCK      = 0x21,
    CMD_INPUT_REPORT       = 0x30,
} bridge_cmd_t;

static inline uint8_t bridge_crc8(const uint8_t *data, size_t len) {
    uint8_t crc = 0;
    for (size_t i = 0; i < len; i++) {
        crc ^= data[i];
        for (int b = 0; b < 8; b++) {
            crc = (crc & 0x80) ? (uint8_t)((crc << 1) ^ 0x07) : (uint8_t)(crc << 1);
        }
    }
    return crc;
}

static inline size_t bridge_encode(uint8_t cmd, const uint8_t *payload, uint16_t len, uint8_t *out) {
    out[0] = BRIDGE_SYNC_0;
    out[1] = BRIDGE_SYNC_1;
    out[2] = cmd;
    out[3] = (uint8_t)(len & 0xFF);
    out[4] = (uint8_t)((len >> 8) & 0xFF);
    for (uint16_t i = 0; i < len; i++) {
        out[5 + i] = payload[i];
    }
    out[5 + len] = bridge_crc8(&out[2], (size_t)len + 3);
    return (size_t)len + 6;
}

#endif

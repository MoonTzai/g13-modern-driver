#ifndef TUSB_CONFIG_H
#define TUSB_CONFIG_H

// Native USB port (rhport 0) = Composite Device to PC (Keyboard + Gamepad + CDC Control)
// PIO-USB port    (rhport 1) = USB Host connected to physical Logitech G13 (046d:c21c)
#define CFG_TUSB_RHPORT0_MODE   (OPT_MODE_DEVICE | OPT_MODE_FULL_SPEED)
#define CFG_TUSB_RHPORT1_MODE   (OPT_MODE_HOST   | OPT_MODE_FULL_SPEED)
#define CFG_TUH_RPI_PIO_USB     1

#define CFG_TUD_ENDPOINT0_SIZE  64

// Device classes exposed to Windows 11 / BIOS / macOS / Linux / Steam Deck
#define CFG_TUD_HID             2   // HID0: Standard Boot Keyboard, HID1: Analog Gamepad
#define CFG_TUD_CDC             1   // CDC0: 60FPS LCD + RGB + Profile Sync control channel
#define CFG_TUD_HID_EP_BUFSIZE  64
#define CFG_TUD_CDC_RX_BUFSIZE  2048
#define CFG_TUD_CDC_TX_BUFSIZE  512

// Host classes for talking to Logitech G13
#define CFG_TUH_ENUMERATION_BUFSIZE 512
#define CFG_TUH_HUB             1
#define CFG_TUH_HID             4
#define CFG_TUH_HID_EPIN_BUFSIZE  64
#define CFG_TUH_HID_EPOUT_BUFSIZE 1024

#endif

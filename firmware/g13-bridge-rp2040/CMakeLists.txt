cmake_minimum_required(VERSION 3.13)

# Requires Raspberry Pi Pico SDK + Pico-PIO-USB
# Set PICO_SDK_PATH and PICO_PIO_USB_DIR in environment before building.
include($ENV{PICO_SDK_PATH}/external/pico_sdk_import.cmake)

project(g13_bridge_rp2040 C CXX ASM)
set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)

pico_sdk_init()

add_executable(g13_bridge_rp2040
    src/main.c
    src/usb_descriptors.c
)

target_include_directories(g13_bridge_rp2040 PRIVATE
    ${CMAKE_CURRENT_LIST_DIR}/src
    $ENV{PICO_PIO_USB_DIR}/src
)

target_compile_definitions(g13_bridge_rp2040 PRIVATE
    PIO_USB_USE_TINYUSB
    CFG_TUSB_MCU=OPT_MCU_RP2040
)

# Waveshare RP2040-PiZero: PIO USB D+ = GPIO 6 (D- = GPIO 7)
# Adafruit Feather RP2040 USB Host: PIO USB D+ = GPIO 16 (D- = GPIO 17), 5V enable = GPIO 18
if(DEFINED G13_BOARD_FEATHER_HOST)
    target_compile_definitions(g13_bridge_rp2040 PRIVATE
        G13_PIO_DP_PIN=16
        G13_VBUS_EN_PIN=18
    )
else()
    target_compile_definitions(g13_bridge_rp2040 PRIVATE
        G13_PIO_DP_PIN=6
        G13_VBUS_EN_PIN=-1
    )
endif()

add_subdirectory($ENV{PICO_PIO_USB_DIR} pico_pio_usb)

target_link_libraries(g13_bridge_rp2040 PRIVATE
    pico_stdlib
    pico_multicore
    tinyusb_device
    tinyusb_host
    tinyusb_board
    pico_pio_usb
)

pico_add_extra_outputs(g13_bridge_rp2040)

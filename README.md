# Rust Embassy Examples for Raspberry Pi Pico 2

This repository contains examples for the Raspberry Pi Pico 2 (RP2350) board, written in Rust using the [Embassy](https://embassy.dev/) async framework.

> 🎉 Featured on the [Adafruit blog](https://blog.adafruit.com/2026/06/10/rust-embassy-examples-for-raspberry-pi-pico-2/) (June 2026).

## Project generated

```shell
cargo generate --git https://github.com/ImplFerris/pico2-template.git --name rust-rpico2-embassy-examples
```

## Hardware

**Board:** Raspberry Pi Pico 2

- **MCU:** RP2350 (Dual-core Arm Cortex-M33 and RISC-V cores)
- **On-board peripherals:**
  - LED on GPIO25

### Pinout

![Raspberry Pi Pico 2 Pinout](https://www.raspberrypi.com/documentation/microcontrollers/images/pico-2-r4-pinout.svg)

### Common Pin Assignments

- **I2C pins:**
  - **I2C0 SDA:** GPIO4
  - **I2C0 SCL:** GPIO5
  - **I2C1 SDA:** GPIO2
  - **I2C1 SCL:** GPIO3
- **UART pins:**
  - **UART0 TX:** GPIO0, **UART0 RX:** GPIO1
  - **UART1 TX:** GPIO8, **UART1 RX:** GPIO9

## Examples

### I2C Examples

#### i2c_scan

Scans both I2C buses (all 128 addresses) and logs the address of every device that ACKs, using the Embassy async framework.

```bash
cargo run --example i2c_scan
```

**Pins:** I2C0 = GPIO4 (SDA) / GPIO5 (SCL), I2C1 = GPIO2 (SDA) / GPIO3 (SCL). Connect any I2C device to either bus.

#### hs3003_i2c

Reads temperature and humidity from an HS3003 sensor using the Embassy async framework.

```bash
cargo run --example hs3003_i2c
```

**Wiring (Arduino Modulino Thermo):**

```
     Modulino -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

**About HS3003:**

The Renesas HS3003 is a high-performance temperature and humidity sensor:
- Temperature range: -40°C to +125°C (±0.2°C accuracy)
- Humidity range: 0% to 100% RH (±1.5% accuracy)
- 14-bit resolution for both measurements
- Ultra-low power consumption

#### sht31_i2c

Reads temperature, relative humidity and dew point from a Seeed Studio [Grove SHT31](https://www.seeedstudio.com/Grove-Temperature-Humidity-Sensor-SHT31.html) sensor using the Embassy async framework and the `embedded-sht3x` driver (`async` feature). The address is fixed at `0x44`. Port of `sht31_i2c` from `rust-rpico2-discovery`.

```bash
cargo run --example sht31_i2c
```

**Wiring (Qwiic adapter):**

```
     Sensor -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

#### sht41_i2c

Reads temperature, relative humidity and dew point from an [Adafruit SHT41](https://www.adafruit.com/product/5776) (STEMMA QT / Qwiic) sensor using the Embassy async framework and the `sht4x` driver (`embedded-hal-async` feature). The address is `0x44`. It logs the sensor's serial number once at start-up. Port of `sht41_i2c` from `rust-rpico2-discovery`.

```bash
cargo run --example sht41_i2c
```

**Wiring (Qwiic/STEMMA QT):**

```
     Sensor -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

The SHT41 NAKs a read when no result is pending, so a read-probe scanner does not list it. This repo's `i2c_scan` probes writes and finds it at `0x44`.

#### st25dv16k_i2c

Talks to an [Adafruit ST25DV16K I2C RFID EEPROM](https://www.adafruit.com/product/4701) breakout (dynamic NFC tag, STEMMA QT / Qwiic) using the Embassy async framework. There is no driver crate for the chip, so the example carries a few async register helpers. It reads the identity registers (IC reference, UID, memory size), dumps and decodes the capability container and NDEF URI record in user memory, and watches `EH_CTRL_Dyn` to log when an RF field (a phone) appears. Set `WRITE_NDEF` to `true` to replace the NDEF record with `URI` from the I2C side; the tag ships with `http://www.st.com/st25`. Port of `st25dv16k_i2c` from `rust-rpico2-discovery`.

```bash
cargo run --example st25dv16k_i2c
```

**Addresses:** `0x53` user memory and dynamic registers, `0x57` system configuration. The product page also lists `0x2D`, which ACKs but is not described in the datasheet.

**Wiring (Qwiic/STEMMA QT):**

```
     Tag    -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

#### modulino_*_i2c (Arduino Modulino boards, `modulino` 0.5 in async mode)

One example per Modulino board, using the [`modulino`](https://crates.io/crates/modulino) crate with `default-features = false` (every driver on `embedded-hal-async`) and `I2c::new_async` at 100 kHz. Connect one board at a time to I2C0 (SDA = GPIO4, SCL = GPIO5) with a Qwiic cable.

| Example | Board | What it does |
| :--- | :--- | :--- |
| `modulino_knob_i2c` | Knob | logs the value and the press |
| `modulino_buttons_i2c` | Buttons | logs A, B, C and lights the LEDs |
| `modulino_thermo_i2c` | Thermo | detects HS3003 (V1, 0x44) or SHT3x (V0.5 and later, 0x45), logs temperature and humidity |
| `modulino_movement_i2c` | Movement | logs acceleration and angular velocity |
| `modulino_distance_i2c` | Distance | interrupt-clear check (200 reads), then distances |
| `modulino_light_i2c` | Light | reads back the gain and rate registers, logs lux and RGB |
| `modulino_led_matrix_i2c` | LED matrix | 20 mode switches with a frame after each |
| `modulino_pixels_i2c` | Pixels | red, green, blue, then a white chase |
| `modulino_buzzer_i2c` | Buzzer | three notes, a steady tone, silence |
| `modulino_vibro_i2c` | Vibro | gentle, strong, then a medium buzz stopped by `off()` |
| `modulino_joystick_i2c` | Joystick | logs position and button |
| `modulino_latch_relay_i2c` | LatchRelay | on, off, reading the state in between |
| `modulino_hub_i2c` | Hub | finds a Knob behind one of the eight ports |
| `modulino_motors_i2c` | Motors | speeds for motor A, B and both, telemetry |

```bash
cargo run --release --example modulino_knob_i2c
```

Run on a Raspberry Pi Pico 2 in December 2026 (the Motors board had no external power, so only the bus path was checked).

#### adxl345_i2c

Reads accelerometer data from an ADXL345 sensor over I2C0 using Embassy.

```bash
cargo run --example adxl345_i2c
```

**Wiring:**

```
     ADXL345 -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

**About ADXL345:**

The ADXL345 is a small, thin, low power, 3-axis accelerometer with high resolution (13-bit) measurement at up to ±16 g. Digital output data is formatted as 16-bit twos complement and is accessible through either an SPI (3- or 4-wire) or I2C digital interface.

#### pn532_uid_i2c

Reads the UID, ATQA and SAK of an ISO14443A card with a PN532 NFC module over I2C0 using Embassy. The `pn532` crate is blocking, so the example uses embassy-rp's blocking I2C. This example is configured for devices on `I2C0` with an address of `0x24`.

```bash
cargo run --example pn532_uid_i2c
```

**Wiring with Qwiic:**

```
     PN532 -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

Set the module's mode switches to I2C (channel 1 ON, channel 2 OFF) and power-cycle it. The module keeps its state across Pico resets, so power-cycle it (unplug the Qwiic cable) after an interrupted run. See the header of the example for more troubleshooting notes.

#### pn532_ntag_i2c

Dumps an NTAG21x tag and decodes its NDEF records with a PN532 NFC module over I2C0 using Embassy. Set `WRITE_URI` to `true` to write a URI record. Wiring is the same as `pn532_uid_i2c`.

```bash
cargo run --example pn532_ntag_i2c
```

#### pn532_mifare_classic_i2c

Dumps a Mifare Classic 1K card with a PN532 NFC module over I2C0 using Embassy, trying a list of well-known default keys per sector. Read-only. Wiring is the same as `pn532_uid_i2c`.

```bash
cargo run --example pn532_mifare_classic_i2c
```

#### st25r3916_uid_i2c

Reads the UID, ATQA and SAK of an ISO14443A card with an M5Stack NFC Universal Unit (ST25R3916) over I2C0 using Embassy. The driver is `rnfc-st25r39`/`rnfc` from a fork of `embassy-rs/rnfc` ([melastmohican/rnfc](https://github.com/melastmohican/rnfc), branch `m5nfc-patches`). This example is configured for devices on `I2C0` with an address of `0x50`.

```bash
cargo run --example st25r3916_uid_i2c
```

**Wiring with Qwiic:**

```
     NFC unit -> RPi Pico 2
----------    --------------
GND (black) -> GND
VCC (red)   -> 3.3V
SCL (yellow)-> GPIO5 (Pin 7) (I2C0 SCL)
SDA (blue)  -> GPIO4 (Pin 6) (I2C0 SDA)
```

The unit has no IRQ line, so the driver polls the chip's interrupt registers. Hold the card flat against the antenna. Checked with an NTAG215: `UID [04, 64, 31, 66, d3, 2a, 81] (7 bytes), ATQA 0x0044, SAK 0x00`.

#### st25r3916_ntag_i2c

Identifies an NTAG21x with the M5Stack NFC Universal Unit (ST25R3916) over I2C0 using Embassy: dumps the memory, decodes the NDEF records and runs `GET_VERSION`, `READ_SIG` and `READ_CNT`. Set `WRITE_URI` to `true` to write a URI record (overwrites the NDEF message). Wiring is the same as `st25r3916_uid_i2c`.

```bash
cargo run --example st25r3916_ntag_i2c
```

Writing needs the Type 2 WRITE patch in the `rnfc` fork: the tag answers with a 4-bit ACK that upstream reports as a receive error. Checked with an NTAG215: dump, NDEF URI decode, `GET_VERSION` and a write/read-back of the URI record all work. `READ_CNT` answers with a NAK on that tag, which is reported as `not readable`.

#### st25r3916_mifare_classic_i2c

Dumps a Mifare Classic 1K card with the M5Stack NFC Universal Unit (ST25R3916) over I2C0 using Embassy, trying a list of well-known default keys per sector. Read-only. Wiring is the same as `st25r3916_uid_i2c`.

```bash
cargo run --example st25r3916_mifare_classic_i2c
```

The ST25R3916 has no Mifare Classic engine, so the example brings its own software Crypto1 and drives the chip's registers directly (through `Raw::interface()`) for the anticollision, the three-pass authentication and the encrypted block reads. The parity bits of an encrypted frame are supplied by the firmware as a 9-bit-per-byte FIFO bitstream; received parity errors are expected there and the decrypted CRC decides.

Checked with a Mifare Classic 1K (UID `50:61:78:58`, SAK 0x08, factory key): 16 of 16 sectors dumped, read-only.

#### st25r3916_emulate_ndef_i2c
Makes the M5Stack NFC Universal Unit (ST25R3916) act as an NFC Forum Type 4 tag holding one NDEF URI record (`https://www.rust-lang.org`) over I2C0 using Embassy. A phone can read it, and write a new message to it. Wiring is the same as `st25r3916_uid_i2c`.

```bash
cargo run --example st25r3916_emulate_ndef_i2c
```

Open NFC Tools on the phone, tap Read, then hold the phone against the antenna. The example emulates for 30 s, prints the event log (state changes and every frame in and out, with timestamps), the number of frames answered and the NDEF message now in the file, then starts again. Start the scan before bringing the phone close, or an iPhone opens Wallet.

The chip answers REQA and anticollision by itself. The firmware has about 5 ms per reply, so it drives the chip registers directly (`Raw::interface()` in the `rnfc` fork) and logs only after each round. This example is a folder (`examples/st25r3916_emulate_ndef_i2c/`) with `main.rs`, `listener.rs`, `isodep.rs`, `apps.rs` and `target.rs`; the state machine is ported from the `m5nfc-st25r3916-experiments` project. Checked with an iPhone and NFC Tools: the phone shows an ISO 7816 tag, serial `04:11:22:33:44:55:66`, size 18 bytes, writable, `Record 1 - https://www.rust-lang.org`. Writing from the phone to the tag has not been tried here.

### SPI Display Examples

#### zermatt

Displays a 320x240 image of Zermatt on the Adafruit 2.2" TFT LCD display in landscape mode.

```bash
cargo run --example zermatt
```

**Wiring (Eye-SPI Breakout):**

```
     Raspberry Pi Pico 2              Eye-SPI Breakout
   +-----------------------+      +---------------------------+
   |                       |      |                           |
   |  3V3 (Pin 36) --------+------+-> VIN   (Red Wire)        |
   |  GND (Pin 38) --------+------+-> GND   (Black Wire)      |
   |  GPIO18 (Pin 24) -----+------+-> SCK   (Blue Wire)       |
   |  GPIO19 (Pin 25) -----+------+-> MOSI  (Green Wire)      |
   |  GPIO16 (Pin 21) -----+------+-> MISO  (Yellow Wire)     |
   |  GPIO20 (Pin 26) -----+------+-> DC    (White Wire)      |
   |  GPIO21 (Pin 27) -----+------+-> RST   (Orange Wire)     |
   |  GPIO17 (Pin 22) -----+------+-> TCS   (Blue Wire)       |
   |                       |      |                           |
   +-----------------------+      +---------------------------+
```

#### zermatt_snow

Displays a 320x240 image of Zermatt on the Adafruit 2.2" TFT LCD display with animated falling snow, utilizing a physics engine and the Embassy async framework to draw to an off-screen `lcd-async` framebuffer and dispatch via DMA without blocking the CPU.

```bash
cargo run --example zermatt_snow
```

Wiring is identical to the `zermatt` example.

#### Waveshare 0.96" ST7735S Display Examples

The workspace includes examples for the Waveshare 0.96" 80x160 ST7735S LCD module built with both the **`display-driver`** async framework (`st7735_dd_*`) and the **`mipidsi`** driver crate (`st7735_mipi_*`).

**Common Wiring for Waveshare 0.96" ST7735S LCD:**

```text
     Raspberry Pi Pico 2          Waveshare 0.96" ST7735S LCD
   +-----------------------+      +---------------------------+
   |                       |      |                           |
   |  3V3 (Pin 36) --------+------+-> VCC                     |
   |  GND (Pin 38) --------+------+-> GND                     |
   |  GPIO17 (Pin 22) -----+------+-> CS                      |
   |  GPIO21 (Pin 27) -----+------+-> RST                     |
   |  GPIO20 (Pin 26) -----+------+-> DC                      |
   |  GPIO19 (Pin 25) -----+------+-> DIN(MOSI)               |
   |  GPIO18 (Pin 24) -----+------+-> CLK(SCK)                |
   |  GPIO14 (Pin 19) -----+------+-> BL (Backlight)          |
   |                       |      |                           |
   +-----------------------+      +---------------------------+
```

##### st7735_dd_ferris

Draws the Ferris mascot and Rust logo BMP images on the 80x160 ST7735S display using the async `display-driver` crate stack (`display-driver`, `display-driver-spi`, `display-driver-st7735`).

```bash
cargo run --example st7735_dd_ferris
```

##### st7735_dd_animation

Runs a smooth 30 FPS geometric pattern animation (rotating circles, pulsating center ring, and expanding corner accents) rendered into a 160x80 framebuffer and flushed asynchronously via `display-driver`.

```bash
cargo run --example st7735_dd_animation
```

##### st7735_mipi_ferris

Draws the Ferris mascot and Rust logo BMP images using the `mipidsi` display driver crate and `display-interface-spi`.

```bash
cargo run --example st7735_mipi_ferris
```

##### st7735_mipi_text

Draws text header banners, a separator line, colored geometric shapes, and bottom text labels using `mipidsi` and `display-interface-spi`.

```bash
cargo run --example st7735_mipi_text
```

##### st7735_slint

Runs the **[Slint UI framework](https://slint.dev/)** in `no_std` mode using its built-in software renderer, rendering an interactive animated Slint component (custom colors, typography, properties, and layout) flushed via `display-driver`.

- **Slint Website:** <https://slint.dev/>
- **Slint Documentation:** <https://slint.dev/docs>
- **Slint Software Renderer Docs:** <https://slint.dev/docs/rust/slint/platform/software_renderer/index.html>

```bash
cargo run --example st7735_slint
```

#### GC9A01 240x240 Round LCD Display Examples

The workspace includes examples for 240x240 GC9A01 round LCD displays built with both the **`display-driver`** async framework (`gc9a01_dd_*`) and the **`mipidsi`** driver crate (`gc9a01_mipi_*`).

**Common Wiring for GC9A01 240x240 Round LCD:**

```text
     Raspberry Pi Pico 2           GC9A01 240x240 Round LCD
   +-----------------------+      +---------------------------+
   |                       |      |                           |
   |  3V3 (Pin 36) --------+------+-> VCC                     |
   |  GND (Pin 38) --------+------+-> GND                     |
   |  GPIO17 (Pin 22) -----+------+-> CS                      |
   |  GPIO21 (Pin 27) -----+------+-> RST                     |
   |  GPIO20 (Pin 26) -----+------+-> DC                      |
   |  GPIO19 (Pin 25) -----+------+-> SDA(MOSI)               |
   |  GPIO18 (Pin 24) -----+------+-> SCL(SCK)                |
   |                       |      |                           |
   +-----------------------+      +---------------------------+
```

**Breadboard Layout:**

![GC9A01 Breadboard Wiring Layout](rpico2_gc9a01_bb.png)

##### gc9a01_dd_ferris

Draws the Ferris mascot and Rust logo BMP images on the round 240x240 GC9A01 display using the async `display-driver` crate stack (`display-driver`, `display-driver-spi`, `display-driver-gc9a01`).

```bash
cargo run --example gc9a01_dd_ferris
```

##### gc9a01_dd_concentric

Renders a 4x4 Bayer dithered concentric radial gradient (golden-yellow to purple) with a shadow text overlay on the 240x240 GC9A01 display using `display-driver`.

```bash
cargo run --example gc9a01_dd_concentric
```

##### gc9a01_mipi_ferris

Draws the Ferris mascot and Rust logo BMP images on the 240x240 GC9A01 display using `mipidsi` and `display-interface-spi`.

```bash
cargo run --example gc9a01_mipi_ferris
```

#### Adafruit 1.14" Color Newxie ST7789 Display Examples

##### newxie_dd_thermometer

Reads temperature and pressure from an Adafruit BMP580 sensor over I2C and displays an analog-style thermometer graphic with cycling digital measurements (Fahrenheit, Celsius, pressure hPa, sensor ID) on an Adafruit 1.14" 240x135 ST7789 display using `display-driver` (`display-driver-st7789`).

```bash
cargo run --example newxie_dd_thermometer
```

### E-Paper Examples (epdsi)

Async twins of every e-paper example in [`rust-rpico2-discovery`](https://github.com/melastmohican/rust-rpico2-discovery) — same board, same panels, same wiring, same content and phases; only the transport differs (`embassy-rp`'s async SPI/GPIO instead of `rp235x-hal`'s blocking API, `epdsi` built with `default-features = false, features = ["graphics"]`). See that repo's README for full per-panel narrative (refresh-mode behavior, ink polarity, timing notes, provenance caveats) — not repeated here.

Fourteen use the [Good Display DESPI-C02 adapter board](https://www.good-display.com/product/516.html); four (the Pervasive Displays panels) use the EXT3-1 board with a 10-way rainbow cable.

**Wiring (DESPI-C02 adapter board):**

| Pico 2 Pin       | DESPI-C02 Pin / Function |
|------------------|--------------------------|
| 3V3 (Pin 36)     | VCC                      |
| GND (Pin 38)     | GND                      |
| GPIO11 (Pin 15)  | RST                      |
| GPIO12 (Pin 16)  | DC                       |
| GPIO13 (Pin 17)  | BUSY                     |
| GPIO16 (Pin 21)  | MISO                     |
| GPIO17 (Pin 22)  | CS                       |
| GPIO18 (Pin 24)  | SCK                      |
| GPIO19 (Pin 25)  | MOSI                     |

**Wiring (EXT3-1/EPDK, 10-way rainbow cable):**

| Pico Pin        | Cable Color | EXT3 Pin / Function    |
|-----------------|-------------|-------------------------|
| 3V3 (Pin 36)    | Black       | 1 / VCC                 |
| GPIO18 (Pin 24) | Brown       | 2 / SCK (SPI Clock)     |
| GPIO13 (Pin 17) | Red         | 3 / BUSY                |
| GPIO12 (Pin 16) | Orange      | 4 / DC (Data/Cmd)       |
| GPIO11 (Pin 15) | Yellow      | 5 / RST (Reset)         |
| GPIO16 (Pin 21) | Green       | 6 / MISO                |
| GPIO19 (Pin 25) | Blue        | 7 / MOSI                |
| NC              | Violet      | 8 / FCSM (Flash CS, unused) |
| GPIO17 (Pin 22) | Grey        | 9 / ECSM (Display CS)   |
| GND (Pin 38)    | White       | 10 / GND                |

> **EXT3-1 J3 jumper:** OPEN (10 µH) for panels ≤ 3.7" (`E2266KS0C1`, `E2290KS0F1`, `E2154QS0F1`); CLOSED (47 µH) for `E2417QS0A3` (4.2"). Wrong setting chokes the DC-DC booster on current bursts, causing voltage sags and BUSY hangs.

#### epdsi_jd79661_zjy122250

Good Display ZJY122250-0213AJH-E5 2.13" Quad-Color (Black/White/Yellow/Red, 122×250), `Jd79661Controller`. Before the refresh it reads the panel's `R70H` revision register and logs which unit it is (`09 01 01` on the Adafruit `ZJY122250` unit; an F52 unit reads `09 02 01` or `89 02 01` and the log says to use `jd79676_gdey0213f52_epd`). It needs `epdsi` 0.8.1 or later for the read. Verified async on a Pico 2 (RP2350) with an Adafruit unit on 12 Oct 2026: `R70H` read `09 01 01`. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_jd79661_zjy122250
```

#### epdsi_jd79661_gdey029f52

Good Display GDEY029F52 2.9" Quad-Color (Black/White/Yellow/Red, 128×296), `Jd79661Controller`. Draws two pages with a 20 s rest between them: a geometry check (border, red corner square, black, yellow and red bands), then the usual demo page. Each full refresh takes about 16 s, so don't loop it. Before the refresh it reads the panel's `R70H` revision register and logs which unit it is (`83 02 01` on the `029SW-F52-B2` unit). Check the rear sticker: a `GDEY029F51H` (JD79667, 168×384) is a different product and won't draw correctly here. Needs the `GDEY029F52` panel type, which is newer than `epdsi` 0.10.1. Verified async on a Pico 2 (RP2350) on 5 Nov 2026: `R70H` read `83 02 01` and both pages drew cleanly. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_jd79661_gdey029f52
```

#### epdsi_jd79667_gdey029f51h

Good Display GDEY029F51H 2.9" Quad-Color (Black/White/Yellow/Red, 168×384), `Jd79667Controller`. Draws two pages with a 20 s rest between them: a geometry check, then the usual demo page. Each full refresh takes about 16 s, so don't loop it. Before the refresh it reads the panel's `R70H` revision register and logs which unit it is (`85 02 01` on the `029SW-F51H-B2` unit). Check the rear sticker: a `GDEY029F52` (JD79661, 128×296) needs `epdsi_jd79661_gdey029f52` instead. The F51H flex tail has rear contacts, so top-contact-only 24-pin sockets need a Type-D FFC cable. Needs `epdsi` 0.10.5 or later. Verified async on a Pico 2 (RP2350) on 5 Dec 2026: `R70H` read `85 02 01` and both pages drew cleanly. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_jd79667_gdey029f51h
```

#### epdsi_uc8179_gdey075t7

Async twin of `uc8179_gdey075t7_epd` in `rust-rpico2-discovery`: the 7.5" 800x480 monochrome panel (Good Display `GDEY075T7`, here a SeekInk `HINK-T075A04-A0` module) on `Uc8179Controller`. Ten labelled screens: full, fast, base map, whole-frame partial, then six windowed partial updates with the logos swapping places. Needs `epdsi` 0.10.6 or later. Verified async on a Pico 2 (RP2350) on 5 Dec 2026. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_uc8179_gdey075t7
```

#### epdsi_uc8179_gdey075t7_gray4

The same panel in 4-level grayscale (`Uc8179RefreshMode::Gray4`), on the chip's built-in waveform. About 4 s per refresh. Needs `epdsi` 0.10.6 or later. Verified async on a Pico 2 on 5 Dec 2026.

```bash
cargo run --example epdsi_uc8179_gdey075t7_gray4
```

#### epdsi_uc8179_gdey075t7_macpaint

Async twin of `uc8179_gdey075t7_macpaint`: the MacPaint canvas and the 361-point "hello" stroke on the 7.5" panel, drawn with windowed partial updates, 5 points per update (73 updates at about 850 ms each). Needs `epdsi` 0.10.6 or later. Verified async on a Pico 2 on 5 Dec 2026.

```bash
cargo run --release --example epdsi_uc8179_gdey075t7_macpaint
```


#### epdsi_jd79676_gdey0213f52

Good Display GDEY0213F52 2.13" Quad-Color (Black/White/Yellow/Red, 122×250), `Jd79676Controller` (JD79676A). Same `FPC-J002` ribbon stamp as the GDEY0213F51 (JD79661); check the rear sticker (`0213SW-F52-B2`) to pick the right example. Full refresh takes about 11 s per the datasheet (15.9 s measured on an RP2040). Needs `epdsi` 0.7 or newer. Verified on a Pico 2 (RP2350). Before the refresh it reads the panel's `R70H` revision register and logs which unit it is. A second phase refreshes again with `Jd7966xRefreshMode::Fast` and logs both times; that phase needs `epdsi` 0.8.1 or later. Verified async on a Pico 2 (RP2350) with a Good Display unit on 12 Oct 2026: `R70H` read `89 02 01`, Full 15920 ms, Fast 10951 ms. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_jd79676_gdey0213f52
```

#### epdsi_ist7163_gdem037f51

Good Display GDEM037F51 3.7" Quad-Color (Black/White/Yellow/Red, 240×416, Waveshare *3.7inch e-Paper (G)*), `Ist7163Controller` (IST7163). Not the JD79661 family: PWR and BTST differ in length and the init runs two test-mode register banks. Full refresh takes about 20 s. Needs the `epdsi` release that adds `Ist7163Controller` (0.7.1). Verified on a Pico 2 (RP2350). Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ist7163_gdem037f51
```

#### epdsi_jd79660_gdem0154f51h

Good Display GDEM0154F51H 1.54" Quad-Color (Black/White/Yellow/Red, 200×200, Waveshare *1.54inch e-Paper (G)*), `Jd79660Controller` — shares its SPI register table with `Jd79661Controller` (both wrap `Jd7966xController`), differing only in which registers `init_sequence` writes. Wiring: DESPI-C02, above.

> Not independently confirmed on hardware in this repo or in `rust-rpico2-discovery`'s own doc for the blocking twin — build and flash to verify before relying on it.

```bash
cargo run --example epdsi_jd79660_gdem0154f51h
```

#### epdsi_ssd2681_gdem0154f61h

Good Display GDEM0154F61H 1.54" Quad-Color (Black/White/Yellow/Red, 200×200, rear marking `0154SW-F61H-B2`), `Ssd2681Controller`, async. Not the same panel as `GDEM0154F51H`: different IC and a different init, so it needs its own controller. Two phases: a full refresh with `Ssd2681RefreshMode::Full`, then the same frame refreshed with `Ssd2681RefreshMode::Fast`, with both timed in the log. Wiring: DESPI-C02, as above. Needs `epdsi` 0.9.2 or later. The blocking twin is bench verified on an XIAO ESP32-C3 (Full 20588 ms, Fast 12338 ms, clean colours); this async example, run on a Pico 2 on 17 Oct 2026, measured Full 20597 ms and Fast 12343 ms.

```bash
cargo run --example epdsi_ssd2681_gdem0154f61h
```

#### epdsi_ssd1681_gdem0154z90

Dalian Good Display GDEM0154Z90 1.54" Tri-Color (200×200), `Ssd1681Controller`. Full Tri-Color content plus a partial *window* refresh loop — no fast/differential waveform on this panel, every update takes ~14 s. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1681_gdem0154z90
```

#### epdsi_ssd1681_gdem0154z90_tri_epd

Full-parity companion to `epdsi_ssd1681_gdem0154z90` — same content, same hardware — drawn entirely through `PageBufferPair`/`TriColor` instead of two separate `PageBuffer`s. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1681_gdem0154z90_tri_epd
```

#### epdsi_ssd1680_gdem0213b74

Dalian Good Display GDEM0213B74 2.13" Monochrome (122×250), `Ssd1680Controller`. Full refresh, then a fast *differential* partial-window logo-swap loop, then a full-waveform cleanup pass. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdem0213b74
```

#### epdsi_ssd1680_gdem0213b74_gray4

Companion to `epdsi_ssd1680_gdem0213b74`: drives the panel's 4-level grayscale mode (White/Light/Dark/Black) instead of plain monochrome. `GDEM0213B74::GRAY4` is Adafruit_EPD-sourced, byte-identical to `GDEY0266T90::GRAY4` below. Layout is sized for this panel's narrower 122px width (single-letter swatch labels, three rings instead of four); see the module doc for the text-fit math. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdem0213b74_gray4
```

#### epdsi_ssd1680_gdey0213b74

Dalian Good Display GDEY0213B74 2.13" Monochrome (122×250, flex `FPC-A002`), the GDEM0213B74's successor, on `Ssd1680Controller`. Same three-phase content as the GDEM example. Needs `epdsi` 0.10.4 or later. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0213b74
```

#### epdsi_ssd1680_gdey0213b74_gray4

4-level grayscale (White/Light/Dark/Black) on the GDEY0213B74, using the same Adafruit_EPD-sourced `GRAY4` bundle as the GDEM0213B74. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0213b74_gray4
```

#### epdsi_ssd1680_gdey0213b74_refresh_bench

Times `Full`, `FastFull` and `Partial` on the GDEY0213B74. Each mode starts with an untimed clean `Full` refresh, then runs four timed updates that alternate two half-black/half-white frames, so ghosting from the previous frame is easy to see on video. Timings cover the `refresh()` call only. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0213b74_refresh_bench
```

#### epdsi_ssd1680_gdey0266z90

Good Display GDEY0266Z90 2.66" Tri-Color (Black/White/Red, 152×296), `Ssd1680Controller`. Demonstrates every refresh mode the SSD1680 exposes for a Tri-Color panel: `Full`, a partial window loop, `FastFull`, and `BaseMap`/`Partial` at their real (non-differential on colour glass) cost. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0266z90
```

#### epdsi_ssd1680_gdey0266z90_tri_epd

Full-parity companion to `epdsi_ssd1680_gdey0266z90` — drawn entirely through `PageBufferPair`/`TriColor`. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0266z90_tri_epd
```

#### epdsi_ssd1680_gdey0266t90

Good Display GDEY0266T90 / Waveshare 2.66" e-Paper, Monochrome (152×296), `Ssd1680Controller` — a different, monochrome-only glass from the Tri-Color `GDEY0266Z90` above, same nominal size and controller. Genuinely fast: real Full and Partial (differential) refresh. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0266t90
```

#### epdsi_ssd1680_gdey0266t90_gray4

Companion to `epdsi_ssd1680_gdey0266t90` — drives the panel's 4-level grayscale mode (White/Light/Dark/Black) instead of plain monochrome. `GDEY0266T90::GRAY4` is Adafruit_EPD-sourced, not Good Display/Waveshare material. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1680_gdey0266t90_gray4
```

#### epdsi_ssd1685_gdey0266t90h

Async counterpart to `rust-rpico2-discovery`'s `ssd1685_gdey0266t90h_epd`. Good Display GDEY0266T90H 2.66" Monochrome (184×360), `Ssd168xController` with `Ssd168xVariant::Ssd1685`. A different glass from `GDEY0266T90` (SSD1685, not SSD1680), so the wrong variant renders badly rather than erroring. Same three phases as `epdsi_ssd1680_gdey0266t90`: full frame, a partial-window logo-swap loop, a full-waveform cleanup pass. Needs `epdsi` 0.8.0 or later, so this repo carries a temporary `[patch.crates-io]` path override until that release. Hardware-verified on the Pico 2 (RP2350, async), 11 Oct 2026, for Phases 1 to 3. A Phase 4 `FastFull` pass measured **1677 ms against 1190 ms for Full** on this build (1678 against 1191 in the blocking example), so on this panel at room temperature it is slower, not faster.

```bash
cargo run --example epdsi_ssd1685_gdey0266t90h
```

#### epdsi_uc8151d_gdew0215t12

Good Display GDEW0215T12 2.15" Monochrome (112×208), `Uc8151dController`, async. Four screens held 1.5 s each: a full refresh on the OTP waveform, a whole-frame partial, and two windowed partial updates of a counter band, then deep sleep. BUSY is active-**low**, and the SPI clock is 4 MHz because this chip's serial write cycle is at least 100 ns. Needs `epdsi` 0.9.1 or later. The blocking twin is bench verified on an XIAO ESP32-C3 with the Seeed ePaper Driver Board; this async example completed a run on the Pico 2 with no errors.

```bash
cargo run --example epdsi_uc8151d_gdew0215t12
```

#### epdsi_uc8175_gdew0102i4fc

Good Display GDEW0102I4FC 1.02" Monochrome (80×128), `Uc8175Controller`, async, on the `DESPI-C102` adapter (30-pin FPC). Clears to white, then draws a header with the Rust and Ferris logos, using two full refreshes (this panel has no partial refresh), then deep sleep. BUSY is active-**low** and the SPI clock is 4 MHz. Needs `epdsi` 0.9.5 or later. Bench verified on the Pico 2 on 2 Nov 2026; the blocking twin also ran on an XIAO ESP32-C3 and a Pico 2. If the panel shows only noise, reseat the 30-pin FPC.

```bash
cargo run --example epdsi_uc8175_gdew0102i4fc
```

#### epdsi_uc8253_gdey037t03

Dalian Good Display GDEY037T03 3.7" Monochrome (240×416), `Uc8253Controller`. Full refresh, a partial-window logo-swap loop, and a full-waveform cleanup pass. BUSY is active-**low** on this controller. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_uc8253_gdey037t03
```

#### epdsi_uc8253_se0352n14

Waveshare 3.52" e-Paper (B) SE0352N14-TNG-A0 Tri-Color (240×360), `Uc8253Controller` with `Uc8253Variant::Se0352n14` — the variant is not optional: this panel disagrees with `GDEY037T03` on RAM plane routing and ink polarity despite sharing the same controller. Full refresh only (~16-20 s); do not loop, Waveshare specify ≥180 s between refreshes. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_uc8253_se0352n14
```

#### epdsi_uc8253_se0352n14_tri_epd

Full-parity companion to `epdsi_uc8253_se0352n14` — drawn entirely through `PageBufferPair`/`TriColor`; uses `PlanePolarity::UC8253` (the one panel where *both* planes are inverted). Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_uc8253_se0352n14_tri_epd
```

#### epdsi_ssd1677_gdeq0426t82

Dalian Good Display GDEQ0426T82 4.26" Monochrome (800×480), `Ssd1677Controller`. Renders portrait (480×800, ribbon at bottom) via `DisplayRotation::Rotate270`; the panel's reversed gates are compensated in software inside `Ssd1677Controller` (transparent to callers). Full refresh, then a differential logo-swap loop, then a full-waveform cleanup pass. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1677_gdeq0426t82
```

#### epdsi_ssd1683_gdey042t81

Async counterpart to `rust-rpico2-discovery`'s `ssd1683_gdey042t81_epd`. Good Display GDEY042T81 4.2" Monochrome (400×300), `Ssd168xController` with `Ssd168xVariant::Ssd1683`. Not the `GDEY042T81-FL02` front-light variant. Four phases: full frame, a partial-window logo-swap loop, a full-waveform cleanup pass, then a timed `FastFull` redraw. Needs `epdsi` 0.10.1 or later. Hardware-verified on the Pico 2 (RP2350, async), 4 Nov 2026: **Full 1584 ms, Partial 410 ms, FastFull 1665 ms**, within 2 ms of the blocking example.

```bash
cargo run --example epdsi_ssd1683_gdey042t81
```

Wiring as for `epdsi_ssd1685_gdey0266t90h`.


#### epdsi_ssd1683_gdey042t81_gray4

Async counterpart to `rust-rpico2-discovery`'s `ssd1683_gdey042t81_gray4_epd`. 4-level grayscale through `Ssd168xRefreshMode::Gray4Otp` (the SSD1683's built-in waveform, no LUT), from Good Display's own `EPD_HW_Init_4G` demo. Two screens: banner and swatch, then concentric rings. Hardware-verified on the Pico 2 (RP2350, async), 4 Nov 2026: both screens render correctly.

```bash
cargo run --example epdsi_ssd1683_gdey042t81_gray4
```

Wiring as for `epdsi_ssd1683_gdey042t81`.


#### epdsi_ssd1677_gdeq0426t82_gray4

Companion to `epdsi_ssd1677_gdeq0426t82` — drives the panel's 4-level grayscale mode. `GDEQ0426T82::GRAY4` is Adafruit_EPD-sourced, not Seeed/Good Display material, and — unlike `GDEY0266T90`'s single-pass Gray4 mode above — needs a **two-pass** refresh (`Ssd1677RefreshMode::Gray4Preclear` then `Gray4`, with an LUT/voltage-register reload between). Confirmed rendering four distinct gray levels correctly on this board. Wiring: DESPI-C02, above.

```bash
cargo run --example epdsi_ssd1677_gdeq0426t82_gray4
```

#### epdsi_ssd1677_gdeq0426t82_macpaint

Async counterpart to `ssd1677_gdeq0426t82_macpaint` in `rust-rpico2-discovery` — upiir's "hello" handwriting animation on a 640×480 MacPaint canvas, one fast full refresh followed by 361 windowed `0xFC` partial updates. Same driver call sequence, every `epdsi` call `.await`ed. Runs in the panel's native 800×480 landscape orientation (no rotation). **Confirmed on hardware** (Pico 2, 17 Oct 2026). Wiring: DESPI-C02, above.

```bash
cargo run --release --example epdsi_ssd1677_gdeq0426t82_macpaint
```

#### epdsi_pdi_e2266ks0c1

Pervasive Displays E2266KS0C1 2.66" Monochrome, `PervasiveBwController` (Driver C). Both Normal Full Refresh and Fast Differential Refresh. Wiring: EXT3-1/EPDK, above (J3 open).

```bash
cargo run --example epdsi_pdi_e2266ks0c1
```

#### epdsi_pdi_e2290ks0f1

Pervasive Displays E2290KS0F1 2.90" Monochrome (Driver F COG), `PervasiveBwController`. Both Normal Full Refresh and Fast Differential Refresh. Wiring: EXT3-1/EPDK, above (J3 open).

```bash
cargo run --example epdsi_pdi_e2290ks0f1
```

#### epdsi_pdi_e2154qs0f1

Pervasive Displays E2154QS0F1 1.54" Quad-Color (BWRY / Spectra-4, Driver F COG, 152×152), `PervasiveBwryController`. Bit-banged 3-wire OTP register read, 2bpp packed BWRY frame buffers (5,776 bytes). Wiring: EXT3-1/EPDK, above (J3 open).

```bash
cargo run --example epdsi_pdi_e2154qs0f1
```

#### epdsi_pdi_e2417qs0a3

Pervasive Displays E2417QS0A3 4.20" Quad-Color (BWRY / Spectra-4, Driver A COG, 400×300), `PervasiveBwryController`. Bit-banged 3-wire OTP register read, 2bpp packed BWRY frame buffers (30,000 bytes). Wiring: EXT3-1/EPDK, above (**J3 closed**).

```bash
cargo run --example epdsi_pdi_e2417qs0a3
```

### 1-Wire Examples

#### ds18b20

Reads temperature from a DS18B20 waterproof temperature sensor probe over a 1-Wire bus using Embassy. It utilizes a custom, cycle-accurate `PreciseDelay` implementation to achieve jitter-free sub-microsecond timing required by the 1-Wire protocol on the RP2350's Cortex-M33 core.

```bash
cargo run --example ds18b20
```

**Wiring Schematic:**

```text
                              Raspberry Pi Pico 2
                           +-----------------------+
                           |                       |
                           | [ ] 1      40 [ ] USB |
                           | [ ] 2      39 [ ]     |
                           | [ ] 3      38 [G]ND --+-------+ (black)
                           | [ ] 4      37 [ ]     |       |
                           | [ ] 5      36 [3]V3 --+---+   |
                           |  ...        ...       |   |   |
                           | [ ] 20     21 [ ] ----+---+---|---+ (white, GPIO16)
                           +-----------------------+   |   |   |
                                                       |   |   |
                                                       |   |   |
                   +-----------------------------+     |   |   |
                   |     DS18B20 Sensor / Probe  |     |   |   |
                   |      (Bottom/Flat Side)     |     |   |   |
                   |                             |     |   |   |
                   |     [GND]   [DAT]   [VCC]   |     |   |   |
                   +-------|-------|-------|-----+     |   |   |
                           |       |       |           |   |   |
                           |       +-------+--[5K1]----+   | (Pull-Up Resistor
                           |       |       |   Resistor    |  between DAT & VCC)
                           |       |       +---------------+ (red)
                           +-------|-----------------------+ (black)
                                   |
                                   +--------------------------- (white)
```

**Breadboard Layout:**

![DS18B20 Breadboard Wiring Layout](pico-DS18B20_bb.png)

**About DS18B20:**

The DS18B20 is a 1-Wire digital thermometer that provides 9-bit to 12-bit Celsius temperature measurements. It communicates over a 1-Wire bus, requiring only one data line (and ground) to interface with the microcontroller. It has a temperature range of -55°C to +125°C with ±0.5°C accuracy from -10°C to +85°C.

#### dht11

Reads temperature and humidity from a DHT11 sensor using the Embassy async framework. It utilizes the async API of the `dht-sensor` crate combined with our cycle-accurate `PreciseDelay` implementation.

```bash
cargo run --example dht11 --release
```

Note: Due to timing sensitivity of the DHT11 protocol during the bit-read phase, you must run this example in **release** mode.

**Wiring Schematic:**

```text
                     Raspberry Pi Pico 2             DHT11 Module
                   +---------------------+      +---------------------+
                   |                     |      |                     |
                   | GND (Pin 38) -------+----->| GND                 |
                   | 3V3 (Pin 36) -------+----->| VCC                 |
                   | GPIO16 (Pin 21) ----+----->| DAT (Data)          |
                   |                     |      |                     |
                   +---------------------+      +---------------------+
```

> [!IMPORTANT]
> **Pull-up Resistor:**
> - **If using a DHT11 module board:** It likely already has a built-in pull-up resistor. No extra component is needed.
> - **If using a bare 4-pin DHT11 sensor:** You must add an external 4.7kΩ to 10kΩ pull-up resistor between the DAT (Data) and VCC lines.

**About DHT11:**

The DHT11 is a basic, ultra low-cost digital temperature and humidity sensor. It uses a capacitive humidity sensor and a thermistor to measure the surrounding air, and spits out a digital signal on the data pin (no analog input pins needed). It has a temperature range of 0°C to 50°C (±2°C accuracy) and humidity range of 20% to 90% RH (±5% accuracy).

### Wi-Fi & Matter Examples

#### matter_wifi_light

Implements a Matter-compatible Wi-Fi light bulb using the rs-matter stack. It uses BLE for commissioning and Wi-Fi for network connectivity, allowing you to add the Pico 2 W directly into Apple Home, Google Home, or Home Assistant! When toggled from your smart home app, it turns an external LED on and off.

```bash
cargo run --example matter_wifi_light --release
```

**Provisioning in Home Assistant:**

1. Run the example on your Pico 2 W. It will begin advertising over Bluetooth.
2. Open the Home Assistant companion app on your smartphone.
3. Go to **Settings** -> **Devices & Services** -> **Add Integration** -> **Add Matter device**.
4. When prompted for a setup code, enter the default `3497-0112-332` (or scan the QR code link printed in the terminal logs).
5. Home Assistant will connect to the Pico 2 W over BLE, ask for your Wi-Fi credentials, and securely transmit them to the device.
   
   <img src="HAApp.jpg" width="300" alt="Home Assistant Provisioning">

6. The Pico 2 W will connect to your Wi-Fi network and immediately appear as a standard light bulb. You can use the Home Assistant interface to toggle the light on and off!

   <img src="HAToggle.png" width="300" alt="Home Assistant Toggle">

7. The external LED wired to your Pico 2 W will instantly mirror the state!

   ![Matter Wi-Fi Light Circuit](matter_wifi_light.jpg)

**Wiring Schematic:**

```text
           Raspberry Pi Pico 2 W                   External Components
         +------------------------+
         |                        |
         |         GP15 (Pin 20)  |---------[ 220-330 Ohm Resistor ]-----+
         |                        |                                      |
         |         GND (Pin 18)   |------------------[ LED - ] <---+     |
         |                        |                                |     |
         +------------------------+                     (Cathode / |     |
                                                         Short Leg) |     |
                                                                   |     |
                                                        [ LED + ] -+-----+
                                                        (Anode /
                                                         Long Leg)
```

### Basic GPIO Examples

#### blinky

Blinks an external LED connected to GPIO15. This is useful for boards like the Raspberry Pi Pico 2 W, where the onboard LED is connected to the wireless chip rather than a standard microcontroller GPIO.

```bash
cargo run --example blinky
```

**Wiring:** Same wiring as the `matter_wifi_light` example.

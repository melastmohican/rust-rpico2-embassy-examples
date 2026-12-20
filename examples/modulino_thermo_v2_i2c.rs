//! # Modulino Thermo V2 (SHT3x) Temperature/Humidity Example (Embassy)
//!
//! Reads temperature and humidity from an Arduino Modulino Thermo V2 over I2C0 using
//! Embassy async I2C. V2 boards (marked V0.5 or later) use a GXHT30C, which speaks the
//! Sensirion SHT3x protocol and answers at `0x45` (V1 boards use an HS3003 at `0x44`,
//! see the `hs3003_i2c` example).
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Sensor:** Arduino Modulino Thermo V2 (GXHT30C, SHT3x compatible)
//!
//! ## Wiring with Qwiic/STEMMA QT
//!
//! ```
//!      Modulino -> RPi Pico 2
//! (black)  GND  -> GND
//! (red)    VCC  -> 3.3V
//! (yellow) SCL  -> GPIO5 (Pin 7) (I2C0 SCL)
//! (blue)   SDA  -> GPIO4 (Pin 6) (I2C0 SDA)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --example modulino_thermo_v2_i2c
//! ```
//!
//! ## Protocol
//!
//! - Single-shot measurement, high repeatability, no clock stretching: write `0x24 0x00`.
//! - Wait 15 ms, then read 6 bytes: `T_msb T_lsb CRC H_msb H_lsb CRC`.
//! - CRC-8, polynomial `0x31`, initial value `0xFF`.
//! - `T = -45 + 175 * raw / 65535` (°C), `RH = 100 * raw / 65535` (%).

#![no_std]
#![no_main]

extern crate alloc;
use embedded_alloc::LlffHeap as Heap;

#[global_allocator]
static HEAP: Heap = Heap::empty();

use defmt::*;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_rp as hal;
use embassy_rp::bind_interrupts;
use embassy_rp::i2c::{Config, I2c, InterruptHandler};
use embassy_rp::peripherals::I2C0;
use embassy_time::{Duration, Timer};
use embedded_hal_async::i2c::I2c as AsyncI2c;
use panic_probe as _;

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    I2C0_IRQ => InterruptHandler<I2C0>;
});

/// Modulino Thermo V2 default address (0x44 when the address jumper is set).
const SHT3X_ADDR: u8 = 0x45;
/// Single shot, high repeatability, no clock stretching.
const CMD_MEASURE: [u8; 2] = [0x24, 0x00];
/// Max measurement time for high repeatability is 15 ms.
const MEASURE_TIME_MS: u64 = 15;

/// CRC-8 used by the SHT3x family: polynomial 0x31, initial value 0xFF.
fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0xFFu8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x31
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[derive(Format)]
enum Error {
    I2c,
    Crc,
}

/// Trigger one measurement and return `(temperature °C, humidity %RH)`.
async fn read_sht3x<I: AsyncI2c>(i2c: &mut I) -> Result<(f32, f32), Error> {
    i2c.write(SHT3X_ADDR, &CMD_MEASURE)
        .await
        .map_err(|_| Error::I2c)?;
    Timer::after(Duration::from_millis(MEASURE_TIME_MS)).await;

    let mut buf = [0u8; 6];
    i2c.read(SHT3X_ADDR, &mut buf)
        .await
        .map_err(|_| Error::I2c)?;

    if crc8(&buf[0..2]) != buf[2] || crc8(&buf[3..5]) != buf[5] {
        return Err(Error::Crc);
    }

    let raw_t = u16::from_be_bytes([buf[0], buf[1]]);
    let raw_h = u16::from_be_bytes([buf[3], buf[4]]);
    Ok((
        raw_t as f32 * (175.0 / 65535.0) - 45.0,
        raw_h as f32 * (100.0 / 65535.0),
    ))
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("Modulino Thermo V2 (SHT3x) Async Example for RP2350 (Embassy)");

    let p = embassy_rp::init(Default::default());

    // Configure I2C0 (GP4 = SDA, GP5 = SCL)
    let mut i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, Config::default());

    info!("Starting measurements...");

    loop {
        match read_sht3x(&mut i2c).await {
            Ok((temperature, humidity)) => {
                info!("Temperature: {}°C, Humidity: {}%", temperature, humidity);
            }
            Err(e) => {
                error!("Failed to read sensor: {}", e);
            }
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}

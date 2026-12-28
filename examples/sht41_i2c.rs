//! # SHT41 Temperature/Humidity Sensor Example (Embassy)
//!
//! Reads temperature, relative humidity and dew point from an Adafruit SHT41
//! (product 5776) over I2C0 with the async `sht4x` driver. Port of `sht41_i2c`
//! from `rust-rpico2-discovery`.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Sensor:** [Adafruit Sensirion SHT41 Temperature & Humidity Sensor](https://www.adafruit.com/product/5776)
//! - **I2C Address:** 0x44
//!
//! ## Wiring with Qwiic/STEMMA QT
//!
//! ```text
//!        Sensor -> RPi Pico 2
//! (black)  GND  -> GND
//! (red)    VCC  -> 3.3V
//! (yellow) SCL  -> GPIO5 (Pin 7) (I2C0 SCL)
//! (blue)   SDA  -> GPIO4 (Pin 6) (I2C0 SDA)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --example sht41_i2c
//! ```
//!
//! ## About SHT41
//!
//! - Temperature: up to ±0.2°C typical (0 to 75°C)
//! - Humidity: ±1.8 %RH typical (25 to 75 %RH)
//! - Single-shot measurement at low, medium or high precision, CRC-checked.
//! - No clock stretching and no status register; the driver reads a 32-bit
//!   serial number instead.
//! - The sensor NAKs a read when no result is pending, so the blocking
//!   `i2c_scan` in `rust-rpico2-discovery` does not list it. This repo's
//!   `i2c_scan` probes writes and does.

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
use embassy_time::{Delay, Duration, Timer};
use panic_probe as _;
use sht4x::{Precision, Sht4xAsync};

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    I2C0_IRQ => InterruptHandler<I2C0>;
});

/// Logs an `f32` with exactly 2 decimals (`defmt` has no precision control).
struct Fmt(f32);

impl defmt::Format for Fmt {
    fn format(&self, f: defmt::Formatter) {
        let scaled = (self.0 * 100.0) as i32;
        let int = scaled / 100;
        let frac = (scaled % 100).abs();
        if scaled < 0 && int == 0 {
            defmt::write!(f, "-0.{:02}", frac);
        } else {
            defmt::write!(f, "{}.{:02}", int, frac);
        }
    }
}

/// Dew point in °C from temperature (°C) and relative humidity (%), Magnus formula.
fn dew_point(t: f32, rh: f32) -> f32 {
    const A: f32 = 17.62;
    const B: f32 = 243.12;
    let gamma = libm::logf((rh / 100.0).max(0.001)) + (A * t) / (B + t);
    (B * gamma) / (A - gamma)
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("SHT41 Async Sensor Example for RP2350 (Embassy)");

    let p = embassy_rp::init(Default::default());

    // Configure I2C0 (GP4 = SDA, GP5 = SCL)
    let i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, Config::default());

    let mut sensor: Sht4xAsync<_, Delay> = Sht4xAsync::new(i2c);
    let mut delay = Delay;

    match sensor.serial_number(&mut delay).await {
        Ok(serial) => info!("SHT41 serial number: 0x{:08x}", serial),
        Err(e) => {
            error!("Failed to read SHT41 serial number: {:?}", Debug2Format(&e));
            loop {
                Timer::after(Duration::from_secs(60)).await;
            }
        }
    }

    loop {
        match sensor.measure(Precision::High, &mut delay).await {
            Ok(m) => {
                let t: f32 = m.temperature_celsius().to_num();
                let rh: f32 = m.humidity_percent().to_num();
                info!(
                    "Temperature: {} °C, Humidity: {} %, Dew point: {} °C",
                    Fmt(t),
                    Fmt(rh),
                    Fmt(dew_point(t, rh))
                );
            }
            Err(e) => {
                error!("Error reading SHT41: {:?}", Debug2Format(&e));
            }
        }

        Timer::after(Duration::from_secs(2)).await;
    }
}

//! # SHT31 Temperature/Humidity Sensor Example (Embassy)
//!
//! Reads temperature, relative humidity and dew point from a Seeed Studio
//! Grove SHT31 sensor over I2C0 with the async `embedded-sht3x` driver.
//! Port of `sht31_i2c` from `rust-rpico2-discovery`.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Sensor:** Grove - Temperature & Humidity Sensor (SHT31)
//! - **I2C Address:** 0x44 (fixed on the Grove board)
//!
//! ## Wiring with Qwiic adapter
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
//! cargo run --example sht31_i2c
//! ```
//!
//! ## About SHT31
//!
//! - Temperature: -40°C to +125°C (±0.3°C typical)
//! - Humidity: 0% to 100% RH (±2% typical)
//! - Single-shot measurement with clock stretching and CRC-checked results.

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
use embedded_sht3x::{DEFAULT_I2C_ADDRESS, Repeatability, Sht3x, Temperature};
use panic_probe as _;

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

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("SHT31 Async Sensor Example for RP2350 (Embassy)");

    let p = embassy_rp::init(Default::default());

    // Configure I2C0 (GP4 = SDA, GP5 = SCL)
    let i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, Config::default());

    let mut sensor = match Sht3x::new(i2c, DEFAULT_I2C_ADDRESS, Delay).await {
        Ok(sensor) => {
            info!("SHT31 initialized at 0x44");
            sensor
        }
        Err(e) => {
            error!("Failed to initialize SHT31: {:?}", Debug2Format(&e));
            loop {
                Timer::after(Duration::from_secs(60)).await;
            }
        }
    };
    sensor.repeatability = Repeatability::High;

    loop {
        match sensor.single_measurement().await {
            Ok(m) => {
                info!(
                    "Temperature: {} °C, Humidity: {} %, Dew point: {} °C",
                    Fmt(m.temperature.celsius().value()),
                    Fmt(m.relative_humidity.value()),
                    Fmt(m.dew_point().celsius().value())
                );
            }
            Err(e) => {
                error!("Error reading SHT31: {:?}", Debug2Format(&e));
            }
        }

        Timer::after(Duration::from_secs(2)).await;
    }
}

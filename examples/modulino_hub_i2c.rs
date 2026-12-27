//! # Modulino Hub, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Hub board only, with one Knob on one of its ports)
//!
//! ```text
//!   Hub      -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_hub_i2c
//! ```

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
use embassy_time::Timer;
use modulino::{Hub, Knob};
use panic_probe as _;

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    I2C0_IRQ => InterruptHandler<I2C0>;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("Modulino Knob async (Embassy)");

    let p = embassy_rp::init(Default::default());

    // Modulinos run at 100 kHz.
    let mut config = Config::default();
    config.frequency = 100_000;
    let i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, config);

    // Walk the eight ports: select one, look for a Knob (a 1-byte read probe at 0x3A), clear.
    let mut i2c = i2c;
    let mut found_on: Option<u8> = None;
    let mut errors = 0u32;
    for port in 0..8u8 {
        let mut hub = Hub::new(i2c);
        errors += hub.select(port).await.is_err() as u32;
        i2c = hub.release();
        let seen = Knob::discover(&mut i2c).await.is_ok();
        info!("port {}: knob visible {}", port, seen);
        if seen {
            found_on = Some(port);
        }
        let mut hub = Hub::new(i2c);
        errors += hub.clear().await.is_err() as u32;
        i2c = hub.release();
    }
    // With every port cleared the Knob must not be visible.
    let hidden = Knob::discover(&mut i2c).await.is_err();
    info!("after clear: knob hidden {}", hidden);
    info!(
        "HUB DONE, knob on port {:?}, hidden after clear {}, hub errors {}",
        found_on, hidden, errors
    );
    loop {
        Timer::after_millis(1000).await;
    }
}

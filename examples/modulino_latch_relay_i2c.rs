//! # Modulino LatchRelay, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the LatchRelay board only)
//!
//! ```text
//!   Relay    -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_latch_relay_i2c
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
use modulino::LatchRelay;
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

    // LatchRelay::new only builds the driver (no I2C).
    let mut relay = match LatchRelay::new(i2c) {
        Ok(r) => r,
        Err(e) => {
            error!("LatchRelay::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("LatchRelay at 0x{:02X}", relay.address());

    // on, read the state, off right after that read (a write after a read), read again.
    // Two rounds.
    let mut errors = 0u32;
    for round in 0..2 {
        errors += relay.on().await.is_err() as u32;
        Timer::after_millis(1500).await;
        info!(
            "round {} after on: is_on {:?}",
            round,
            Debug2Format(&relay.is_on().await)
        );
        errors += relay.off().await.is_err() as u32;
        Timer::after_millis(1500).await;
        info!(
            "round {} after off: is_on {:?}",
            round,
            Debug2Format(&relay.is_on().await)
        );
    }
    info!("REL DONE, bus errors {}", errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

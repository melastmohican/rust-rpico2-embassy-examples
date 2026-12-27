//! # Modulino Pixels, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Pixels board only)
//!
//! ```text
//!   Pixels   -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_pixels_i2c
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
use modulino::{Color, Pixels};

const NUM_LEDS: usize = 8;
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

    // Pixels::new only builds the buffer (no I2C), `show` sends it.
    let mut pixels = match Pixels::new(i2c) {
        Ok(p) => p,
        Err(e) => {
            error!("Pixels::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Pixels at 0x{:02X}", pixels.address());

    let mut errors = 0u32;
    // All eight LEDs red, green, blue, 2 s each.
    for color in [Color::RED, Color::GREEN, Color::BLUE] {
        pixels.set_all_color(color, 20);
        errors += pixels.show().await.is_err() as u32;
        Timer::after_millis(2000).await;
    }
    // One white LED running along the strip, twice.
    for _ in 0..2 {
        for i in 0..NUM_LEDS {
            pixels.clear_all();
            let _ = pixels.set_color(i, Color::WHITE, 20);
            errors += pixels.show().await.is_err() as u32;
            Timer::after_millis(250).await;
        }
    }
    pixels.clear_all();
    errors += pixels.show().await.is_err() as u32;
    info!("PIX DONE, bus errors {}", errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

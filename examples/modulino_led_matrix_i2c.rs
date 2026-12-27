//! # Modulino LED matrix, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the LED matrix board only)
//!
//! ```text
//!   Matrix   -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_led_matrix_i2c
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
use embassy_time::Delay;
use embassy_time::Timer;
use modulino::{DisplayMode, LedMatrix};
use panic_probe as _;

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    I2C0_IRQ => InterruptHandler<I2C0>;
});

/// Official gradient from the Arduino library example (6 bytes per row, 8 rows).
const GRADIENT: [u8; 48] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0x01, 0x23, 0x45, 0x67,
    0x89, 0xAB, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0x01, 0x23,
    0x45, 0x67, 0x89, 0xAB, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB,
];
const CHECKER: [u8; 12] = [
    0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55,
];
const ROUNDS: u32 = 20;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("Modulino Knob async (Embassy)");

    let p = embassy_rp::init(Default::default());

    // Modulinos run at 100 kHz.
    let mut config = Config::default();
    config.frequency = 100_000;
    let i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, config);

    let mut delay = Delay;
    let mut m = LedMatrix::new(i2c);
    if let Err(e) = m.init(&mut delay).await {
        error!("init failed: {:?}", Debug2Format(&e));
        loop {
            Timer::after_millis(1000).await;
        }
    }

    // Switch mode and send a frame right after set_mode returns, 20 times. A frame sent
    // too soon after the mode write froze the module in the blocking bench.
    let mut errors = 0u32;
    info!("MAT START {} rounds", ROUNDS);
    for _ in 0..ROUNDS {
        errors += m
            .set_mode(DisplayMode::Grayscale, &mut delay)
            .await
            .is_err() as u32;
        errors += m.set_frame(&GRADIENT).await.is_err() as u32;
        Timer::after_millis(400).await;
        errors += m
            .set_mode(DisplayMode::MonochromaticVertical, &mut delay)
            .await
            .is_err() as u32;
        errors += m.set_frame(&CHECKER).await.is_err() as u32;
        Timer::after_millis(400).await;
    }
    info!("MAT DONE {} rounds, bus errors {}", ROUNDS, errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

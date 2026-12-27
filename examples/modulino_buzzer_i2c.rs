//! # Modulino Buzzer, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Buzzer board only)
//!
//! ```text
//!   Buzzer   -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_buzzer_i2c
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
use modulino::{Buzzer, Note};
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

    let mut buzzer = match Buzzer::new(i2c).await {
        Ok(b) => b,
        Err(e) => {
            error!("Buzzer::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Buzzer at 0x{:02X}", buzzer.address());

    let mut errors = 0u32;
    // Three rising notes, 400 ms each.
    for note in [Note::C5, Note::E5, Note::G5] {
        errors += buzzer.play_note(note, 400).await.is_err() as u32;
        Timer::after_millis(600).await;
    }
    // A steady 440 Hz tone for 1 s, stopped by no_tone.
    errors += buzzer.tone_continuous(440).await.is_err() as u32;
    Timer::after_millis(1000).await;
    errors += buzzer.no_tone().await.is_err() as u32;
    Timer::after_millis(2000).await;
    info!("BUZ DONE, bus errors {}", errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

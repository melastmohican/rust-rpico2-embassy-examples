//! # Modulino Vibro, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Vibro board only)
//!
//! ```text
//!   Vibro    -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_vibro_i2c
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
use modulino::{PowerLevel, Vibro};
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

    let mut vibro = match Vibro::new(i2c).await {
        Ok(v) => v,
        Err(e) => {
            error!("Vibro::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Vibro at 0x{:02X}", vibro.address());

    let mut errors = 0u32;
    // Gentle for 700 ms, pause, then Intense for 700 ms, pause.
    info!("VIB 1 gentle");
    errors += vibro.on(700, PowerLevel::Gentle).await.is_err() as u32;
    Timer::after_millis(2000).await;
    info!("VIB 2 intense");
    errors += vibro.on(700, PowerLevel::Intense).await.is_err() as u32;
    Timer::after_millis(2000).await;
    // Continuous for 1 s, stopped by off.
    info!("VIB 3 continuous medium, off() after 1 s");
    errors += vibro.on_continuous(PowerLevel::Medium).await.is_err() as u32;
    Timer::after_millis(1000).await;
    info!("VIB off()");
    errors += vibro.off().await.is_err() as u32;
    Timer::after_millis(2000).await;
    info!("VIB DONE, bus errors {}", errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

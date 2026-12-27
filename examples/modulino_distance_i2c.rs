//! # Modulino Distance, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Distance board only)
//!
//! ```text
//!   Distance -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_distance_i2c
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
use modulino::Distance;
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

    let mut delay = Delay;
    let mut distance = Distance::new(i2c);
    if let Err(e) = distance.init(&mut delay).await {
        error!("init failed: {:?}", Debug2Format(&e));
        loop {
            Timer::after_millis(1000).await;
        }
    }
    if let Err(e) = distance.start_ranging(&mut delay).await {
        error!("start_ranging failed: {:?}", Debug2Format(&e));
    }

    // Phase 1: after read_distance() clears the interrupt, data_ready() must be false for
    // about one measurement period. If the clear write is dropped it stays true.
    info!("phase 1: interrupt clear check, 200 reads");
    let mut still_ready: u32 = 0;
    let mut total: u32 = 0;
    while total < 200 {
        if let Ok(true) = distance.data_ready().await {
            let _ = distance.read_distance(&mut delay).await;
            if let Ok(true) = distance.data_ready().await {
                still_ready += 1;
            }
            total += 1;
        }
        Timer::after_millis(1).await;
    }
    info!(
        "phase 1 done: still ready after clear {} of {}",
        still_ready, total
    );

    // Phase 2: print the distance, move a hand over the sensor.
    info!("phase 2: distances");
    loop {
        if let Ok(true) = distance.data_ready().await {
            match distance.read_distance(&mut delay).await {
                Ok(Some(mm)) => info!("distance {} mm", mm),
                Ok(None) => info!("no valid range"),
                Err(e) => error!("read_distance failed: {:?}", Debug2Format(&e)),
            }
        }
        Timer::after_millis(100).await;
    }
}

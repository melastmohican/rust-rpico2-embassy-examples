//! # Modulino Motors, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Motors board only)
//!
//! ```text
//!   Motors   -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_motors_i2c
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
use modulino::Motors;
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

    let mut motors = match Motors::new(i2c).await {
        Ok(m) => m,
        Err(e) => {
            error!("Motors::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Motors at 0x{:02X}", motors.address());

    let mut errors = 0u32;
    errors += motors.update().await.is_err() as u32;
    info!(
        "telemetry idle: raw A {} raw B {} busy {}",
        motors.sensed_raw_a(),
        motors.sensed_raw_b(),
        motors.busy()
    );

    // A, then B, then both, 40 percent for 2 s each, telemetry read in the middle.
    info!("MOT A 40 percent");
    errors += motors.set_speed_a(40).await.is_err() as u32;
    Timer::after_millis(1000).await;
    errors += motors.update().await.is_err() as u32;
    info!(
        "telemetry: raw A {} raw B {}",
        motors.sensed_raw_a(),
        motors.sensed_raw_b()
    );
    Timer::after_millis(1000).await;
    errors += motors.stop().await.is_err() as u32;
    Timer::after_millis(1000).await;

    info!("MOT B 40 percent");
    errors += motors.set_speed_a(0).await.is_err() as u32;
    errors += motors.set_speed_b(40).await.is_err() as u32;
    Timer::after_millis(1000).await;
    errors += motors.update().await.is_err() as u32;
    info!(
        "telemetry: raw A {} raw B {}",
        motors.sensed_raw_a(),
        motors.sensed_raw_b()
    );
    Timer::after_millis(1000).await;
    errors += motors.stop().await.is_err() as u32;
    Timer::after_millis(1000).await;

    info!("MOT A and B 40 percent");
    errors += motors.set_speed_a(40).await.is_err() as u32;
    errors += motors.set_speed_b(40).await.is_err() as u32;
    Timer::after_millis(2000).await;
    errors += motors.stop().await.is_err() as u32;
    info!("MOT DONE, bus errors {}", errors);
    loop {
        Timer::after_millis(1000).await;
    }
}

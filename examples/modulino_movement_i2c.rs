//! # Modulino Movement, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Movement board only)
//!
//! ```text
//!   Movement -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_movement_i2c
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
use modulino::Movement;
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

    let mut movement = match Movement::new(i2c).await {
        Ok(m) => m,
        Err(e) => {
            error!("Movement::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Movement ready");

    loop {
        let accel = movement.acceleration().await;
        let gyro = movement.angular_velocity().await;
        match (accel, gyro) {
            (Ok(a), Ok(g)) => info!(
                "accel x {=f32} y {=f32} z {=f32} g | gyro x {=f32} y {=f32} z {=f32} dps",
                a.x, a.y, a.z, g.x, g.y, g.z
            ),
            (a, g) => {
                if let Err(e) = a {
                    error!("acceleration failed: {:?}", Debug2Format(&e));
                }
                if let Err(e) = g {
                    error!("angular_velocity failed: {:?}", Debug2Format(&e));
                }
            }
        }
        Timer::after_millis(500).await;
    }
}

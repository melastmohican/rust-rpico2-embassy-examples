//! # Modulino Light, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Light board only)
//!
//! ```text
//!   Light    -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_light_i2c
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
use modulino::Light;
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
    let mut light = Light::new(i2c);
    if let Err(e) = light.init(&mut delay).await {
        error!("init failed: {:?}", Debug2Format(&e));
        loop {
            Timer::after_millis(1000).await;
        }
    }

    // Read back gain (0x05) and rate (0x04) and the part id (0x06): a write that was lost
    // after a read leaves the chip defaults (0x01 and 0x22). Expected here: 0x04, 0x40, 0xC2.
    let mut i2c = light.release();
    for reg in [0x05u8, 0x04, 0x06] {
        let mut b = [0u8; 1];
        match embedded_hal_async::i2c::I2c::write_read(&mut i2c, 0x53u8, &[reg], &mut b).await {
            Ok(()) => info!("reg 0x{:02X} = 0x{:02X}", reg, b[0]),
            Err(e) => error!("reg read failed: {:?}", Debug2Format(&e)),
        }
    }
    let mut light = Light::new(i2c);

    loop {
        match light.read().await {
            Ok(m) => info!(
                "lux {=f32} R {} G {} B {} IR {}",
                m.lux, m.red, m.green, m.blue, m.ir
            ),
            Err(e) => error!("read failed: {:?}", Debug2Format(&e)),
        }
        Timer::after_millis(500).await;
    }
}

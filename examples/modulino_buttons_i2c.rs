//! # Modulino Buttons, async (Embassy)
//!
//! Bench for modulino 0.5.0 async mode (`default-features = false`) on the Pico 2.
//!
//! ## Wiring (Qwiic cable to the Buttons board only)
//!
//! ```text
//!   Buttons -> RPi Pico 2
//!   GND   -> GND
//!   3V3   -> 3.3V
//!   SCL   -> GPIO5 (Pin 7)
//!   SDA   -> GPIO4 (Pin 6)
//! ```
//!
//! ## Run
//!
//! ```bash
//! cargo run --release --example modulino_buttons_i2c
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
use modulino::Buttons;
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

    let mut buttons = match Buttons::new(i2c).await {
        Ok(b) => b,
        Err(e) => {
            error!("Buttons::new failed: {:?}", Debug2Format(&e));
            loop {
                Timer::after_millis(1000).await;
            }
        }
    };
    info!("Buttons at 0x{:02X}", buttons.address());

    let mut last = (false, false, false);
    loop {
        match buttons.read().await {
            Ok(st) => {
                if (st.a, st.b, st.c) != last {
                    last = (st.a, st.b, st.c);
                    info!("A {} B {} C {}", st.a, st.b, st.c);
                    // The LEDs follow the buttons.
                    if let Err(e) = buttons.set_leds(st.a, st.b, st.c).await {
                        error!("set_leds failed: {:?}", Debug2Format(&e));
                    }
                }
            }
            Err(e) => error!("read failed: {:?}", Debug2Format(&e)),
        }
        Timer::after_millis(20).await;
    }
}

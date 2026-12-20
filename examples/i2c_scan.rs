//! # I2C Bus Scanner
//!
//! Scans both I2C buses for connected devices and prints their addresses via RTT.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//!
//! ## Wiring
//!
//! ### I2C0
//! - **SDA:** GPIO4 (Pin 6)
//! - **SCL:** GPIO5 (Pin 7)
//!
//! ### I2C1
//! - **SDA:** GPIO2 (Pin 4)
//! - **SCL:** GPIO3 (Pin 5)
//!
//! ## Run
//!
//! ```bash
//! cargo run --example i2c_scan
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
use embassy_rp::peripherals::{I2C0, I2C1};
use panic_probe as _;

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    I2C0_IRQ => InterruptHandler<I2C0>;
    I2C1_IRQ => InterruptHandler<I2C1>;
});

/// More hits than this on one bus means it is floating, not populated.
const MAX_PLAUSIBLE_DEVICES: u32 = 16;

/// Probe the non-reserved 7-bit addresses (0x08..=0x77) and log the ones that ACK.
///
/// Some devices only ACK a write, others only a read, so try both. Hits are
/// collected in a bitmask first: an unconnected bus (no pull-ups) ACKs almost
/// everything, and that noise is reported as one line instead of dozens.
async fn scan<I: embedded_hal_async::i2c::I2c>(i2c: &mut I, name: &str) {
    let mut hits = 0u128;
    for addr in 0x08..=0x77u8 {
        let mut buf = [0u8; 1];
        if i2c.read(addr, &mut buf).await.is_ok() || i2c.write(addr, &[0u8]).await.is_ok() {
            hits |= 1u128 << addr;
        }
    }

    let count = hits.count_ones();
    if count > MAX_PLAUSIBLE_DEVICES {
        warn!(
            "{}: {} addresses ACKed, bus looks floating (nothing connected or no pull-ups). Ignoring.",
            name, count
        );
        return;
    }
    for addr in 0x08..=0x77u8 {
        if hits & (1u128 << addr) != 0 {
            info!("{}: Device found at address 0x{=u8:02X}", name, addr);
        }
    }
    info!("Finished scanning {}: {} device(s) found.", name, count);
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    let mut config = Config::default();
    config.frequency = 400_000;

    // --- Scan I2C1 ---
    info!("Scanning I2C1 on GPIO2 (SDA) and GPIO3 (SCL)...");
    let mut i2c1 = I2c::new_async(p.I2C1, p.PIN_3, p.PIN_2, Irqs, config);
    scan(&mut i2c1, "I2C1").await;

    // --- Scan I2C0 ---
    info!("Scanning I2C0 on GPIO4 (SDA) and GPIO5 (SCL)...");
    let mut i2c0 = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, config);
    scan(&mut i2c0, "I2C0").await;

    info!("Finished all scans.");
}

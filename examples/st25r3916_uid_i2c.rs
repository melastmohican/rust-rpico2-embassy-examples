//! # ST25R3916 NFC Reader: Card UID over I2C (Embassy)
//!
//! Checks the chip identity, then polls an ISO14443A card/tag (NTAG, Mifare, DESFire, ...)
//! and prints its UID, ATQA and SAK.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Module:** M5Stack NFC Universal Unit (ST25R3916) on its Qwiic/Grove cable
//! - **I2C Address:** 0x50
//!
//! ## Wiring with Qwiic
//!
//! ```text
//!        Module -> RPi Pico 2
//! (black)  GND  -> GND
//! (red)    VCC  -> 3.3V
//! (yellow) SCL  -> GPIO5 (Pin 7) (I2C0 SCL)
//! (blue)   SDA  -> GPIO4 (Pin 6) (I2C0 SDA)
//! ```
//!
//! The unit has no IRQ line connected. `rnfc-st25r39` polls the chip's interrupt registers
//! instead, so a pin that never fires is passed as the IRQ pin. Hold the card flat against
//! the antenna.
//!
//! ## Driver
//!
//! `rnfc-st25r39` and `rnfc` come from a fork of `embassy-rs/rnfc`
//! (<https://github.com/melastmohican/rnfc>, branch `m5nfc-patches`) that adds Type 2 WRITE
//! support, the ISO-DEP ATS and direct chip access. This example uses none of the patches.
//!
//! ## Run
//!
//! ```bash
//! cargo run --example st25r3916_uid_i2c
//! ```

#![no_std]
#![no_main]

extern crate alloc;
use embedded_alloc::LlffHeap as Heap;

#[global_allocator]
static HEAP: Heap = Heap::empty();

use core::convert::Infallible;

use defmt::*;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_rp as hal;
use embassy_rp::i2c::{Config, I2c};
use embassy_time::Timer;
use embedded_hal::digital::{ErrorType, InputPin};
use panic_probe as _;
use rnfc::iso14443a::Poller;
use rnfc::traits::iso14443a::Reader;
use rnfc_st25r39::{I2cInterface, Interface, St25r39};

/// 7-bit I2C address of the ST25R3916 on the M5Stack unit
const ST25R_ADDRESS: u8 = 0x50;

/// Chip identity register: bits 7:3 chip type (0x05 = ST25R3916), bits 2:0 revision
const REG_IC_IDENTITY: u8 = 0x3F;

/// Tell the Boot ROM about our application
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

/// Stand-in for the missing IRQ line: never high, never fires.
struct NoIrq;

impl ErrorType for NoIrq {
    type Error = Infallible;
}

impl InputPin for NoIrq {
    fn is_high(&mut self) -> Result<bool, Infallible> {
        Ok(false)
    }
    fn is_low(&mut self) -> Result<bool, Infallible> {
        Ok(true)
    }
}

impl embedded_hal_async::digital::Wait for NoIrq {
    async fn wait_for_high(&mut self) -> Result<(), Infallible> {
        core::future::pending().await
    }
    async fn wait_for_low(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
    async fn wait_for_rising_edge(&mut self) -> Result<(), Infallible> {
        core::future::pending().await
    }
    async fn wait_for_falling_edge(&mut self) -> Result<(), Infallible> {
        core::future::pending().await
    }
    async fn wait_for_any_edge(&mut self) -> Result<(), Infallible> {
        core::future::pending().await
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("ST25R3916 UID Example for RP2350 (Embassy)");

    let p = embassy_rp::init(Default::default());

    // The driver is async, but blocking I2C is fine: a transfer takes 1 to 2 ms
    let mut config = Config::default();
    config.frequency = 400_000;
    let i2c = I2c::new_blocking(p.I2C0, p.PIN_5, p.PIN_4, config);
    let mut iface = I2cInterface::new(i2c, ST25R_ADDRESS);

    match iface.read_reg(REG_IC_IDENTITY) {
        Ok(v) if (v >> 3) & 0x1F == 0x05 && v & 7 != 0 => {
            info!("ST25R3916 present: type=0x05 revision={}", v & 7);
        }
        Ok(v) => {
            error!("Unexpected chip identity 0x{=u8:02x}", v);
            loop {
                Timer::after_secs(1).await;
            }
        }
        Err(e) => {
            error!(
                "No ST25R3916 found (check the Qwiic cable): {:?}",
                defmt::Debug2Format(&e)
            );
            loop {
                Timer::after_secs(1).await;
            }
        }
    }

    let mut rf = match St25r39::new(iface, NoIrq).await {
        Ok(rf) => rf,
        Err(e) => {
            error!("Chip init failed: {:?}", defmt::Debug2Format(&e));
            loop {
                Timer::after_secs(1).await;
            }
        }
    };

    info!("Waiting for a card... hold it against the antenna");

    let mut last_uid = [0u8; 10];
    let mut last_len = 0usize;

    loop {
        // Field on for the select, off again when `ll` is dropped. That also power-cycles a
        // tag that an earlier select left active, so every poll starts clean.
        match rf.start_iso14443a().await {
            Ok(mut ll) => {
                let mut poller = Poller::new(&mut ll);
                match poller.select_any().await {
                    Ok(card) => {
                        let uid = card.uid();
                        let n = uid.len().min(last_uid.len());
                        // Report each card once, not on every poll while it stays in the field
                        if n != last_len || uid[..n] != last_uid[..n] {
                            let atqa = card.atqa();
                            info!(
                                "Card: UID {=[u8]:02x} ({} bytes), ATQA 0x{=u8:02x}{=u8:02x}, SAK 0x{=u8:02x}",
                                uid,
                                n as u32,
                                atqa[1],
                                atqa[0],
                                card.sak()
                            );
                            last_uid[..n].copy_from_slice(&uid[..n]);
                            last_len = n;
                        }
                    }
                    // No card in the field is the normal case, not an error
                    Err(_) => last_len = 0,
                }
            }
            Err(e) => warn!("Field on failed: {:?}", defmt::Debug2Format(&e)),
        }

        Timer::after_millis(300).await;
    }
}

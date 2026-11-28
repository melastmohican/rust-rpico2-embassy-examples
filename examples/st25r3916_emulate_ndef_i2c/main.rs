//! # ST25R3916 NFC Tag Emulation over I2C (Embassy)
//!
//! The ST25R3916 pretends to be an NFC Forum Type 4 tag holding one NDEF URI record. A phone
//! that reads it opens `https://www.rust-lang.org`, and a phone can also write a new NDEF
//! message to it. The chip answers REQA and anticollision by itself; the firmware answers
//! everything after that within about 5 ms.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Module:** M5Stack NFC Universal Unit (ST25R3916) on its Qwiic/Grove cable
//! - **Reader:** an NFC phone with an NDEF reader app (for example NFC Tools on iPhone)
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
//! ## Run
//!
//! ```bash
//! cargo run --example st25r3916_emulate_ndef_i2c
//! ```
//!
//! Open the reader app first, then hold the phone against the antenna. On an iPhone the
//! Wallet prompt can open instead of the app when a reader field is on, so start the scan
//! from NFC Tools (Read) or the Control Center NFC tag reader before you bring the phone
//! close. Every 30 s the example stops, prints what the reader did, and starts again.
//!
//! ## How it works
//!
//! - `listener.rs`: the NFC-A passive target state machine. It drives the chip registers
//!   directly (the `Raw::interface()` patch in the rnfc fork) because `rnfc-st25r39` has no
//!   target mode. Ported from M5Stack's MIT-licensed M5Unit-NFC emulation layer through the
//!   Arduino and Rust ports in the `m5nfc-st25r3916-experiments` project.
//! - `isodep.rs`: ISO 14443-4 (RATS/ATS, I-, R- and S-blocks, chaining of received commands).
//! - `apps.rs`: the Type 4 NDEF application: SELECT the application (AID `D2760000850101`),
//!   capability container `E103` and NDEF file `E104`, `READ BINARY`, `UPDATE BINARY`.
//! - `target.rs`: the small trait between the three.
//!
//! The listener must be polled back to back and nothing may log while a reader is talking,
//! so events go into a ring buffer and are printed after each run.

#![no_std]
#![no_main]

extern crate alloc;
use embedded_alloc::LlffHeap as Heap;

#[global_allocator]
static HEAP: Heap = Heap::empty();

mod apps;
mod isodep;
mod listener;
mod target;

use core::convert::Infallible;

use defmt::*;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_futures::yield_now;
use embassy_rp as hal;
use embassy_rp::i2c::{Blocking, Config, I2c};
use embassy_rp::peripherals::I2C0;
use embassy_time::{Instant, Timer};
use embedded_hal::digital::{ErrorType, InputPin};
use heapless::String;
use panic_probe as _;
use rnfc_st25r39::{I2cInterface, Interface, St25r39};

use apps::{NDEF_FILE_SIZE, Type4NdefApp};
use isodep::IsoDepTarget;
use listener::{Chip, Listener};

/// 7-bit I2C address of the ST25R3916 on the M5Stack unit
const ST25R_ADDRESS: u8 = 0x50;

/// Chip identity register: bits 7:3 chip type (0x05 = ST25R3916), bits 2:0 revision
const REG_IC_IDENTITY: u8 = 0x3F;

/// UID the emulated tag presents (7 bytes, NXP-style first byte 0x04)
const UID: [u8; 7] = [0x04, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
/// ATQA 0x0044 (7-byte UID) and SAK 0x20 (ISO 14443-4: the reader sends RATS)
const ATQA: u16 = 0x0044;
const SAK: u8 = 0x20;

/// How long each emulation round lasts
const ROUND_SECONDS: u64 = 30;

/// NDEF message served to readers: one URI record, `https://www.` + `rust-lang.org`
const NDEF_MESSAGE: [u8; 18] = [
    0xD1, 0x01, 0x0E, b'U', 0x02, b'r', b'u', b's', b't', b'-', b'l', b'a', b'n', b'g', b'.', b'o',
    b'r', b'g',
];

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

type Iface = I2cInterface<I2c<'static, I2C0, Blocking>>;
type Rf = St25r39<Iface, NoIrq>;

/// The listener's view of the chip: rnfc's `Interface`, with errors turned into a flag.
struct IfaceChip<'a> {
    iface: &'a mut Iface,
    error: bool,
}

impl IfaceChip<'_> {
    fn note<T>(&mut self, r: Result<T, <Iface as Interface>::Error>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(_) => {
                self.error = true;
                None
            }
        }
    }
}

impl Chip for IfaceChip<'_> {
    fn command(&mut self, cmd: u8) {
        let r = self.iface.do_command(cmd);
        self.note(r);
    }
    fn read_reg(&mut self, reg: u8) -> u8 {
        let r = self.iface.read_reg(reg);
        self.note(r).unwrap_or(0)
    }
    fn read_regs(&mut self, reg: u8, out: &mut [u8]) {
        let r = self.iface.read_regs(reg, out);
        if self.note(r).is_none() {
            out.fill(0);
        }
    }
    fn write_reg(&mut self, reg: u8, val: u8) {
        let r = self.iface.write_reg(reg, val);
        self.note(r);
    }
    fn read_fifo(&mut self, out: &mut [u8]) {
        let r = self.iface.read_fifo(out);
        if self.note(r).is_none() {
            out.fill(0);
        }
    }
    fn write_fifo(&mut self, data: &[u8]) {
        let r = self.iface.write_fifo(data);
        self.note(r);
    }
    fn write_pt_memory_a(&mut self, data: &[u8]) {
        let r = self.iface.write_pt_memory_a(data);
        self.note(r);
    }
    fn now_us(&mut self) -> u32 {
        Instant::now().as_micros() as u32
    }
    fn take_io_error(&mut self) -> bool {
        core::mem::take(&mut self.error)
    }
}

/// Runs the listener for `ROUND_SECONDS`. No output while it runs: a reader gives a tag
/// about 5 ms to answer.
async fn run(
    rf: &mut Rf,
    listener: &mut Listener,
    target: &mut IsoDepTarget<Type4NdefApp>,
) -> bool {
    // The chip is in reader mode with its oscillator on; the listener takes over from here.
    if rf.raw().field_on().await.is_err() {
        return false;
    }
    let started = {
        let mut raw = rf.raw();
        let mut chip = IfaceChip {
            iface: raw.interface(),
            error: false,
        };
        listener.start(&mut chip, target, &UID, ATQA, SAK)
    };
    if !started {
        let _ = rf.raw().field_off().await;
        return false;
    }
    let t0 = Instant::now();
    while t0.elapsed().as_secs() < ROUND_SECONDS {
        {
            let mut raw = rf.raw();
            let mut chip = IfaceChip {
                iface: raw.interface(),
                error: false,
            };
            listener.poll(&mut chip, target);
        }
        yield_now().await;
    }
    // Back to reader mode: field off, so a phone nearby does not open Wallet
    {
        let mut raw = rf.raw();
        let mut chip = IfaceChip {
            iface: raw.interface(),
            error: false,
        };
        chip.command(0xC2); // stop
    }
    rf.raw().field_off().await.is_ok()
}

/// Logs a short NDEF message (one short well-known record) as text.
fn log_message(msg: &[u8]) {
    if msg.len() >= 5 && msg[0] & 0x10 != 0 && msg[1] == 1 {
        let plen = msg[2] as usize;
        if let Some(payload) = msg.get(4..4 + plen)
            && msg[3] == b'U'
            && !payload.is_empty()
        {
            let prefix = match payload[0] {
                0x01 => "http://www.",
                0x02 => "https://www.",
                0x03 => "http://",
                0x04 => "https://",
                _ => "",
            };
            info!(
                "NDEF URI: {}{}",
                prefix,
                core::str::from_utf8(&payload[1..]).unwrap_or("?")
            );
            return;
        }
        if let Some(payload) = msg.get(4..4 + plen)
            && msg[3] == b'T'
            && !payload.is_empty()
        {
            let lang = (payload[0] & 0x3F) as usize;
            if let Some(text) = payload.get(1 + lang..) {
                info!("NDEF text: {}", core::str::from_utf8(text).unwrap_or("?"));
                return;
            }
        }
    }
    info!("NDEF message: {=[u8]:02x}", msg);
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("ST25R3916 NDEF tag emulation for RP2350 (Embassy)");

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
        _ => {
            error!("No ST25R3916 found (check the Qwiic cable)");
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

    let mut listener = Listener::new();
    let mut app = Type4NdefApp::new();
    app.set_message(&NDEF_MESSAGE);
    let mut target = IsoDepTarget::new(app);

    loop {
        info!(
            "Emulating a Type 4 tag, UID 04112233445566, for {} s: hold the phone to the unit",
            ROUND_SECONDS as u32
        );
        if !run(&mut rf, &mut listener, &mut target).await {
            warn!("Chip error, trying again");
            Timer::after_secs(1).await;
            continue;
        }

        // Print the event log, then the totals
        if listener.log_dropped() > 0 {
            info!("({} older events dropped)", listener.log_dropped() as u32);
        }
        for i in 0..listener.log_len() {
            let mut line: String<128> = String::new();
            listener.log_line(i, &mut line);
            info!("{}", line.as_str());
        }
        info!(
            "fields seen: {}, frames answered: {}, NDEF file updates: {}",
            listener.field_count(),
            listener.frame_count(),
            target.app.update_count() as u32
        );

        // What the NDEF file holds now (a phone may have written to it)
        let f = target.app.ndef_file();
        let nlen = (f[0] as usize) << 8 | f[1] as usize;
        if nlen == 0 || nlen > NDEF_FILE_SIZE - 2 {
            info!("no NDEF message");
        } else {
            log_message(&f[2..2 + nlen]);
        }
    }
}

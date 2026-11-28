//! # ST25R3916 NFC Reader: NTAG over I2C (Embassy)
//!
//! Identifies an NTAG21x, dumps its memory, decodes the NDEF records and can write a URI
//! record. Also runs the read-only NTAG identification commands `GET_VERSION`, `READ_SIG`
//! and `READ_CNT`.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Module:** M5Stack NFC Universal Unit (ST25R3916) on its Qwiic/Grove cable
//! - **Tag:** NTAG213, NTAG215 or NTAG216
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
//! Hold the tag flat against the antenna. Set `WRITE_URI` to `true` to write a URI record
//! (this overwrites the NDEF message on the tag).
//!
//! ## Driver
//!
//! `rnfc-st25r39` and `rnfc` come from a fork of `embassy-rs/rnfc`
//! (<https://github.com/melastmohican/rnfc>, branch `m5nfc-patches`). The fork adds support
//! for the 4-bit ACK a Type 2 tag answers a WRITE with; upstream reports it as a receive
//! error. Reads need no patch.
//!
//! ## Run
//!
//! ```bash
//! cargo run --example st25r3916_ntag_i2c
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
use embassy_rp::i2c::{Blocking, Config, I2c};
use embassy_rp::peripherals::I2C0;
use embassy_time::Timer;
use embedded_hal::digital::{ErrorType, InputPin};
use panic_probe as _;
use rnfc::iso14443a::Poller;
use rnfc::traits::iso14443a::Reader;
use rnfc::traits::iso14443a_ll::{Error as LlError, ErrorKind, Frame, Reader as LlReader};
use rnfc_st25r39::iso14443a::Iso14443a;
use rnfc_st25r39::{I2cInterface, Interface, St25r39};

/// Set to `true` to write a URI record to the tag. Overwrites the existing NDEF message.
const WRITE_URI: bool = false;

/// URI written when `WRITE_URI` is set: prefix code 0x02 means "https://www."
const URI_PREFIX_CODE: u8 = 0x02;
const URI_REST: &[u8] = b"rust-lang.org";

/// 7-bit I2C address of the ST25R3916 on the M5Stack unit
const ST25R_ADDRESS: u8 = 0x50;

/// Chip identity register: bits 7:3 chip type (0x05 = ST25R3916), bits 2:0 revision
const REG_IC_IDENTITY: u8 = 0x3F;

/// First user-memory page of an NTAG
const FIRST_USER_PAGE: u8 = 4;

/// Type 2 commands (NTAG21x datasheet)
const T2_READ: u8 = 0x30;
const T2_WRITE: u8 = 0xA2;
const NTAG_GET_VERSION: u8 = 0x60;
const NTAG_READ_SIG: u8 = 0x3C;
const NTAG_READ_CNT: u8 = 0x39;

/// Reply timeouts in carrier clocks (13.56 MHz): 5 ms for reads, 10 ms for writes
const READ_TIMEOUT_1FC: u32 = 65_536;
const WRITE_TIMEOUT_1FC: u32 = 135_600;

/// The tag's 4-bit ACK after a WRITE
const T2_ACK: u8 = 0x0A;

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

#[derive(Clone, Copy, Format)]
enum Error {
    /// The tag did not answer
    Timeout,
    /// CRC, parity, framing or collision error on receive
    Frame,
    /// Chip or I2C failure
    Chip,
    /// The tag answered a WRITE with a 4-bit NAK (code in the low nibble)
    Nack(u8),
    /// Unexpected reply length
    BadReply,
}

fn from_ll<E: LlError>(e: E) -> Error {
    match e.kind() {
        ErrorKind::Timeout => Error::Timeout,
        ErrorKind::Corruption => Error::Frame,
        _ => Error::Chip,
    }
}

/// One field-on session: the field is on while this lives and off after it is dropped, which
/// also power-cycles a tag that an earlier select left active.
struct Session<'a> {
    ll: Iso14443a<'a, Iface, NoIrq>,
    uid: [u8; 10],
    uid_len: usize,
    atqa: [u8; 2],
    sak: u8,
}

async fn open(rf: &mut Rf) -> Result<Session<'_>, Error> {
    let mut ll = rf.start_iso14443a().await.map_err(|_| Error::Chip)?;
    let (uid, uid_len, atqa, sak) = {
        let mut poller = Poller::new(&mut ll);
        let card = poller.select_any().await.map_err(|e| match e {
            rnfc::iso14443a::Error::Lower(l) => from_ll(l),
            rnfc::iso14443a::Error::Protocol => Error::BadReply,
        })?;
        let mut uid = [0u8; 10];
        let n = card.uid().len().min(uid.len());
        uid[..n].copy_from_slice(&card.uid()[..n]);
        (uid, n, card.atqa(), card.sak())
    };
    Ok(Session {
        ll,
        uid,
        uid_len,
        atqa,
        sak,
    })
}

impl Session<'_> {
    /// READ returns 4 pages (16 bytes) starting at `page`.
    async fn read_pages(&mut self, page: u8) -> Result<[u8; 16], Error> {
        let mut rx = [0u8; 18];
        let bits = self
            .ll
            .transceive(
                &[T2_READ, page],
                &mut rx,
                Frame::Standard {
                    timeout_1fc: READ_TIMEOUT_1FC,
                },
            )
            .await
            .map_err(from_ll)?;
        if bits != 16 * 8 {
            return Err(Error::BadReply);
        }
        let mut out = [0u8; 16];
        out.copy_from_slice(&rx[..16]);
        Ok(out)
    }

    /// WRITE one 4-byte page. The tag answers with a 4-bit ACK without CRC, which needs the
    /// `Frame::StandardShortRx` patch in the rnfc fork.
    async fn write_page(&mut self, page: u8, data: [u8; 4]) -> Result<(), Error> {
        let tx = [T2_WRITE, page, data[0], data[1], data[2], data[3]];
        let mut rx = [0u8; 4];
        let bits = self
            .ll
            .transceive(
                &tx,
                &mut rx,
                Frame::StandardShortRx {
                    timeout_1fc: WRITE_TIMEOUT_1FC,
                },
            )
            .await
            .map_err(from_ll)?;
        if bits != 4 {
            return Err(Error::BadReply);
        }
        match rx[0] & 0x0F {
            T2_ACK => Ok(()),
            code => Err(Error::Nack(code)),
        }
    }

    /// One read-only identification command; `want` is the reply length in bytes.
    async fn ident(&mut self, cmd: [u8; 2], len: usize, want: usize) -> Result<[u8; 32], Error> {
        let mut rx = [0u8; 40]; // room for the CRC_A before it is stripped
        let bits = self
            .ll
            .transceive(
                &cmd[..len],
                &mut rx,
                Frame::Standard {
                    timeout_1fc: READ_TIMEOUT_1FC,
                },
            )
            .await
            .map_err(from_ll)?;
        if bits != want * 8 {
            return Err(Error::BadReply);
        }
        let mut out = [0u8; 32];
        out[..want].copy_from_slice(&rx[..want]);
        Ok(out)
    }
}

/// NTAG family name from a `GET_VERSION` reply (NTAG21x datasheet, Table 28).
fn version_name(v: &[u8]) -> &'static str {
    match v {
        [_, 0x04, 0x04, _, _, _, 0x0F, _] => "NTAG213",
        [_, 0x04, 0x04, _, _, _, 0x11, _] => "NTAG215",
        [_, 0x04, 0x04, _, _, _, 0x13, _] => "NTAG216",
        [_, 0x04, 0x04, ..] => "NTAG, unknown size",
        _ => "not an NTAG",
    }
}

/// Tag name from the capability container size byte (page 3, byte 2 = size / 8).
fn ntag_name(cc_size: u8) -> &'static str {
    match cc_size {
        0x12 => "NTAG213 (144 bytes)",
        0x3E => "NTAG215 (496 bytes)",
        0x6D => "NTAG216 (872 bytes)",
        _ => "unknown NTAG size",
    }
}

/// URI abbreviation for the first byte of a URI record payload.
fn uri_prefix(code: u8) -> &'static str {
    match code {
        0x01 => "http://www.",
        0x02 => "https://www.",
        0x03 => "http://",
        0x04 => "https://",
        0x05 => "tel:",
        0x06 => "mailto:",
        _ => "",
    }
}

/// Decodes the NDEF records out of the tag's user memory and logs them.
///
/// Layout: TLV `03 <len> <records> FE`. Only short records (SR flag) with a one-byte
/// type and no ID are handled, which covers URI ('U') and well-known text ('T') records.
fn log_ndef(mem: &[u8]) {
    // Skip NULL TLVs (0x00) before the NDEF TLV
    let Some(start) = mem.iter().position(|&b| b != 0x00) else {
        info!("NDEF: tag is empty");
        return;
    };
    if mem[start] != 0x03 {
        info!("NDEF: no NDEF TLV (first TLV tag 0x{=u8:02x})", mem[start]);
        return;
    }
    let Some(&len) = mem.get(start + 1) else {
        return;
    };
    if len == 0 {
        info!("NDEF: message is empty");
        return;
    }
    if len == 0xFF {
        info!("NDEF: message longer than 254 bytes, not decoded");
        return;
    }
    let msg_end = (start + 2 + len as usize).min(mem.len());
    let mut rec = &mem[(start + 2).min(mem.len())..msg_end];
    if msg_end < start + 2 + len as usize {
        warn!("NDEF: message is longer than the buffer, later records are cut off");
    }

    // Walk the records until the message end flag (ME, bit 6) or the buffer runs out
    while rec.len() >= 4 {
        let header = rec[0];
        let short_record = header & 0x10 != 0;
        let has_id = header & 0x08 != 0;
        let type_len = rec[1] as usize;
        if !short_record || has_id || type_len != 1 {
            info!("NDEF: record not decoded (header 0x{=u8:02x})", header);
            return;
        }
        let payload_len = rec[2] as usize;
        let kind = rec[3];
        let end = (4 + payload_len).min(rec.len());
        let payload = &rec[4..end];
        match kind {
            b'U' if !payload.is_empty() => {
                let rest = core::str::from_utf8(&payload[1..]).unwrap_or("<not utf-8>");
                info!("NDEF URI: {}{}", uri_prefix(payload[0]), rest);
            }
            b'T' if !payload.is_empty() => {
                // First byte: bit 7 = UTF-16 flag, bits 0-5 = language code length
                let lang_len = (payload[0] & 0x3F) as usize;
                let text = payload
                    .get(1 + lang_len..)
                    .and_then(|t| core::str::from_utf8(t).ok())
                    .unwrap_or("<not utf-8>");
                info!("NDEF text: {}", text);
            }
            other => info!(
                "NDEF: record type 0x{=u8:02x}, {} bytes",
                other, payload_len as u32
            ),
        }
        if header & 0x40 != 0 {
            return;
        }
        rec = &rec[end..];
    }
}

/// Builds the NDEF TLV for `URI_PREFIX_CODE` + `URI_REST` into `buf` and returns its length.
fn build_uri_tlv(buf: &mut [u8; 32]) -> usize {
    let payload_len = 1 + URI_REST.len();
    // Record: header D1 (MB|ME|SR|TNF=1), type length 1, payload length, type 'U', payload
    let record_len = 4 + payload_len;
    buf[0] = 0x03;
    buf[1] = record_len as u8;
    buf[2] = 0xD1;
    buf[3] = 0x01;
    buf[4] = payload_len as u8;
    buf[5] = b'U';
    buf[6] = URI_PREFIX_CODE;
    buf[7..7 + URI_REST.len()].copy_from_slice(URI_REST);
    let end = 7 + URI_REST.len();
    buf[end] = 0xFE; // terminator TLV
    end + 1
}

/// Optionally writes the URI record, then dumps memory and decodes NDEF.
async fn handle_ntag(s: &mut Session<'_>) {
    // Page 3 is the capability container: E1 <version> <size/8> <access>
    let Ok(first) = s.read_pages(0).await else {
        warn!("Could not read the tag header");
        return;
    };
    let cc_page = &first[12..16];
    if cc_page[0] != 0xE1 {
        warn!(
            "Capability container 0x{=u8:02x} is not 0xE1: tag is blank or not NDEF-formatted",
            cc_page[0]
        );
    }
    info!("Type: {}", ntag_name(cc_page[2]));
    let user_pages = (cc_page[2] as u16 * 8 / 4) as u8;

    if WRITE_URI {
        let mut tlv = [0u8; 32];
        let len = build_uri_tlv(&mut tlv);
        info!(
            "Writing URI https://www.{}",
            core::str::from_utf8(URI_REST).unwrap_or("")
        );
        for (i, chunk) in tlv[..len].chunks(4).enumerate() {
            let mut page = [0u8; 4];
            page[..chunk.len()].copy_from_slice(chunk);
            let n = FIRST_USER_PAGE + i as u8;
            if let Err(e) = s.write_page(n, page).await {
                warn!("Write of page {=u8} failed: {}", n, e);
                warn!("Giving up, the NDEF message on the tag is incomplete");
                return;
            }
        }
        info!("Write done, reading back");
    }

    // Dump header pages 0-3, then the user area. NTAG reads return 4 pages at a time.
    let mut ndef_mem = [0u8; 64];
    let last_page = FIRST_USER_PAGE + user_pages;
    let mut page = 0u8;
    while page < last_page {
        let Ok(data) = s.read_pages(page).await else {
            warn!("Read of page {=u8} failed", page);
            return;
        };
        for (i, p) in data.chunks(4).enumerate() {
            let n = page + i as u8;
            if n < last_page {
                info!("page {=u8:02}: {=[u8]:02x}", n, p);
            }
        }
        if page >= FIRST_USER_PAGE {
            let off = ((page - FIRST_USER_PAGE) as usize) * 4;
            if off < ndef_mem.len() {
                let n = (ndef_mem.len() - off).min(16);
                ndef_mem[off..off + n].copy_from_slice(&data[..n]);
            }
        }
        page += 4;
    }

    log_ndef(&ndef_mem);
}

/// `GET_VERSION`, `READ_SIG` and `READ_CNT`, each in a session of its own because a tag that
/// refuses one command (4-bit NAK) is left unresponsive until the field is cycled.
async fn identify(rf: &mut Rf) {
    match open(rf).await {
        Ok(mut s) => match s.ident([NTAG_GET_VERSION, 0], 1, 8).await {
            Ok(v) => info!("Version: {=[u8]:02x} ({})", &v[..8], version_name(&v[..8])),
            Err(e) => warn!("GET_VERSION: {}", e),
        },
        Err(e) => warn!("GET_VERSION: no tag ({})", e),
    }
    match open(rf).await {
        Ok(mut s) => match s.ident([NTAG_READ_SIG, 0x00], 2, 32).await {
            Ok(v) => info!("Signature: {=[u8]:02x}", &v[..32]),
            Err(e) => warn!("READ_SIG: {}", e),
        },
        Err(e) => warn!("READ_SIG: no tag ({})", e),
    }
    match open(rf).await {
        Ok(mut s) => match s.ident([NTAG_READ_CNT, 0x02], 2, 3).await {
            Ok(v) => info!(
                "Counter: {}",
                v[0] as u32 | (v[1] as u32) << 8 | (v[2] as u32) << 16
            ),
            Err(Error::Timeout) | Err(Error::Frame) => info!("Counter: not readable (NAK)"),
            Err(e) => warn!("READ_CNT: {}", e),
        },
        Err(e) => warn!("READ_CNT: no tag ({})", e),
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("ST25R3916 NTAG Example for RP2350 (Embassy)");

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

    info!("Waiting for an NTAG... hold it against the antenna");

    let mut last_uid = [0u8; 10];
    let mut last_len = 0usize;

    loop {
        let mut report = false;
        match open(&mut rf).await {
            Ok(mut s) => {
                // Report each tag once, not on every poll while it stays in the field
                if s.uid_len != last_len || s.uid[..s.uid_len] != last_uid[..last_len] {
                    info!(
                        "Card: UID {=[u8]:02x} ({} bytes), ATQA 0x{=u8:02x}{=u8:02x}, SAK 0x{=u8:02x}",
                        &s.uid[..s.uid_len],
                        s.uid_len as u32,
                        s.atqa[1],
                        s.atqa[0],
                        s.sak
                    );
                    last_uid = s.uid;
                    last_len = s.uid_len;
                    if s.sak == 0x00 {
                        handle_ntag(&mut s).await;
                        report = true;
                    } else {
                        info!("Not a Type 2 tag (SAK 0x{=u8:02x}), skipping", s.sak);
                    }
                }
            }
            // No tag in the field is the normal case, not an error
            Err(_) => last_len = 0,
        }
        if report {
            identify(&mut rf).await;
        }

        Timer::after_millis(300).await;
    }
}

//! # ST25R3916 NFC Reader: Mifare Classic Dump over I2C (Embassy)
//!
//! Detects a Mifare Classic card, finds a working key for every sector from a list of
//! well-known default keys, and dumps the readable blocks. Read-only: nothing is written.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2
//! - **Module:** M5Stack NFC Universal Unit (ST25R3916) on its Qwiic/Grove cable
//! - **Card:** Mifare Classic 1K (SAK 0x08) or Mini (SAK 0x09). 4K cards (SAK 0x18) are
//!   dumped up to sector 15 only.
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
//! Hold the card flat against the antenna.
//!
//! ## Run
//!
//! ```bash
//! cargo run --example st25r3916_mifare_classic_i2c
//! ```
//!
//! ## How it works
//!
//! The ST25R3916 has no Mifare Classic engine: the authentication runs in the host with a
//! software Crypto1, and the encrypted frames need bit-level control that `rnfc-st25r39`
//! does not expose. So this example drives the chip directly through `Raw::interface()`
//! (the same patch the tag emulation example uses) and does the ISO14443A anticollision,
//! the Crypto1 three-pass authentication and the encrypted block reads itself.
//!
//! - **Frames:** `0x60` authenticates with key A, `0x30` reads a 16-byte block. The sector
//!   trailer (last block of each sector) is shown as read from the card: key A always reads
//!   back as zeros, and key B is readable only if the access bits allow it.
//! - **Encrypted frames:** the reader supplies the parity bits, so the chip runs with
//!   `no_tx_par` and the FIFO holds a 9 bit per byte bitstream. Received parity is checked
//!   (and stripped) by the chip; the parity errors that encrypted frames produce are
//!   expected and ignored, the decrypted CRC is what decides.
//! - **Crypto1:** implemented from the published Mifare Classic algorithm (Garcia et al.,
//!   "Dismantling MIFARE Classic"). Only the reader side is needed: load the key, feed the
//!   card nonce, then encrypt `Nr`/`Ar` and decrypt `At` and the block data.
//! - **Card state:** a failed authentication leaves the card in a state where it ignores
//!   further commands, so the field is cycled (card powered down) and the card selected
//!   again before every key attempt.
//!
//! ## Troubleshooting
//!
//! - **`no default key`.** The sector uses a custom key. Add it to `KEYS`.
//! - **`card changed`.** A different card was presented during the dump. Present the same
//!   card again.
//! - **`Card lost`.** The card was moved out of the field during the dump.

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
use embassy_time::{Duration, Instant, Timer};
use embedded_hal::digital::{ErrorType, InputPin};
use panic_probe as _;
use rnfc_st25r39::{I2cInterface, Interface, St25r39};

/// Well-known default keys, tried in order for every sector.
const KEYS: [[u8; 6]; 8] = [
    [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], // factory default
    [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5], // MAD key A
    [0xD3, 0xF7, 0xD3, 0xF7, 0xD3, 0xF7], // NDEF key A
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    [0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5],
    [0x4D, 0x3A, 0x99, 0xC3, 0x51, 0xDD],
    [0x1A, 0x98, 0x2C, 0x7E, 0x45, 0x9A],
    [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF],
];

/// Mifare Classic commands
const MIFARE_AUTH_KEY_A: u8 = 0x60;
const MIFARE_READ: u8 = 0x30;

/// 7-bit I2C address of the ST25R3916 on the M5Stack unit
const ST25R_ADDRESS: u8 = 0x50;

/// Chip identity register: bits 7:3 chip type (0x05 = ST25R3916), bits 2:0 revision
const REG_IC_IDENTITY: u8 = 0x3F;

// Registers (space A unless noted). Space B is 0x40 + its own address, as in the driver.
const REG_ISO14443A: u8 = 0x05;
const REG_AUX: u8 = 0x0A;
const REG_RX_CONF2: u8 = 0x0C;
const REG_TIMER_EMV: u8 = 0x12;
const REG_IRQ_MAIN: u8 = 0x1A; // 4 registers
const REG_NRT1: u8 = 0x10;
const REG_NRT2: u8 = 0x11;
const REG_FIFO_STATUS1: u8 = 0x1E;
const REG_FIFO_STATUS2: u8 = 0x1F;
const REG_NUM_TX1: u8 = 0x22;
const REG_NUM_TX2: u8 = 0x23;
const REG_CORR_CONF1: u8 = 0x40 + 0x0C; // space B

// Direct commands
const CMD_STOP: u8 = 0xC2;
const CMD_TX_WITH_CRC: u8 = 0xC4;
const CMD_TX_WITHOUT_CRC: u8 = 0xC5;
const CMD_TX_WUPA: u8 = 0xC7;
const CMD_RESET_RXGAIN: u8 = 0xD5;
const CMD_CLEAR_FIFO: u8 = 0xDB;
const CMD_STOP_NRT: u8 = 0xE8;

/// ISO14443A settings register
const ISO_NO_TX_PAR: u8 = 0x80;
const ISO_ANTCL: u8 = 0x01;

/// Auxiliary definition register: keep the CRC in the FIFO instead of checking it
const AUX_NO_CRC_RX: u8 = 0x80;

// Interrupt bits, laid out as the four IRQ main registers (main | timer << 8 | error << 16)
const IRQ_COL: u32 = 1 << 2;
const IRQ_TXE: u32 = 1 << 3;
const IRQ_RXE: u32 = 1 << 4;
const IRQ_NRE: u32 = 1 << 14;
const IRQ_ERR1: u32 = 1 << 20;
const IRQ_PAR: u32 = 1 << 22;
const IRQ_CRC: u32 = 1 << 23;
const IRQ_ERRORS: u32 = IRQ_ERR1 | IRQ_PAR | IRQ_CRC;

/// Software safety net for the interrupt polls; the chip's own timers decide timeouts.
const TX_TIMEOUT_US: u64 = 10_000;
const RX_TIMEOUT_US: u64 = 50_000;

/// Largest frame the example handles: a 16-byte read plus CRC
const BUF_LEN: usize = 32;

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
    /// Chip or I2C failure
    Chip,
    /// The card did not answer
    Timeout,
    /// CRC, parity or framing error on receive
    Framing,
    /// More than one card answered the anticollision
    Collision,
    /// Unexpected reply
    BadReply,
}

/// A card found by `select`.
struct Card {
    uid: [u8; 10],
    uid_len: usize,
    atqa: [u8; 2],
    sak: u8,
}

impl Card {
    /// The four UID bytes the authentication uses, as a big-endian word.
    fn uid_word(&self) -> u32 {
        let s = &self.uid[self.uid_len.saturating_sub(4)..self.uid_len.max(4)];
        u32::from_be_bytes([s[0], s[1], s[2], s[3]])
    }

    fn same_uid(&self, other: &Card) -> bool {
        self.uid_len == other.uid_len && self.uid[..self.uid_len] == other.uid[..other.uid_len]
    }
}

// ============================================================================
// Crypto1 (Mifare Classic)
// ============================================================================

/// 48-bit LFSR feedback taps of `x^48 + x^43 + x^39 + x^38 + x^36 + x^34 + x^33 + x^31 +
/// x^29 + x^24 + x^23 + x^21 + x^19 + x^13 + x^9 + x^7 + x^6 + x^5 + 1`.
/// Bits are numbered 0..47 with bit 0 the first stage.
const CRYPTO1_TAPS: u64 = (1 << 4)
    | (1 << 5)
    | (1 << 6)
    | (1 << 8)
    | (1 << 12)
    | (1 << 18)
    | (1 << 20)
    | (1 << 22)
    | (1 << 23)
    | (1 << 28)
    | (1 << 30)
    | (1 << 32)
    | (1 << 33)
    | (1 << 35)
    | (1 << 37)
    | (1 << 38)
    | (1 << 42)
    | (1 << 47);

const CRYPTO1_MASK: u64 = (1 << 48) - 1;

/// Crypto1 as used by Mifare Classic, reader side.
///
/// The LFSR is clocked with the plaintext during the authentication and free-runs
/// afterwards; the parity bit of a byte uses the keystream bit that follows its 8 data bits.
struct Crypto1 {
    state: u64,
}

impl Crypto1 {
    /// Loads the 48-bit key (byte 0 in bits 47:40).
    fn new(key: u64) -> Self {
        let mut state = 0u64;
        for i in 0..48 {
            if (key >> (i ^ 7)) & 1 != 0 {
                state |= 1 << i;
            }
        }
        Self { state }
    }

    /// One clock: returns the keystream bit and feeds `input` into the LFSR.
    fn bit(&mut self, input: u8) -> u8 {
        let z = self.filter();
        let feedback = (self.state & CRYPTO1_TAPS).count_ones() as u64 & 1;
        self.state = ((self.state << 1) | feedback) & CRYPTO1_MASK;
        self.state ^= input as u64 & 1;
        z
    }

    /// Clocks one byte, least significant bit first.
    fn byte(&mut self, input: u8) -> u8 {
        let mut out = 0u8;
        for i in 0..8 {
            out |= self.bit((input >> i) & 1) << i;
        }
        out
    }

    /// Clocks one word, most significant bit first (`in ^ 24` indexing as on the card).
    fn word(&mut self, input: u32) -> u32 {
        let mut out = 0u32;
        for i in 0..32 {
            out |= (self.bit(((input >> (i ^ 24)) & 1) as u8) as u32) << (24 ^ i);
        }
        out
    }

    /// Keystream bit for the parity position after a full byte.
    fn parity_bit(&self) -> u8 {
        self.filter()
    }

    /// The nonlinear filter function, on LFSR stages 0..38.
    fn filter(&self) -> u8 {
        let b = |i: u32| ((self.state >> i) & 1) as u8;
        let b5 = filter_b(b(6), b(4), b(2), b(0));
        let a4 = filter_a(b(14), b(12), b(10), b(8));
        let b3 = filter_b(b(22), b(20), b(18), b(16));
        let b2 = filter_b(b(30), b(28), b(26), b(24));
        let a1 = filter_a(b(38), b(36), b(34), b(32));
        filter_c(a1, b2, b3, a4, b5)
    }
}

fn filter_a(a: u8, b: u8, c: u8, d: u8) -> u8 {
    ((a | b) ^ (a & d)) ^ (c & ((a ^ b) | d))
}

fn filter_b(a: u8, b: u8, c: u8, d: u8) -> u8 {
    ((a & b) | c) ^ ((a ^ b) & (c | d))
}

fn filter_c(a: u8, b: u8, c: u8, d: u8, e: u8) -> u8 {
    (a | ((b | e) & (d ^ e))) ^ ((a ^ (b & d)) & ((c ^ d) | (b & e)))
}

/// The card's 32-bit PRNG, as the card advances it: `x >> 1 | (x >> 16 ^ x >> 18 ^ x >> 19 ^ x >> 21) << 31`
/// with the bytes swapped so that bit 0 of the value is the first bit on the air.
fn prng_successor(x: u32, n: u32) -> u32 {
    let mut x = x.swap_bytes();
    for _ in 0..n {
        x = (x >> 1) | (((x >> 16) ^ (x >> 18) ^ (x >> 19) ^ (x >> 21)) << 31);
    }
    x.swap_bytes()
}

// ============================================================================
// Mifare helpers
// ============================================================================

/// CRC_A as the card computes it (poly 0x8408 reflected, init 0x6363).
fn crc_a(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x6363;
    for &b in data {
        let mut x = b ^ (crc as u8);
        x ^= x << 4;
        crc = (crc >> 8) ^ ((x as u16) << 8) ^ ((x as u16) << 3) ^ ((x as u16) >> 4);
    }
    crc
}

/// Odd parity bit of a byte.
fn odd_parity(byte: u8) -> u8 {
    (byte.count_ones() as u8 ^ 1) & 1
}

/// Packs data bytes and their parity bits into the 9-bit-per-byte FIFO bitstream.
fn encode_parity(data: &[u8], parity: &[u8], out: &mut [u8]) {
    out.fill(0);
    for (i, (&d, &p)) in data.iter().zip(parity.iter()).enumerate() {
        let base = i * 9;
        for j in 0..8 {
            out[(base + j) / 8] |= ((d >> j) & 1) << ((base + j) % 8);
        }
        out[(base + 8) / 8] |= (p & 1) << ((base + 8) % 8);
    }
}

// ============================================================================
// Chip access
// ============================================================================

/// The ST25R3916, driven register by register.
struct Chip<'a> {
    iface: &'a mut Iface,
    rx: [u8; BUF_LEN],
    /// Interrupt flags already read from the chip but not consumed by a wait yet.
    pending: u32,
}

impl<'a> Chip<'a> {
    fn new(iface: &'a mut Iface) -> Self {
        Self {
            iface,
            rx: [0; BUF_LEN],
            pending: 0,
        }
    }

    // ---- register and FIFO access ----

    fn cmd(&mut self, cmd: u8) -> Result<(), Error> {
        self.iface.do_command(cmd).map_err(|_| Error::Chip)
    }

    fn reg(&mut self, reg: u8) -> Result<u8, Error> {
        self.iface.read_reg(reg).map_err(|_| Error::Chip)
    }

    fn set_reg(&mut self, reg: u8, val: u8) -> Result<(), Error> {
        self.iface.write_reg(reg, val).map_err(|_| Error::Chip)
    }

    fn set_bits(&mut self, reg: u8, bits: u8) -> Result<(), Error> {
        let v = self.reg(reg)?;
        self.set_reg(reg, v | bits)
    }

    fn clear_bits(&mut self, reg: u8, bits: u8) -> Result<(), Error> {
        let v = self.reg(reg)?;
        self.set_reg(reg, v & !bits)
    }

    fn write_fifo(&mut self, data: &[u8]) -> Result<(), Error> {
        self.iface.write_fifo(data).map_err(|_| Error::Chip)
    }

    fn read_fifo(&mut self, out: &mut [u8]) -> Result<(), Error> {
        self.iface.read_fifo(out).map_err(|_| Error::Chip)
    }

    /// Reads the four interrupt registers, which clears the flags that were set.
    fn irqs(&mut self) -> Result<u32, Error> {
        let mut b = [0u8; 4];
        self.iface
            .read_regs(REG_IRQ_MAIN, &mut b)
            .map_err(|_| Error::Chip)?;
        Ok(u32::from_le_bytes(b))
    }

    fn clear_irqs(&mut self) -> Result<(), Error> {
        let _ = self.irqs()?;
        self.pending = 0;
        Ok(())
    }

    /// Polls the interrupt flags until one of `want` is set.
    ///
    /// Flags are kept in `pending`: a response can arrive while the end of transmission is
    /// being waited for, and it must not be dropped.
    fn wait(&mut self, want: u32, timeout_us: u64) -> Result<u32, Error> {
        let deadline = Instant::now() + Duration::from_micros(timeout_us);
        loop {
            self.pending |= self.irqs()?;
            let got = self.pending & want;
            if got != 0 {
                self.pending &= !got;
                return Ok(got);
            }
            if Instant::now() > deadline {
                return Err(Error::Timeout);
            }
        }
    }

    /// FIFO byte count and the number of valid bits in its last byte (0 = full byte).
    fn fifo_status(&mut self) -> Result<(usize, u8), Error> {
        let s1 = self.reg(REG_FIFO_STATUS1)?;
        let s2 = self.reg(REG_FIFO_STATUS2)?;
        let bytes = s1 as usize | (((s2 & 0xC0) as usize) << 2);
        Ok((bytes, (s2 >> 1) & 0x07))
    }

    /// No-response timer in 64/fc steps, so 1 ms is 13560/64 steps.
    fn set_nrt_ms(&mut self, ms: u32) -> Result<(), Error> {
        let steps = ((ms as u64 * 13_560) / 64).min(0xFFFF) as u16;
        self.clear_bits(REG_TIMER_EMV, 0x01)?; // 64/fc units
        self.set_reg(REG_NRT1, (steps >> 8) as u8)?;
        self.set_reg(REG_NRT2, steps as u8)?;
        Ok(())
    }

    /// Common setup for one ISO14443A frame.
    fn prepare(
        &mut self,
        bits: u16,
        manual_parity: bool,
        no_crc_check: bool,
        anticoll: bool,
        fwt_ms: u32,
    ) -> Result<(), Error> {
        self.cmd(CMD_STOP)?;
        self.cmd(CMD_RESET_RXGAIN)?;

        let mut iso = 0u8;
        if manual_parity {
            // We supply the parity bits; reception still uses the chip's parity check.
            iso |= ISO_NO_TX_PAR;
        }
        if anticoll {
            iso |= ISO_ANTCL;
        }
        self.set_reg(REG_ISO14443A, iso)?;

        if no_crc_check {
            self.set_bits(REG_AUX, AUX_NO_CRC_RX)?;
        } else {
            self.clear_bits(REG_AUX, AUX_NO_CRC_RX)?;
        }

        // Same receive settings as the rnfc driver uses; AGC off for anticollision.
        self.set_reg(REG_RX_CONF2, if anticoll { 0x25 } else { 0x2D })?;
        self.set_reg(REG_CORR_CONF1, if anticoll { 0x11 } else { 0x51 })?;

        self.set_nrt_ms(fwt_ms)?;
        self.set_reg(REG_NUM_TX1, (bits >> 8) as u8)?;
        self.set_reg(REG_NUM_TX2, bits as u8)?;
        self.cmd(CMD_CLEAR_FIFO)?;
        self.clear_irqs()?;
        Ok(())
    }

    /// Starts a transmission and waits for the end of it.
    fn transmit(&mut self, cmd: u8) -> Result<(), Error> {
        self.cmd(cmd)?;
        let seen = match self.wait(IRQ_TXE | IRQ_ERR1, TX_TIMEOUT_US) {
            Ok(seen) => seen,
            Err(e) => {
                debug!("TX 0x{=u8:02x}: no TXE ({})", cmd, e);
                return Err(e);
            }
        };
        if seen & IRQ_TXE == 0 {
            return Err(Error::Chip);
        }
        Ok(())
    }

    /// Waits for a frame and reads it into `rx`. Returns the data byte count.
    fn receive(
        &mut self,
        keep_crc: bool,
        check_parity: bool,
        check_crc: bool,
    ) -> Result<usize, Error> {
        let seen = match self.wait(IRQ_RXE | IRQ_NRE | IRQ_ERRORS, RX_TIMEOUT_US) {
            Ok(seen) => seen,
            Err(e) => {
                self.cmd(CMD_STOP_NRT)?;
                return Err(e);
            }
        };
        self.cmd(CMD_STOP_NRT)?;

        if seen & IRQ_RXE == 0 {
            return Err(if seen & IRQ_NRE != 0 {
                Error::Timeout
            } else {
                Error::Framing
            });
        }
        if seen & IRQ_ERR1 != 0 {
            return Err(Error::Framing);
        }
        if check_parity && seen & IRQ_PAR != 0 {
            return Err(Error::Framing);
        }
        if check_crc && seen & IRQ_CRC != 0 {
            return Err(Error::Framing);
        }

        let (bytes, last_bits) = self.fifo_status()?;
        if bytes == 0 || last_bits != 0 {
            // Every frame this example expects is a whole number of bytes.
            return Err(Error::BadReply);
        }
        let mut n = bytes.min(self.rx.len());
        {
            let rx = &mut self.rx[..n];
            self.iface.read_fifo(rx).map_err(|_| Error::Chip)?;
        }
        if !keep_crc && n >= 2 {
            n -= 2;
        }
        Ok(n)
    }

    // ---- ISO14443A frames ----

    /// WUPA: brings every card in the field back to IDLE and returns its ATQA.
    fn wupa(&mut self) -> Result<[u8; 2], Error> {
        self.prepare(0, false, true, false, 5)?;
        self.transmit(CMD_TX_WUPA)?;
        let n = self.receive(true, true, false)?;
        if n < 2 {
            return Err(Error::BadReply);
        }
        Ok([self.rx[0], self.rx[1]])
    }

    /// Sends `[sel, 0x20]` and returns the 5-byte anticollision answer (UID + BCC).
    fn anticoll(&mut self, sel: u8) -> Result<[u8; 5], Error> {
        self.prepare(16, false, true, true, 5)?;
        self.write_fifo(&[sel, 0x20])?;
        self.transmit(CMD_TX_WITHOUT_CRC)?;

        let seen = self.wait(IRQ_RXE | IRQ_NRE | IRQ_COL | IRQ_ERRORS, RX_TIMEOUT_US)?;
        self.cmd(CMD_STOP_NRT)?;
        if seen & IRQ_COL != 0 {
            return Err(Error::Collision);
        }
        if seen & IRQ_RXE == 0 {
            return Err(Error::Timeout);
        }
        if seen & (IRQ_ERR1 | IRQ_PAR) != 0 {
            return Err(Error::Framing);
        }

        let (bytes, _) = self.fifo_status()?;
        if bytes < 5 {
            return Err(Error::BadReply);
        }
        let mut out = [0u8; 5];
        self.read_fifo(&mut out)?;
        Ok(out)
    }

    /// SELECT: sends the cascade level's UID and returns the SAK. The chip adds the CRC.
    fn select_level(&mut self, uid5: &[u8; 5], sel: u8) -> Result<u8, Error> {
        let mut frame = [0u8; 7];
        frame[0] = sel;
        frame[1] = 0x70;
        frame[2..7].copy_from_slice(uid5);

        self.prepare(7 * 8, false, false, false, 5)?;
        self.write_fifo(&frame)?;
        self.transmit(CMD_TX_WITH_CRC)?;
        let n = self.receive(false, true, true)?;
        if n < 1 {
            return Err(Error::BadReply);
        }
        Ok(self.rx[0])
    }

    /// WUPA plus the anticollision cascade; leaves target 1 selected.
    fn select(&mut self) -> Result<Card, Error> {
        let atqa = self.wupa()?;

        let levels = [0x93u8, 0x95, 0x97];
        let mut uid = [0u8; 10];
        let mut uid_len = 0usize;
        let mut level = 0usize;
        let sak = loop {
            let sel = levels[level];
            let answer = self.anticoll(sel)?;

            // A cascade tag (0x88) means the UID continues in the next level.
            let (first, count) = if answer[0] == 0x88 { (1, 3) } else { (0, 4) };
            for &b in &answer[first..first + count] {
                if uid_len < uid.len() {
                    uid[uid_len] = b;
                    uid_len += 1;
                }
            }

            let sak = self.select_level(&answer, sel)?;
            if sak & 0x04 == 0 {
                break sak;
            }
            level += 1;
            if level >= levels.len() {
                return Err(Error::BadReply);
            }
        };

        if uid_len != 4 && uid_len != 7 && uid_len != 10 {
            return Err(Error::BadReply);
        }

        Ok(Card {
            uid,
            uid_len,
            atqa,
            sak,
        })
    }

    // ---- Mifare Classic frames ----

    /// Sends a frame with reader-supplied parity and no CRC, returns the reply length.
    fn xfer_parity(&mut self, data: &[u8], parity: &[u8], fwt_ms: u32) -> Result<usize, Error> {
        let bits = 9 * data.len();
        let bytes = bits.div_ceil(8);
        let mut tx = [0u8; BUF_LEN];
        if bytes > tx.len() {
            return Err(Error::BadReply);
        }
        encode_parity(data, parity, &mut tx[..bytes]);

        self.prepare(bits as u16, true, true, false, fwt_ms)?;
        self.write_fifo(&tx[..bytes])?;
        self.transmit(CMD_TX_WITHOUT_CRC)?;
        // Parity errors are expected: the parity bits of an encrypted frame are encrypted too.
        self.receive(true, false, false)
    }

    /// Three-pass authentication with key A. Returns the cipher state on success.
    fn authenticate(&mut self, block: u8, key: &[u8; 6], uid4: u32) -> Result<Crypto1, Error> {
        // 1) AUTH command, plaintext, with CRC
        let mut frame = [0u8; 4];
        frame[0] = MIFARE_AUTH_KEY_A;
        frame[1] = block;
        let crc = crc_a(&frame[..2]);
        frame[2] = crc as u8;
        frame[3] = (crc >> 8) as u8;
        let mut parity = [0u8; 4];
        for i in 0..4 {
            parity[i] = odd_parity(frame[i]);
        }

        let n = match self.xfer_parity(&frame, &parity, 5) {
            Ok(n) => n,
            Err(e) => {
                debug!("AUTH1 block {=u8}: {}", block, e);
                return Err(e);
            }
        };
        // The card's nonce comes back as four plain bytes, without a CRC.
        if n < 4 {
            debug!("AUTH1 block {=u8}: {=usize} bytes", block, n);
            return Err(Error::BadReply);
        }
        let nonce = u32::from_be_bytes([self.rx[0], self.rx[1], self.rx[2], self.rx[3]]);
        debug!("AUTH1 block {=u8}: nonce 0x{=u32:08x}", block, nonce);

        // 2) Encrypt Nr and Ar, expect At
        let mut cs = Crypto1::new(key_word(key));
        cs.word(uid4 ^ nonce);

        let nr = Instant::now().as_micros() as u32;
        let mut ab = [0u8; 8];
        let mut ab_parity = [0u8; 8];
        for (i, &plain) in nr.to_be_bytes().iter().enumerate() {
            ab[i] = cs.byte(plain) ^ plain;
            ab_parity[i] = cs.parity_bit() ^ odd_parity(plain);
        }

        // The card advances its PRNG 32 bits, then Ar is the next four bytes, At the four
        // after that (`prng_successor` keeps the byte order of the received nonce).
        let mut prng = prng_successor(nonce, 32);
        for i in 4..8 {
            prng = prng_successor(prng, 8);
            let plain = prng as u8;
            ab[i] = cs.byte(0) ^ plain;
            ab_parity[i] = cs.parity_bit() ^ odd_parity(plain);
        }
        let at_expected = prng_successor(prng, 32) ^ cs.word(0);

        let n = match self.xfer_parity(&ab, &ab_parity, 5) {
            Ok(n) => n,
            Err(e) => {
                debug!("AUTH2 block {=u8}: {}", block, e);
                return Err(e);
            }
        };
        if n != 4 {
            debug!("AUTH2 block {=u8}: {=usize} bytes", block, n);
            return Err(Error::Timeout);
        }
        let at = u32::from_be_bytes([self.rx[0], self.rx[1], self.rx[2], self.rx[3]]);
        if at != at_expected {
            debug!(
                "AUTH2 block {=u8}: At 0x{=u32:08x}, expected 0x{=u32:08x}",
                block, at, at_expected
            );
            return Err(Error::BadReply);
        }
        debug!("AUTH2 block {=u8}: ok", block);

        Ok(cs)
    }

    /// Reads one 16-byte block. Requires a prior successful authentication of its sector.
    fn read_block(&mut self, cs: &mut Crypto1, block: u8, out: &mut [u8; 16]) -> Result<(), Error> {
        let mut plain = [0u8; 4];
        plain[0] = MIFARE_READ;
        plain[1] = block;
        let crc = crc_a(&plain[..2]);
        plain[2] = crc as u8;
        plain[3] = (crc >> 8) as u8;

        let mut frame = [0u8; 4];
        let mut parity = [0u8; 4];
        for i in 0..4 {
            frame[i] = cs.byte(0) ^ plain[i];
            parity[i] = cs.parity_bit() ^ odd_parity(plain[i]);
        }

        let n = self.xfer_parity(&frame, &parity, 10)?;
        if n < 18 {
            return Err(Error::BadReply);
        }

        let mut data = [0u8; 18];
        for i in 0..18 {
            data[i] = self.rx[i] ^ cs.byte(0);
        }
        if crc_a(&data) != 0 {
            return Err(Error::Framing);
        }
        out.copy_from_slice(&data[..16]);
        Ok(())
    }
}

/// The 48-bit key as the Crypto1 LFSR wants it: key byte 0 in the top bits.
fn key_word(key: &[u8; 6]) -> u64 {
    let mut v = 0u64;
    for &b in key {
        v = (v << 8) | b as u64;
    }
    v
}

// ============================================================================
// Card handling
// ============================================================================

/// Turns the field off and on again: a reset for a card that a failed authentication left
/// waiting, and the only way back to IDLE for a card that is still selected.
async fn field_reset(rf: &mut Rf) {
    if rf.raw().field_off().await.is_err() {
        warn!("Field off failed");
    }
    // Let the card lose power before the collision avoidance measures the field again.
    Timer::after_millis(2).await;
    if let Err(e) = rf.raw().field_on().await {
        warn!("Field on failed: {:?}", defmt::Debug2Format(&e));
    }
    Timer::after_millis(5).await;
}

/// Powers the field, polls once and selects whatever card answers.
async fn poll_card(rf: &mut Rf) -> Option<Card> {
    field_reset(rf).await;
    let mut raw = rf.raw();
    let mut chip = Chip::new(raw.interface());
    // No card in the field is the normal case, not an error
    chip.select().ok()
}

/// Why a sector could not be opened.
enum Failure {
    /// The key is wrong (or the card rejected the authentication).
    Key,
    /// Nothing answered: the card was removed.
    Gone,
    /// A different card is in the field now.
    OtherCard,
    /// I2C or chip problem.
    Chip,
}

/// Authenticates with `key` and reads the four blocks of the sector starting at `block`.
async fn try_sector(
    rf: &mut Rf,
    card: &Card,
    block: u8,
    key: &[u8; 6],
) -> Result<[[u8; 16]; 4], Failure> {
    field_reset(rf).await;

    let mut blocks = [[0u8; 16]; 4];
    let mut raw = rf.raw();
    let mut chip = Chip::new(raw.interface());

    let found = match chip.select() {
        Ok(found) => found,
        Err(Error::Chip) => return Err(Failure::Chip),
        Err(_) => return Err(Failure::Gone),
    };
    if !found.same_uid(card) {
        return Err(Failure::OtherCard);
    }

    let mut cs = match chip.authenticate(block, key, card.uid_word()) {
        Ok(cs) => cs,
        Err(Error::Chip) => return Err(Failure::Chip),
        Err(_) => return Err(Failure::Key),
    };
    for (i, out) in blocks.iter_mut().enumerate() {
        match chip.read_block(&mut cs, block + i as u8, out) {
            Ok(()) => {}
            Err(Error::Chip) => return Err(Failure::Chip),
            Err(_) => return Err(Failure::Key),
        }
    }
    Ok(blocks)
}

/// Number of sectors for the card's SAK. 4K cards are dumped up to sector 15 only.
fn sector_count(sak: u8) -> Option<u8> {
    match sak {
        0x09 => Some(5),         // Mini
        0x08 | 0x18 => Some(16), // 1K, and the first 16 sectors of a 4K
        _ => None,
    }
}

/// Finds a working key for each sector and logs its four blocks.
async fn dump_card(rf: &mut Rf, card: &Card, sectors: u8) {
    let mut readable = 0u8;
    for sector in 0..sectors {
        let first_block = sector * 4;
        let mut opened = false;
        for key in KEYS.iter() {
            match try_sector(rf, card, first_block, key).await {
                Ok(blocks) => {
                    info!("Sector {=u8:02}: key A {=[u8]:02x}", sector, &key[..]);
                    for (i, data) in blocks.iter().enumerate() {
                        info!(
                            "  block {=u8:02}: {=[u8]:02x}",
                            first_block + i as u8,
                            &data[..]
                        );
                    }
                    opened = true;
                    readable += 1;
                    break;
                }
                Err(Failure::OtherCard) => {
                    warn!("Card changed, present the same card again");
                    return;
                }
                Err(Failure::Gone) => {
                    warn!("Card lost, remove and present it again");
                    return;
                }
                Err(Failure::Chip) => {
                    warn!("Chip error, check the Qwiic cable");
                    return;
                }
                Err(Failure::Key) => {
                    // Wrong key; the next attempt re-selects the card.
                }
            }
        }
        if !opened {
            info!("Sector {=u8:02}: no default key", sector);
        }
    }
    info!("Dump done: {} of {} sectors readable", readable, sectors);
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("ST25R3916 Mifare Classic Example for RP2350 (Embassy)");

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

    info!("Waiting for a Mifare Classic card... hold it against the antenna");

    let mut last_uid = [0u8; 10];
    let mut last_len = 0usize;

    loop {
        match poll_card(&mut rf).await {
            Some(card) => {
                // Handle each card once, not on every poll while it stays in the field
                if card.uid_len != last_len || card.uid[..card.uid_len] != last_uid[..last_len] {
                    last_uid = card.uid;
                    last_len = card.uid_len;
                    info!(
                        "Card: UID {=[u8]:02x}, ATQA 0x{=u8:02x}{=u8:02x}, SAK 0x{=u8:02x}",
                        &card.uid[..card.uid_len],
                        card.atqa[1],
                        card.atqa[0],
                        card.sak
                    );
                    match sector_count(card.sak) {
                        Some(sectors) => dump_card(&mut rf, &card, sectors).await,
                        None => warn!(
                            "SAK 0x{=u8:02x} is not a Mifare Classic (0x08, 0x09 or 0x18), skipping",
                            card.sak
                        ),
                    }
                }
            }
            None => last_len = 0,
        }

        Timer::after_millis(300).await;
    }
}

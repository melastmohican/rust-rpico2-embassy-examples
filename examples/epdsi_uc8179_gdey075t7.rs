//! # GDEY075T7 7.5" Monochrome E-Paper Example (`epdsi`, async)
//!
//! Async counterpart to `rust-rpico2-discovery`'s `uc8179_gdey075t7_epd` example: the same panel,
//! wiring, drawing code and driver call sequence, built against `epdsi`'s async API
//! (`default-features = false, features = ["graphics"]`) over `embassy-rp`'s async SPI and GPIO.
//! Every `epdsi` call below is `.await`ed. Drives the 7.5" 800x480 Monochrome E-Paper Display with
//! the `Uc8179Controller` from the `epdsi` library. The unit is a SeekInk `HINK-T075A04-A0`
//! module (Seeed Studio SKU 104990861), used through the `GDEY075T7` alias of the
//! `HINK_T075A04` panel type.
//!
//! **Not yet bench verified.** The register sequences are Good Display's `GDEY075T7` ESP32 sample
//! (`A32-GDEY075T7-FP4G-20241217`) replayed byte for byte, checked against the UC8179c datasheet.
//!
//! Ten screens, held briefly (`HOLD_MS`). See `Screen n of 10` in the log:
//! 1. Full refresh on the OTP waveform: header, Rust and Ferris logos, text labels.
//! 2. Fast refresh (`EPD_Init_Fast`, forced temperature): the same page with a different header.
//! 3. Base map for partial updates: full refresh, old plane as the vendor's base map writes it.
//! 4. Partial profile, whole frame, no window (the vendor's `EPD_Dis_PartAll`), with a counter band.
//! 5. to 10. Partial profile with a window over the body and band (the vendor's `EPD_Dis_Part`).
//!    The logos swap places on every step, so half the steps have Ferris on the left, and the bar
//!    grows one step each time, filling the full width on step 10 of 10.
//!
//! Then deep sleep. Comparing 4 with 5 separates the partial profile from the partial window.
//!
//! ## What to look for on the first run
//!
//! - **Orientation**: buffer `(0, 0)` is drawn top-left. If the image is mirrored or upside down,
//!   that is the panel's scan direction (PSR `UD`), not a bug in the example.
//! - **Fast screen**: it should refresh in about half the time of screen 1. Check the log's
//!   timestamps. Contrast may be lower than the OTP waveform.
//! - **Partial window**: x is rounded to banks of 8 by the chip, so the band here is full width.
//! - **SPI clock**: 4 MHz, like the working MG24 sketch. The vendor's sample runs 10 MHz.
//! - **BUSY** is active-LOW here, the opposite of the SeekInk specification's wording.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2 (RP2350)
//! - **Display:** SeekInk HINK-T075A04-A0 7.5" Monochrome (800x480), 24-pin FPC. Check which face
//!   of the flex carries the contacts against your adapter's socket first.
//! - **Adapter Board:** [Good Display DESPI-C02](https://www.good-display.com/product/516.html)
//!
//! ## Wiring Connection
//!
//! | Pico 2 Pin     | DESPI-C02 / Breakout Pin | Function               |
//! |----------------|--------------------------|------------------------|
//! | 3V3 (Pin 36)   | 3.3V / VCC               | 3.3V Power Supply      |
//! | GND (Pin 38)   | GND                      | Ground                 |
//! | GPIO11 (Pin 15)| RES / RST                | Reset                  |
//! | GPIO12 (Pin 16)| D/C                      | Data / Command Control |
//! | GPIO13 (Pin 17)| BUSY                     | Busy Status (active-LOW)|
//! | GPIO16 (Pin 21)| MISO                     | SPI MISO               |
//! | GPIO17 (Pin 22)| CS                       | Display Chip Select    |
//! | GPIO18 (Pin 24)| SCK / CLK                | SPI Clock              |
//! | GPIO19 (Pin 25)| SDI / MOSI               | SPI MOSI Data          |
//!
//! ## Run
//!
//! ```bash
//! cargo run --example epdsi_uc8179_gdey075t7
//! ```

#![no_std]
#![no_main]

// Same empty heap the other epdsi examples in this repo declare: a dependency links `alloc`, and
// nothing here ever allocates, so it is never initialised.
extern crate alloc;
use embedded_alloc::LlffHeap as Heap;

#[global_allocator]
static HEAP: Heap = Heap::empty();

use defmt::*;
use defmt_rtt as _;
use panic_probe as _;

use embassy_executor::Spawner;
use embassy_rp as hal;
use embassy_rp::bind_interrupts;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::spi::{Config, Spi};
use embassy_time::{Delay, Timer};

use embedded_graphics::geometry::{Point, Size};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_10X20;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::Text;
use embedded_hal_bus::spi::ExclusiveDevice;
use epdsi::prelude::*;
use tinybmp::Bmp;

/// Boot ROM definition block for RP2350
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    DMA_IRQ_0 => embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH0>, embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH1>;
});

/// Row stride in bytes: 800 / 8 = 100.
const STRIDE: usize = GDEY075T7::WIDTH.div_ceil(8) as usize;

/// Full frame size: 100 x 480 = 48,000 bytes.
const FRAME_BYTES: usize = STRIDE * GDEY075T7::HEIGHT as usize;

/// How long each screen is held before the next one, in milliseconds.
const HOLD_MS: u32 = 3_000;

/// Top row of the step band.
const BAND_Y: u32 = 416;

/// Height of the band in rows (y = 416..479).
const BAND_H: u32 = 64;

/// Last row of the band.
const BAND_END: u32 = BAND_Y + BAND_H - 1;

/// Byte offset one past the band's last row.
const BAND_END_BYTE: usize = (BAND_END as usize + 1) * STRIDE;

/// Top row of the body below the header. The windowed updates cover the body and the band
/// (y = 58..479), because the logos swap places on every step.
const BODY_Y: u32 = 58;

/// Byte offset of the body's first row.
const BODY_START_BYTE: usize = BODY_Y as usize * STRIDE;

/// Screens in the whole run: full, fast, base map, whole-frame partial, then six windowed updates.
/// The bar in the bottom band is divided into this many steps, so it fills on the last screen.
const STEPS: u32 = 10;

/// Left edge, width and top of the bar's track, in pixels. The track spans the panel.
const TRACK_X: i32 = 24;
const TRACK_W: u32 = GDEY075T7::WIDTH - 48;
const TRACK_Y: i32 = BAND_Y as i32 + 34;
const TRACK_H: u32 = 22;

/// Draws `bmp` magnified `k` times, setting the pixels where the BMP equals `ink`.
fn draw_scaled(
    display: &mut PageBuffer,
    bmp: &Bmp<BinaryColor>,
    origin: Point,
    k: u32,
    ink: BinaryColor,
) {
    let fill = PrimitiveStyle::with_fill(BinaryColor::On);
    for pixel in bmp.pixels() {
        if pixel.1 == ink {
            Rectangle::new(origin + pixel.0 * k as i32, Size::new(k, k))
                .into_styled(fill)
                .draw(display)
                .unwrap();
        }
    }
}

/// Draws the static chrome: border, header, both logos at 4x, Ferris first and Rust second and a text column.
fn draw_chrome(
    display: &mut PageBuffer,
    ferris_bmp: &Bmp<BinaryColor>,
    rust_bmp: &Bmp<BinaryColor>,
    title: &str,
) {
    let stroke = PrimitiveStyle::with_stroke(BinaryColor::On, 2);
    Rectangle::new(
        Point::new(0, 0),
        Size::new(GDEY075T7::WIDTH, GDEY075T7::HEIGHT),
    )
    .into_styled(stroke)
    .draw(display)
    .unwrap();

    let style = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    Text::new(title, Point::new(24, 38), style)
        .draw(display)
        .unwrap();
    Text::new("800 x 480 mono", Point::new(636, 38), style)
        .draw(display)
        .unwrap();
    Line::new(Point::new(0, 56), Point::new(799, 56))
        .into_styled(stroke)
        .draw(display)
        .unwrap();

    draw_body(display, ferris_bmp, rust_bmp, false);
}

/// Draws the body below the header: both logos at 4x and a text column. With `swap` the two
/// logos trade places, so a partial update of the body has something large to change.
fn draw_body(
    display: &mut PageBuffer,
    ferris_bmp: &Bmp<BinaryColor>,
    rust_bmp: &Bmp<BinaryColor>,
    swap: bool,
) {
    // Wipe the body first (inside the border), so the previous step's logos do not remain.
    let clear = PrimitiveStyle::with_fill(BinaryColor::Off);
    Rectangle::new(
        Point::new(4, BODY_Y as i32),
        Size::new(GDEY075T7::WIDTH - 8, BAND_Y - BODY_Y),
    )
    .into_styled(clear)
    .draw(display)
    .unwrap();

    // Same polarity handling as the other epdsi examples: the Rust BMP draws where it is `On`,
    // the Ferris BMP where it is `Off`. On `PageBuffer`, `On` is the black ink. Both are drawn
    // 4x, so the 64 px logos become 256 px and fill the middle of the panel.
    let (ferris_at, rust_at) = if swap {
        (Point::new(316, 144), Point::new(40, 100))
    } else {
        (Point::new(40, 144), Point::new(316, 100))
    };
    draw_scaled(display, ferris_bmp, ferris_at, 4, BinaryColor::Off);
    draw_scaled(display, rust_bmp, rust_at, 4, BinaryColor::On);

    let style = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    for (i, line) in ["RP2350 Pico 2", "epdsi UC8179", "HINK-T075A04", "GDEY075T7"]
        .iter()
        .enumerate()
    {
        Text::new(line, Point::new(600, 140 + 30 * i as i32), style)
            .draw(display)
            .unwrap();
    }
}

/// Draws the step band: a label, and a bar that fills the full-width track as the run reaches
/// its last step, with a tick at every step.
fn draw_band(display: &mut PageBuffer, step: u32, what: &str) {
    let clear = PrimitiveStyle::with_fill(BinaryColor::Off);
    Rectangle::new(
        Point::new(2, BAND_Y as i32),
        Size::new(GDEY075T7::WIDTH - 4, BAND_H - 2),
    )
    .into_styled(clear)
    .draw(display)
    .unwrap();

    let style = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    // Says which step of the run this is, so each screen can be told apart.
    let mut buf = [0u8; 72];
    let label = format_no_std::show(
        &mut buf,
        format_args!("step {} of {}: {}", step, STEPS, what),
    )
    .unwrap();
    Text::new(label, Point::new(TRACK_X, BAND_Y as i32 + 24), style)
        .draw(display)
        .unwrap();

    // Track outline across the whole width, then the fill inside it.
    let stroke = PrimitiveStyle::with_stroke(BinaryColor::On, 2);
    Rectangle::new(Point::new(TRACK_X, TRACK_Y), Size::new(TRACK_W, TRACK_H))
        .into_styled(stroke)
        .draw(display)
        .unwrap();
    let fill = PrimitiveStyle::with_fill(BinaryColor::On);
    let inner_w = TRACK_W - 8;
    Rectangle::new(
        Point::new(TRACK_X + 4, TRACK_Y + 4),
        Size::new(inner_w * step.min(STEPS) / STEPS, TRACK_H - 8),
    )
    .into_styled(fill)
    .draw(display)
    .unwrap();
    // A tick above the track at each step, so the position reads at a glance.
    for tick in 0..=STEPS {
        let x = TRACK_X + (TRACK_W * tick / STEPS) as i32;
        Line::new(Point::new(x, TRACK_Y - 6), Point::new(x, TRACK_Y - 1))
            .into_styled(stroke)
            .draw(display)
            .unwrap();
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("Starting GDEY075T7 7.5\" Monochrome EPD example (epdsi UC8179, async/Embassy)");

    let p = embassy_rp::init(Default::default());

    let dc = Output::new(p.PIN_12, Level::Low);
    let rst = Output::new(p.PIN_11, Level::High);
    // UC8179 BUSY is active-LOW: pull up so a missing panel reads idle.
    let busy = Input::new(p.PIN_13, Pull::Up);

    // 4 MHz, like the working MG24 sketch. The vendor's sample runs 10 MHz.
    let mut spi_config = Config::default();
    spi_config.frequency = 4_000_000;
    let spi = Spi::new(
        p.SPI0, p.PIN_18, // CLK
        p.PIN_19, // MOSI
        p.PIN_16, // MISO
        p.DMA_CH0, p.DMA_CH1, Irqs, spi_config,
    );
    let cs = Output::new(p.PIN_17, Level::High);
    let spi_device = ExclusiveDevice::new(spi, cs, Delay).unwrap();

    let epd_bus = SpiBusWrapper::new(spi_device, dc, rst, busy);
    let controller = Uc8179Controller::new(GDEY075T7::WIDTH, GDEY075T7::HEIGHT);
    let mut epd = EpdBuilder::<_, GDEY075T7>::new(controller).build(epd_bus);
    let mut delay = Delay;

    let mut buf = [0xFFu8; FRAME_BYTES];
    let mut display = PageBuffer::new(&mut buf, GDEY075T7::WIDTH, GDEY075T7::HEIGHT, 0);
    let ferris_bmp: Bmp<BinaryColor> = Bmp::from_slice(include_bytes!("ferrisbw.bmp")).unwrap();
    let rust_bmp: Bmp<BinaryColor> = Bmp::from_slice(include_bytes!("rustbw.bmp")).unwrap();
    let full = (0, 0, GDEY075T7::WIDTH - 1, GDEY075T7::HEIGHT - 1);

    info!("--- Screen 1 of 10: full refresh on the OTP waveform ---");
    epd.init(&mut delay).await.unwrap();
    draw_chrome(&mut display, &ferris_bmp, &rust_bmp, "GDEY075T7 full");
    draw_band(&mut display, 1, "full refresh");
    // Old plane white first, as the vendor's EPD_WhiteScreen_ALL does (it sends 0x00, which is
    // white on the chip in Full and Fast; epdsi inverts, so pass 0xFF), then the new plane.
    epd.set_window(full.0, full.1, full.2, full.3)
        .await
        .unwrap();
    epd.clear_frame(ColorChannel::RedYellow, 0xFF)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::BlackWhite, display.as_slice())
        .await
        .unwrap();
    epd.refresh(&mut delay).await.unwrap();
    epd.sleep(&mut delay).await.unwrap();
    info!("Full refresh done, holding briefly");
    Timer::after_millis(HOLD_MS as u64).await;

    info!("--- Screen 2 of 10: fast refresh ---");
    epd.controller_mut()
        .set_refresh_mode(Uc8179RefreshMode::Fast);
    epd.init(&mut delay).await.unwrap();
    display.clear(BinaryColor::Off).unwrap();
    draw_chrome(&mut display, &ferris_bmp, &rust_bmp, "GDEY075T7 fast");
    draw_band(&mut display, 2, "fast refresh");
    epd.set_window(full.0, full.1, full.2, full.3)
        .await
        .unwrap();
    epd.clear_frame(ColorChannel::RedYellow, 0xFF)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::BlackWhite, display.as_slice())
        .await
        .unwrap();
    epd.refresh(&mut delay).await.unwrap();
    epd.sleep(&mut delay).await.unwrap();
    info!("Fast refresh done, holding briefly");
    Timer::after_millis(HOLD_MS as u64).await;

    info!("--- Screen 3 of 10: base map for partial updates ---");
    epd.controller_mut()
        .set_refresh_mode(Uc8179RefreshMode::Full);
    epd.init(&mut delay).await.unwrap();
    display.clear(BinaryColor::Off).unwrap();
    draw_chrome(&mut display, &ferris_bmp, &rust_bmp, "GDEY075T7 partial");
    draw_band(&mut display, 3, "base map, full refresh");
    // The vendor's EPD_SetRAMValue_BaseMap sends 0xFF to the old plane, which is black on the
    // chip in Full. epdsi inverts, so pass 0x00, then the new plane is the image.
    epd.set_window(full.0, full.1, full.2, full.3)
        .await
        .unwrap();
    epd.clear_frame(ColorChannel::RedYellow, 0x00)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::BlackWhite, display.as_slice())
        .await
        .unwrap();
    epd.refresh(&mut delay).await.unwrap();
    info!("Base map done, holding briefly");
    Timer::after_millis(HOLD_MS as u64).await;

    // The partial profile uses a different init, and leaves the panel awake.
    epd.controller_mut()
        .set_refresh_mode(Uc8179RefreshMode::Partial);
    epd.init(&mut delay).await.unwrap();

    // Mirrors the vendor's `EPD_Dis_PartAll`: no window, the whole frame, new plane only.
    info!("--- Screen 4 of 10: partial profile, whole frame, no window ---");
    epd.controller_mut().clear_window();
    // Old plane first: what the panel shows now. The new plane then holds the change.
    epd.write_frame(ColorChannel::RedYellow, display.as_slice())
        .await
        .unwrap();
    // The logos swap on every step from here: even steps swapped, odd steps as drawn first.
    draw_body(&mut display, &ferris_bmp, &rust_bmp, true);
    draw_band(&mut display, 4, "whole-frame partial");
    epd.write_frame(ColorChannel::BlackWhite, display.as_slice())
        .await
        .unwrap();
    epd.refresh(&mut delay).await.unwrap();
    info!("Whole-frame partial done, holding briefly");
    Timer::after_millis(HOLD_MS as u64).await;

    // Mirrors `EPD_Dis_Part`: a window over the body and band, old data then new data.
    for count in 3..=(STEPS - 2) {
        let step = count + 2;
        info!(
            "--- Screen {} of 10: partial window y={}..{}, logos swapped: {} ---",
            step,
            BODY_Y,
            BAND_END,
            step % 2 == 0
        );
        epd.set_window(0, BODY_Y, GDEY075T7::WIDTH - 1, BAND_END)
            .await
            .unwrap();
        // Old window first: what the panel shows now, which is the previous step's body and band.
        epd.write_frame(
            ColorChannel::RedYellow,
            &display.as_slice()[BODY_START_BYTE..BAND_END_BYTE],
        )
        .await
        .unwrap();
        draw_body(&mut display, &ferris_bmp, &rust_bmp, step % 2 == 0);
        draw_band(&mut display, step, "window partial");
        epd.write_frame(
            ColorChannel::BlackWhite,
            &display.as_slice()[BODY_START_BYTE..BAND_END_BYTE],
        )
        .await
        .unwrap();
        epd.refresh(&mut delay).await.unwrap();
        epd.controller_mut().clear_window();
        info!("Windowed partial done, holding briefly");
        Timer::after_millis(HOLD_MS as u64).await;
    }

    info!("--- Deep sleep ---");
    epd.sleep(&mut delay).await.unwrap();

    info!("Display complete!");

    loop {
        Timer::after_millis(1_000).await;
    }
}

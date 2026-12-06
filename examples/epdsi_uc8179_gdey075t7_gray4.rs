//! # GDEY075T7 7.5" 4-Level Grayscale (Gray4) E-Paper Example (`epdsi`, async)
//!
//! Async twin of `rust-rpico2-discovery`'s `uc8179_gdey075t7_gray4_epd`: the same panel, wiring and
//! drawing code on `epdsi`'s async API (`default-features = false, features = ["graphics"]`) over
//! `embassy-rp`. Every `epdsi` call is `.await`ed. Companion to `epdsi_uc8179_gdey075t7` (1-bit), it
//! drives the panel's **4-level grayscale** mode, White/Light/Dark/Black, through
//! `Uc8179RefreshMode::Gray4`. The unit is a SeekInk `HINK-T075A04-A0` module used through the
//! `GDEY075T7` alias.
//!
//! **Not yet bench verified.** Good Display's `A32-GDEY075T7-FP4G-20241217` demo ships
//! `EPD_Init_4G()` and `EPD_WhiteScreen_ALL_4G()`. The init is the fast init with a forced temperature
//! of `0x5F`, which the demo's comment says selects 4 Gray. There is no LUT upload. The two planes
//! carry the 2-bit pixel code: epdsi's `BlackWhite` plane goes to the chip's old plane and
//! `RedYellow` to the new plane, both with `Gray4Polarity::ADAFRUIT_SSD1677` (white is `1`).
//!
//! ## What to look for
//!
//! - Screen 1: four swatches. Left to right they should read Black, Dark, Light, White, with the
//!   two middle ones clearly different from each other.
//! - Screen 2: concentric rounded rectangles in Light, Dark, Black and White.
//! - If the Dark and Light swatches look swapped, that is a plane-mapping finding, not a bug in
//!   the example.
//!
//! ## Hardware
//!
//! Same board, panel, adapter and wiring as `uc8179_gdey075t7_epd`:
//!
//! - **Board:** Raspberry Pi Pico 2 (RP2350)
//! - **Display:** SeekInk HINK-T075A04-A0 7.5" (800x480), 24-pin FPC
//! - **Adapter Board:** [Good Display DESPI-C02](https://www.good-display.com/product/516.html)
//!
//! | Pico 2 Pin    | DESPI-C02 / Breakout Pin | Function              |
//! |---------------|--------------------------|-----------------------|
//! | 3V3 (Pin 36)  | 3.3V / VCC               | 3.3V Power Supply     |
//! | GND (Pin 38)  | GND                      | Ground                |
//! | GPIO11 (Pin 15)| RES / RST               | Reset                 |
//! | GPIO12 (Pin 16)| D/C                     | Data / Command Control|
//! | GPIO13 (Pin 17)| BUSY                    | Busy Status (active-LOW)|
//! | GPIO16 (Pin 21)| MISO                    | SPI MISO              |
//! | GPIO17 (Pin 22)| CS                      | Display Chip Select   |
//! | GPIO18 (Pin 24)| SCK / CLK               | SPI Clock             |
//! | GPIO19 (Pin 25)| SDI / MOSI              | SPI MOSI Data         |
//!
//! ## Run
//!
//! ```bash
//! cargo run --example epdsi_uc8179_gdey075t7_gray4
//! ```

#![no_std]
#![no_main]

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
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle, RoundedRectangle};
use embedded_graphics::text::Text;
use embedded_hal_bus::spi::ExclusiveDevice;
use epdsi::prelude::*;

/// Boot ROM definition block for RP2350
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    DMA_IRQ_0 => embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH0>, embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH1>;
});

/// Frame buffer size per bit-plane: 100 bytes per row x 480 rows = 48,000 bytes.
const FRAME_BYTES: usize = GDEY075T7::WIDTH.div_ceil(8) as usize * GDEY075T7::HEIGHT as usize;

const VIEW_W: u32 = GDEY075T7::WIDTH;
const VIEW_H: u32 = GDEY075T7::HEIGHT;

/// Both planes have white as `1`, the same as the SSD1683 Gray4 examples.
const POLARITY: Gray4Polarity = Gray4Polarity::ADAFRUIT_SSD1677;

/// Screen 1: a title block and four swatches, one per gray level.
fn draw_banner(page: &mut GrayBufferPair) {
    let title = MonoTextStyle::new(&FONT_10X20, Gray4Color::Black);
    let dark = MonoTextStyle::new(&FONT_10X20, Gray4Color::Dark);
    let light = MonoTextStyle::new(&FONT_10X20, Gray4Color::Light);
    let on_dark = MonoTextStyle::new(&FONT_10X20, Gray4Color::White);
    let on_light = MonoTextStyle::new(&FONT_10X20, Gray4Color::Black);

    Text::new("UC8179 Gray4", Point::new(24, 40), title)
        .draw(page)
        .unwrap();
    Text::new("GDEY075T7 800x480", Point::new(24, 72), dark)
        .draw(page)
        .unwrap();
    Text::new("epdsi Gray4 demo", Point::new(24, 104), light)
        .draw(page)
        .unwrap();

    const BAR_Y: i32 = 140;
    const BAR_H: u32 = 300;
    const BAR_W: u32 = VIEW_W / 4;

    let bands = [
        (0u32, Gray4Color::Black, "Black", on_dark),
        (1u32, Gray4Color::Dark, "Dark", on_dark),
        (2u32, Gray4Color::Light, "Light", on_light),
        (3u32, Gray4Color::White, "White", on_light),
    ];
    for (index, fill, label, label_style) in bands {
        let x = (index * BAR_W) as i32;
        Rectangle::new(Point::new(x, BAR_Y), Size::new(BAR_W, BAR_H))
            .into_styled(PrimitiveStyle::with_fill(fill))
            .draw(page)
            .unwrap();
        Text::new(label, Point::new(x + 16, BAR_Y + 150), label_style)
            .draw(page)
            .unwrap();
    }
    // Outline the White swatch so it reads against the white background.
    Rectangle::new(Point::new(3 * BAR_W as i32, BAR_Y), Size::new(BAR_W, BAR_H))
        .into_styled(PrimitiveStyle::with_stroke(Gray4Color::Black, 2))
        .draw(page)
        .unwrap();
}

/// Screen 2: concentric rounded rectangles through all four levels.
fn draw_geometric(page: &mut GrayBufferPair) {
    let stroke = PrimitiveStyle::with_stroke(Gray4Color::Black, 2);
    Rectangle::new(Point::new(0, 0), Size::new(VIEW_W, VIEW_H))
        .into_styled(stroke)
        .draw(page)
        .unwrap();

    let rings: [(u32, u32, Gray4Color); 4] = [
        (24, 32, Gray4Color::Light),
        (72, 24, Gray4Color::Dark),
        (120, 24, Gray4Color::Black),
        (168, 16, Gray4Color::White),
    ];
    for (pad, radius, fill) in rings {
        let rect = Rectangle::new(
            Point::new(pad as i32, pad as i32),
            Size::new(VIEW_W - 2 * pad, VIEW_H - 2 * pad),
        );
        RoundedRectangle::with_equal_corners(rect, Size::new(radius, radius))
            .into_styled(PrimitiveStyle::with_fill(fill))
            .draw(page)
            .unwrap();
    }

    let label = "4-Level Gray";
    let style = MonoTextStyle::new(&FONT_10X20, Gray4Color::Black);
    let width = label.len() as i32 * 10;
    Text::new(
        label,
        Point::new((VIEW_W as i32 - width) / 2, VIEW_H as i32 / 2),
        style,
    )
    .draw(page)
    .unwrap();
}

/// Writes the two planes, A (`BlackWhite`) then B (`RedYellow`).
async fn write_planes<BUS, C, P>(epd: &mut EpdDriver<BUS, C, P>, plane_a: &[u8], plane_b: &[u8])
where
    C: EpdController<BUS>,
    C::Error: core::fmt::Debug,
    P: EpdPanel,
{
    epd.set_window(0, 0, GDEY075T7::WIDTH - 1, GDEY075T7::HEIGHT - 1)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::BlackWhite, plane_a)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::RedYellow, plane_b)
        .await
        .unwrap();
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!(
        "Starting GDEY075T7 7.5\" 4-Level Grayscale (Gray4) EPD example (epdsi UC8179, async/Embassy)"
    );

    let p = embassy_rp::init(Default::default());

    let dc = Output::new(p.PIN_12, Level::Low);
    let rst = Output::new(p.PIN_11, Level::High);
    // UC8179 BUSY is active-LOW: pull up so a missing panel reads idle.
    let busy = Input::new(p.PIN_13, Pull::Up);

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

    // Gray4 is the chip's built-in waveform, so there is no LUT bundle to pass.
    let epd_bus = SpiBusWrapper::new(spi_device, dc, rst, busy);
    let controller = Uc8179Controller::new(GDEY075T7::WIDTH, GDEY075T7::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Gray4);
    let mut epd = EpdBuilder::<_, GDEY075T7>::new(controller).build(epd_bus);
    let mut delay = Delay;

    info!("Initializing UC8179 epdsi EPD driver (Gray4, async)...");
    epd.init(&mut delay).await.unwrap();

    // Two 48,000-byte bit-plane buffers, held as plain stack arrays.
    let mut plane_a_buf = [0u8; FRAME_BYTES];
    let mut plane_b_buf = [0u8; FRAME_BYTES];

    info!("--- Screen 1: Banner & 4-Level Swatch ---");
    {
        let mut page = GrayBufferPair::new(
            &mut plane_a_buf,
            &mut plane_b_buf,
            GDEY075T7::WIDTH,
            GDEY075T7::HEIGHT,
            0,
            POLARITY,
        );
        page.clear();
        draw_banner(&mut page);

        info!("Gray4 refresh (expect about 4 s)...");
        write_planes(
            &mut epd,
            page.plane_a().as_slice(),
            page.plane_b().as_slice(),
        )
        .await;
        epd.refresh(&mut delay).await.unwrap();
    }

    Timer::after_millis(8000).await;

    info!("--- Screen 2: Concentric Geometric Grayscale Test Pattern ---");
    {
        let mut page = GrayBufferPair::new(
            &mut plane_a_buf,
            &mut plane_b_buf,
            GDEY075T7::WIDTH,
            GDEY075T7::HEIGHT,
            0,
            POLARITY,
        );
        page.clear();
        draw_geometric(&mut page);

        info!("Gray4 refresh (expect about 4 s)...");
        write_planes(
            &mut epd,
            page.plane_a().as_slice(),
            page.plane_b().as_slice(),
        )
        .await;
        epd.refresh(&mut delay).await.unwrap();
    }

    // Deep sleep. init() must be called again before any further frame.
    epd.sleep(&mut delay).await.unwrap();
    info!("Display complete, controller asleep.");

    loop {
        Timer::after_secs(3600).await;
    }
}

// Metadata for picotool
#[unsafe(link_section = ".bi_entries")]
#[used]
pub static PICOTOOL_ENTRIES: [hal::binary_info::EntryAddr; 4] = [
    hal::binary_info::rp_program_name!(c"epdsi_uc8179_gdey075t7_gray4"),
    hal::binary_info::rp_program_description!(
        c"epdsi async UC8179/GDEY075T7 Gray4 example for RP2350"
    ),
    hal::binary_info::rp_cargo_version!(),
    hal::binary_info::rp_program_build_attribute!(),
];

//! # GDEY0213B74 refresh-mode benchmark (`epdsi`, async / Embassy)
//!
//! Times `Full`, `FastFull` and `Partial` on a Good Display GDEY0213B74 (SSD1680Z8). Each mode
//! first gets a clean white `Full` refresh (untimed), then four timed updates that alternate two
//! half-black/half-white frames, so ghosting from the previous frame is easy to see on video.
//! Timings are the `epd.refresh()` call only: it returns after BUSY goes low.
//!
//! The previous-image RAM (`0x26`) is reseeded with the frame just shown after every update, so
//! `Partial` diffs against what is on the glass. Wiring: same as `epdsi_ssd1680_gdey0213b74`.
//!
//! ```bash
//! cargo run --example epdsi_ssd1680_gdey0213b74_refresh_bench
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
use embassy_time::{Delay, Instant, Timer};

use embedded_hal_bus::spi::ExclusiveDevice;
use epdsi::prelude::*;

/// Boot ROM definition block for RP2350
#[unsafe(link_section = ".start_block")]
#[used]
pub static IMAGE_DEF: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

bind_interrupts!(struct Irqs {
    DMA_IRQ_0 => embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH0>, embassy_rp::dma::InterruptHandler<embassy_rp::peripherals::DMA_CH1>;
});

/// 16 bytes per row (122 px rounded up) x 250 rows.
const FRAME_BYTES: usize = (GDEY0213B74::WIDTH.div_ceil(8) as usize) * GDEY0213B74::HEIGHT as usize;

/// Frame A: top half black, bottom half white. Frame B is its inverse.
fn fill(buf: &mut [u8; FRAME_BYTES], top_black: bool) {
    let (top, bottom) = if top_black {
        (0x00, 0xFF)
    } else {
        (0xFF, 0x00)
    };
    let half = FRAME_BYTES / 2;
    buf[..half].fill(top);
    buf[half..].fill(bottom);
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("GDEY0213B74 refresh bench (epdsi SSD1680, async/Embassy)");

    let p = embassy_rp::init(Default::default());

    let dc = Output::new(p.PIN_12, Level::Low);
    let rst = Output::new(p.PIN_11, Level::High);
    let busy = Input::new(p.PIN_13, Pull::Down);

    let mut spi_config = Config::default();
    spi_config.frequency = 16_000_000;
    let spi = Spi::new(
        p.SPI0, p.PIN_18, p.PIN_19, p.PIN_16, p.DMA_CH0, p.DMA_CH1, Irqs, spi_config,
    );
    let cs = Output::new(p.PIN_17, Level::High);
    let spi_device = ExclusiveDevice::new(spi, cs, Delay).unwrap();

    let epd_bus = SpiBusWrapper::new(spi_device, dc, rst, busy);
    let controller = Ssd1680Controller::for_panel::<GDEY0213B74>();
    let mut epd = EpdBuilder::<_, GDEY0213B74>::new(controller).build(epd_bus);
    let mut delay = Delay;

    epd.init(&mut delay).await.unwrap();

    let mut frame = [0xFFu8; FRAME_BYTES];
    let white = [0xFFu8; FRAME_BYTES];
    let full_window = (GDEY0213B74::WIDTH - 1, GDEY0213B74::HEIGHT - 1);

    for (name, mode) in [
        ("Full", Ssd168xRefreshMode::Full),
        ("FastFull", Ssd168xRefreshMode::FastFull),
        ("Partial", Ssd168xRefreshMode::Partial),
    ] {
        // Clean slate: untimed full refresh to white, both RAM planes white.
        epd.controller_mut()
            .set_refresh_mode(Ssd168xRefreshMode::Full);
        epd.set_window(0, 0, full_window.0, full_window.1)
            .await
            .unwrap();
        epd.set_cursor(0, 0).await.unwrap();
        epd.write_frame(ColorChannel::BlackWhite, &white)
            .await
            .unwrap();
        epd.set_window(0, 0, full_window.0, full_window.1)
            .await
            .unwrap();
        epd.set_cursor(0, 0).await.unwrap();
        epd.write_frame(ColorChannel::RedYellow, &white)
            .await
            .unwrap();
        epd.refresh(&mut delay).await.unwrap();
        Timer::after_millis(3000).await;

        info!("=== mode {} ===", name);
        epd.controller_mut().set_refresh_mode(mode);

        for n in 1..=4u32 {
            fill(&mut frame, n % 2 == 1);
            epd.set_window(0, 0, full_window.0, full_window.1)
                .await
                .unwrap();
            epd.set_cursor(0, 0).await.unwrap();
            epd.write_frame(ColorChannel::BlackWhite, &frame)
                .await
                .unwrap();

            let t0 = Instant::now();
            epd.refresh(&mut delay).await.unwrap();
            let ms = t0.elapsed().as_millis();
            info!("{} update #{}: {} ms", name, n, ms);

            // Seed the previous-image RAM with what is now on the panel.
            epd.set_window(0, 0, full_window.0, full_window.1)
                .await
                .unwrap();
            epd.set_cursor(0, 0).await.unwrap();
            epd.write_frame(ColorChannel::RedYellow, &frame)
                .await
                .unwrap();
            Timer::after_millis(3000).await;
        }
    }

    info!("Bench complete.");
    loop {
        Timer::after_secs(3600).await;
    }
}

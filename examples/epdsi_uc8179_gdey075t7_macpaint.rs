//! # GDEY075T7 7.5" Monochrome E-Paper MacPaint Demo (`epdsi`, async)
//!
//! Async twin of `rust-rpico2-discovery`'s `uc8179_gdey075t7_macpaint`, built on `epdsi`'s async API
//! over `embassy-rp`. Port of upiir's ePaper partial update "hello" handwriting animation
//! (<https://github.com/upiir/seeed_eink_partial_update>) for the 7.5" 800x480 monochrome panel,
//! ported from `ssd1677_gdeq0426t82_macpaint`. The unit is a SeekInk `HINK-T075A04-A0` module used
//! through the `GDEY075T7` alias, driven by `Uc8179Controller`.
//!
//! **Not yet bench verified.**
//!
//! Demonstrates:
//! 1. A full refresh showing the 640x480 MacPaint canvas centered at x=80, with the old plane
//!    written as the vendor's base map does.
//! 2. A switch to `Uc8179RefreshMode::Partial`, then the 361-point "hello" handwriting path drawn
//!    with windowed partial updates around each brush stamp.
//!
//! ## Speed
//!
//! The SSD1677 version updates in about 20 to 30 ms per point. A UC8179 partial refresh runs a full
//! waveform (Good Display quotes about 0.3 s), whatever the window size, so each update here takes
//! far longer. `POINTS_PER_UPDATE` groups consecutive points into one window and one refresh to
//! keep the animation moving. The log reports the measured time per update.
//!
//! The 800x480 landscape panel is driven in its native orientation, because the canvas is landscape.
//!
//! ## Hardware
//!
//! - **Board:** Raspberry Pi Pico 2 (RP2350)
//! - **Display:** SeekInk HINK-T075A04-A0 7.5" Monochrome (800x480), 24-pin FPC
//! - **Adapter Board:** [Good Display DESPI-C02](https://www.good-display.com/product/516.html)
//!
//! ## Wiring Connection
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
//! cargo run --release --example epdsi_uc8179_gdey075t7_macpaint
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

use embedded_graphics::geometry::Point;
use embedded_graphics::image::Image;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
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

/// Screen dimensions
const EPD_WIDTH: u32 = GDEY075T7::WIDTH; // 800
const EPD_HEIGHT: u32 = GDEY075T7::HEIGHT; // 480

const EPD_BYTES_PER_ROW: usize = (EPD_WIDTH / 8) as usize; // 100 bytes
const FRAME_BYTES: usize = EPD_BYTES_PER_ROW * EPD_HEIGHT as usize; // 48,000 bytes

const BRUSH_RADIUS: i16 = 4;

/// Consecutive brush points drawn per window and per refresh. The SSD1677 demo uses 1, but a UC8179
/// partial refresh takes about 850 ms, so 1 would need about 5 minutes. 5 takes about a minute.
const POINTS_PER_UPDATE: usize = 5;

/// Largest window the scratch buffers hold, in bytes.
const SUB_CAP: usize = 1024;

/// 361 coordinate pairs for the "hello" cursive handwriting path.
#[rustfmt::skip]
const POSITIONS: [(i16, i16); 361] = [
    (263, 288), (267, 285), (272, 284), (274, 281), (278, 278), (281, 275), (285, 273), (289, 270),
    (292, 267), (294, 265), (299, 262), (301, 259), (304, 257), (308, 253), (311, 250), (313, 247),
    (316, 244), (319, 240), (321, 238), (324, 234), (327, 231), (330, 227), (332, 223), (334, 220),
    (335, 216), (336, 212), (338, 208), (339, 203), (339, 199), (338, 194), (336, 190), (335, 186),
    (332, 184), (328, 181), (324, 181), (320, 184), (317, 186), (316, 190), (315, 194), (313, 199),
    (313, 203), (312, 208), (311, 212), (311, 216), (311, 220), (309, 224), (309, 228), (308, 232),
    (308, 238), (308, 242), (307, 246), (307, 250), (305, 254), (305, 258), (305, 262), (304, 267),
    (304, 271), (303, 275), (303, 280), (301, 284), (300, 288), (300, 292), (300, 289), (301, 285),
    (301, 281), (303, 275), (304, 271), (304, 267), (305, 263), (307, 259), (308, 255), (309, 251),
    (312, 247), (315, 244), (317, 242), (321, 240), (326, 240), (331, 240), (335, 240), (338, 243),
    (342, 246), (343, 250), (344, 254), (344, 258), (344, 262), (343, 266), (343, 271), (343, 275),
    (343, 280), (343, 284), (344, 288), (348, 290), (353, 292), (357, 292), (361, 292), (365, 290),
    (369, 289), (373, 288), (377, 286), (381, 285), (385, 284), (389, 281), (392, 278), (396, 275),
    (398, 273), (401, 270), (404, 267), (407, 263), (408, 259), (409, 255), (409, 251), (408, 247),
    (407, 243), (404, 239), (401, 236), (397, 236), (392, 236), (389, 238), (385, 242), (382, 244),
    (381, 248), (378, 253), (378, 257), (377, 261), (377, 265), (377, 269), (378, 273), (381, 277),
    (382, 281), (386, 284), (389, 286), (393, 289), (397, 290), (401, 292), (405, 292), (409, 292),
    (413, 292), (417, 292), (421, 290), (425, 288), (429, 286), (434, 284), (436, 281), (439, 278),
    (443, 275), (446, 271), (448, 269), (451, 265), (454, 262), (455, 258), (458, 254), (461, 251),
    (462, 247), (465, 243), (466, 239), (467, 235), (470, 231), (471, 227), (473, 223), (474, 219),
    (475, 215), (475, 211), (477, 207), (477, 203), (477, 199), (477, 194), (477, 189), (475, 186),
    (473, 182), (469, 181), (465, 182), (461, 185), (458, 188), (455, 192), (452, 196), (451, 199),
    (450, 203), (448, 207), (447, 212), (447, 216), (446, 220), (446, 224), (444, 228), (444, 232),
    (444, 236), (444, 242), (444, 246), (444, 250), (444, 254), (444, 258), (444, 262), (444, 267),
    (446, 271), (446, 275), (447, 280), (450, 284), (452, 286), (455, 289), (459, 292), (463, 293),
    (467, 293), (471, 293), (475, 292), (479, 290), (483, 288), (488, 286), (490, 284), (494, 281),
    (497, 277), (500, 274), (502, 270), (505, 267), (508, 263), (509, 261), (512, 257), (515, 253),
    (516, 248), (519, 246), (520, 242), (523, 238), (524, 234), (525, 230), (527, 226), (528, 221),
    (529, 217), (531, 213), (532, 209), (532, 205), (533, 201), (533, 197), (533, 192), (532, 188),
    (529, 185), (525, 184), (521, 184), (519, 186), (516, 190), (513, 193), (510, 197), (509, 201),
    (508, 205), (505, 209), (504, 213), (504, 217), (502, 221), (501, 226), (501, 230), (500, 234),
    (500, 239), (500, 243), (500, 247), (500, 251), (500, 255), (501, 259), (501, 265), (502, 269),
    (504, 273), (505, 277), (506, 281), (509, 284), (512, 288), (515, 290), (519, 292), (523, 292),
    (528, 292), (532, 292), (536, 289), (539, 288), (543, 285), (546, 281), (548, 278), (551, 274),
    (552, 270), (554, 267), (556, 263), (558, 259), (559, 255), (560, 251), (563, 247), (566, 244),
    (570, 242), (573, 239), (577, 238), (581, 239), (585, 240), (589, 242), (593, 244), (596, 248),
    (597, 253), (598, 257), (600, 261), (600, 265), (600, 269), (598, 273), (598, 277), (596, 281),
    (594, 285), (591, 288), (587, 290), (583, 293), (579, 293), (575, 293), (571, 293), (567, 290),
    (564, 288), (562, 284), (560, 281), (559, 277), (558, 271), (558, 267), (558, 263), (559, 259),
    (560, 255), (562, 251), (564, 247), (567, 244), (570, 242), (574, 239), (578, 238), (582, 238),
    (586, 239), (591, 240), (596, 240), (600, 242), (604, 242), (608, 242), (612, 242), (616, 239),
    (620, 238), (623, 235), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232),
    (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232),
    (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232),
    (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232), (627, 232),
    (627, 232),
];

/// Draws a filled circular brush stamp (black pixels = 0) into the frame buffer.
fn draw_brush(buf: &mut [u8; FRAME_BYTES], x0: i16, y0: i16, radius: i16) {
    let r2 = radius * radius;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                let px = x0 + dx;
                let py = y0 + dy;
                if px >= 0 && px < EPD_WIDTH as i16 && py >= 0 && py < EPD_HEIGHT as i16 {
                    let byte_idx = (py as usize) * EPD_BYTES_PER_ROW + (px as usize / 8);
                    let bit_mask = 0x80 >> (px % 8);
                    buf[byte_idx] &= !bit_mask;
                }
            }
        }
    }
}

/// Window bounds, byte aligned in x, around the brush stamps of `points`.
fn bounds(points: &[(i16, i16)]) -> (u32, u32, u32, u32) {
    let mut min_x = i16::MAX;
    let mut max_x = i16::MIN;
    let mut min_y = i16::MAX;
    let mut max_y = i16::MIN;
    for &(x, y) in points {
        min_x = min_x.min(x - BRUSH_RADIUS);
        max_x = max_x.max(x + BRUSH_RADIUS);
        min_y = min_y.min(y - BRUSH_RADIUS);
        max_y = max_y.max(y + BRUSH_RADIUS);
    }
    let x0 = min_x.max(0) as u32 & !7;
    let x1 = (max_x.min((EPD_WIDTH - 1) as i16) as u32) | 7;
    let y0 = min_y.max(0) as u32;
    let y1 = max_y.min((EPD_HEIGHT - 1) as i16) as u32;
    (x0, y0, x1, y1)
}

/// Copies the window `(x0, y0, x1, y1)` of `frame` into `out`, row by row. Returns the byte count.
fn copy_window(
    frame: &[u8; FRAME_BYTES],
    b: (u32, u32, u32, u32),
    out: &mut [u8; SUB_CAP],
) -> usize {
    let bytes_per_row = ((b.2 - b.0 + 1) / 8) as usize;
    let rows = (b.3 - b.1 + 1) as usize;
    let total = bytes_per_row * rows;
    core::assert!(total <= SUB_CAP, "window larger than SUB_CAP");
    for r in 0..rows {
        let src = (b.1 as usize + r) * EPD_BYTES_PER_ROW + (b.0 / 8) as usize;
        out[r * bytes_per_row..(r + 1) * bytes_per_row]
            .copy_from_slice(&frame[src..src + bytes_per_row]);
    }
    total
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    info!("Starting GDEY075T7 7.5\" MacPaint partial refresh demo (epdsi UC8179, async/Embassy)");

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

    let epd_bus = SpiBusWrapper::new(spi_device, dc, rst, busy);
    let controller = Uc8179Controller::new(GDEY075T7::WIDTH, GDEY075T7::HEIGHT);
    let mut epd = EpdBuilder::<_, GDEY075T7>::new(controller).build(epd_bus);
    let mut delay = Delay;

    let macpaint_bmp: Bmp<BinaryColor> =
        Bmp::from_slice(include_bytes!("macos_paint_640x480.bmp")).unwrap();

    let mut bw_buf = [0xFFu8; FRAME_BYTES];
    {
        let mut display = PageBuffer::new(&mut bw_buf, EPD_WIDTH, EPD_HEIGHT, 0);
        display.clear_byte(0xFF);
        // Draw centered 640x480 MacPaint BMP at x=80
        Image::new(&macpaint_bmp, Point::new(80, 0))
            .draw(&mut display)
            .unwrap();
    }

    info!("Sending initial full refresh to UC8179...");
    epd.init(&mut delay).await.unwrap();
    // The vendor's base map writes 0xFF to the old plane, which is black on the chip in Full.
    // epdsi inverts, so pass 0x00. The new plane is the canvas.
    epd.set_window(0, 0, EPD_WIDTH - 1, EPD_HEIGHT - 1)
        .await
        .unwrap();
    epd.clear_frame(ColorChannel::RedYellow, 0x00)
        .await
        .unwrap();
    epd.write_frame(ColorChannel::BlackWhite, &bw_buf)
        .await
        .unwrap();
    epd.refresh(&mut delay).await.unwrap();

    // The partial profile uses a different init.
    epd.controller_mut()
        .set_refresh_mode(Uc8179RefreshMode::Partial);
    epd.init(&mut delay).await.unwrap();
    info!("Full refresh complete. Ready for partial updates.");
    Timer::after_millis(1000).await;

    let mut old_sub = [0xFFu8; SUB_CAP];
    let mut new_sub = [0xFFu8; SUB_CAP];
    let mut updates = 0u32;
    let mut total_us = 0u64;

    for chunk in POSITIONS.chunks(POINTS_PER_UPDATE) {
        let b = bounds(chunk);
        // Old plane: the window as the panel shows it now, before the brush is drawn.
        let old_len = copy_window(&bw_buf, b, &mut old_sub);
        for &(x0, y0) in chunk {
            draw_brush(&mut bw_buf, x0, y0, BRUSH_RADIUS);
        }
        let new_len = copy_window(&bw_buf, b, &mut new_sub);

        let t0 = embassy_time::Instant::now();
        epd.set_window(b.0, b.1, b.2, b.3).await.unwrap();
        epd.write_frame(ColorChannel::RedYellow, &old_sub[..old_len])
            .await
            .unwrap();
        epd.write_frame(ColorChannel::BlackWhite, &new_sub[..new_len])
            .await
            .unwrap();
        epd.refresh(&mut delay).await.unwrap();
        epd.controller_mut().clear_window();
        total_us += t0.elapsed().as_micros();
        updates += 1;

        if updates.is_multiple_of(25) {
            info!(
                "Drawing progress: {} updates, {} ms per update on average",
                updates,
                (total_us / updates as u64) / 1000
            );
        }
    }

    info!(
        "Handwriting animation finished: {} updates, {} ms per update on average",
        updates,
        (total_us / updates.max(1) as u64) / 1000
    );
    epd.sleep(&mut delay).await.unwrap();
    info!("Display complete!");

    loop {
        Timer::after_millis(1000).await;
    }
}

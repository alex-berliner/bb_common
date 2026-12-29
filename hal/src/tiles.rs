//! Sends only what changed of a 256-colour frame: hashes it in 16x16 tiles and writes the
//! spans whose hash moved, turning palette indices into the panel's colours on the way.

extern crate alloc;

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::lcd::{now_us, Lcd, HEIGHT, WIDTH};

/// Microseconds spent hashing and expanding since they were last read (`swap(0)`).
pub static HASH_US: AtomicU32 = AtomicU32::new(0);
pub static EXPAND_US: AtomicU32 = AtomicU32::new(0);

pub const TILE: usize = 16;
const TILES_X: usize = WIDTH as usize / TILE; // 20
const TILES_Y: usize = HEIGHT as usize / TILE; // 30
const N_TILES: usize = TILES_X * TILES_Y;

/// A full-width band of palette indices, one byte a pixel.
pub struct Indexed<'a> {
    pub pixels: &'a [u8],
    /// RGB565, at most 256.
    pub palette: &'a [u16],
    /// Change it whenever an existing palette entry changes: it repaints everything.
    pub palette_gen: u32,
    /// The band's first row and its height, both multiples of [`TILE`].
    pub y0: usize,
    pub rows: usize,
}

pub struct Tiles {
    hashes: alloc::boxed::Box<[u32; N_TILES]>,
    bounce: alloc::vec::Vec<u8>,
}

impl Tiles {
    /// The first frame is all new, so it paints the whole screen.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self { hashes: alloc::boxed::Box::new([0; N_TILES]), bounce: alloc::vec![0; WIDTH as usize * TILE * 2] }
    }

    /// Send what changed since the last call. `touched(x, y)` may say that the tile at that
    /// pixel was not drawn to, which saves hashing it; `|_, _| true` is always right.
    pub async fn present(&mut self, lcd: &mut Lcd, frame: Indexed<'_>, touched: impl Fn(usize, usize) -> bool) {
        let Indexed { pixels: idx, palette: pal, palette_gen: gen, y0, rows } = frame;
        let (ty0, ty1) = (y0 / TILE, (y0 + rows) / TILE);
        let w = WIDTH as usize;

        let t = now_us();
        let mut dirty = [false; N_TILES];
        let mut n_dirty = 0usize;
        for ty in ty0..ty1 {
            for tx in 0..TILES_X {
                if !touched(tx * TILE, ty * TILE) {
                    continue; // its hash still stands
                }
                let h = tile_hash(idx, ((ty - ty0) * TILE) * w + tx * TILE, gen);
                let i = ty * TILES_X + tx;
                if h != self.hashes[i] {
                    self.hashes[i] = h;
                    dirty[i] = true;
                    n_dirty += 1;
                }
            }
        }
        HASH_US.fetch_add(now_us().wrapping_sub(t), Relaxed);
        if n_dirty == 0 {
            return;
        }
        // The palette in wire (big-endian) order, all 256 so a u8 index needs no check.
        let mut wire = [0u16; 256];
        for (w, c) in wire.iter_mut().zip(pal) {
            *w = c.to_be();
        }
        let expand = |src: &[u8], dst: &mut [u8]| {
            let t = now_us();
            expand(&wire, src, dst);
            EXPAND_US.fetch_add(now_us().wrapping_sub(t), Relaxed);
        };
        // Past ~60% of the window dirty, one burst beats many windows.
        if n_dirty * 10 > (ty1 - ty0) * TILES_X * 6 {
            lcd.window(0, y0 as u16, WIDTH, rows as u16).await;
            for chunk in idx.chunks(TILE * w) {
                let n = chunk.len() * 2;
                expand(chunk, &mut self.bounce[..n]);
                lcd.dma_bytes(&self.bounce[..n]).await;
            }
            return;
        }
        for ty in ty0..ty1 {
            let mut tx = 0;
            while tx < TILES_X {
                if !dirty[ty * TILES_X + tx] {
                    tx += 1;
                    continue;
                }
                let start = tx;
                while tx < TILES_X && dirty[ty * TILES_X + tx] {
                    tx += 1;
                }
                let x0 = start * TILE;
                let sw = (tx - start) * TILE;
                lcd.window(x0 as u16, (ty * TILE) as u16, sw as u16, TILE as u16).await;
                let bytes = sw * 2;
                for row in 0..TILE {
                    let src = ((ty - ty0) * TILE + row) * w + x0;
                    expand(&idx[src..src + sw], &mut self.bounce[row * bytes..(row + 1) * bytes]);
                }
                lcd.dma_bytes(&self.bounce[..TILE * bytes]).await;
            }
        }
    }
}

/// Hash of the 16x16 tile whose first pixel is `idx[at]`, four pixels a step.
fn tile_hash(idx: &[u8], at: usize, gen: u32) -> u32 {
    let mut h = 2166136261 ^ gen;
    for row in idx[at..].chunks(WIDTH as usize).take(TILE) {
        for w in row[..TILE].chunks_exact(4) {
            let w = u32::from_ne_bytes([w[0], w[1], w[2], w[3]]);
            // The rotate carries high bits back down; a product alone only moves them up.
            h = (h.rotate_left(5) ^ w).wrapping_mul(0x9E37_79B1);
        }
    }
    h
}

/// Palette indices to wire bytes, four pixels a step.
fn expand(wire: &[u16; 256], src: &[u8], dst: &mut [u8]) {
    for (d, s) in dst.chunks_exact_mut(8).zip(src.chunks_exact(4)) {
        let lo = wire[s[0] as usize] as u32 | (wire[s[1] as usize] as u32) << 16;
        let hi = wire[s[2] as usize] as u32 | (wire[s[3] as usize] as u32) << 16;
        d[..4].copy_from_slice(&lo.to_ne_bytes());
        d[4..].copy_from_slice(&hi.to_ne_bytes());
    }
}

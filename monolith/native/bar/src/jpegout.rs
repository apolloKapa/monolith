//! A picture written as a JPEG (baseline, full colour): photographs and soft gradients at a tenth
//! of a PNG's size. Rows are asked for eight at a time, so a big one needs no room for all of it.

use std::io::{self, Write};

const ZIG: [usize; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];
const LUM: [u16; 64] = [16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99];
const CHR: [u16; 64] = [17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99];
// how many codes there are of each length, then what they stand for (the standard's own tables)
const DC: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DCV: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// AC codes made for any picture: a flat table (every run and size), eight bits for the common
/// ones. (The standard's own is 162 numbers typed by hand; this is made, and as good within a few
/// in a hundred on soft pictures)
fn ac() -> ([u8; 16], Vec<u8>) {
    // (from the most common: the end of a block, short runs of small numbers)
    let mut all: Vec<(u32, u8)> = vec![(1, 0x00), (400, 0xf0)];
    for run in 0..16u32 { for size in 1..11u32 { all.push((2 + run * size * 3 + size * size + run * 2, (run << 4 | size) as u8)); } }
    all.sort();
    // (how many of each length: the standard's)
    let counts = [0u8, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125];
    debug_assert!(counts.iter().map(|c| *c as usize).sum::<usize>() == all.len());
    (counts, all.into_iter().map(|a| a.1).collect())
}
fn codes(counts: &[u8; 16], vals: &[u8]) -> Vec<(u16, u8)> {
    let mut t = vec![(0u16, 0u8); 256];
    let (mut code, mut k) = (0u32, 0);
    for (n, c) in counts.iter().enumerate() { for _ in 0..*c { t[vals[k] as usize] = (code as u16, n as u8 + 1); code += 1; k += 1; } code <<= 1; }
    t
}
struct Bits<W: Write> { w: W, acc: u64, n: u32 }
impl<W: Write> Bits<W> {
    fn put(&mut self, v: u32, n: u32) -> io::Result<()> {
        self.acc = self.acc << n | (v & ((1u32 << n) - 1)) as u64; self.n += n;
        while self.n >= 8 { let b = (self.acc >> (self.n - 8)) as u8; self.w.write_all(if b == 0xff { &[0xff, 0] } else { std::slice::from_ref(&b) })?; self.n -= 8; }
        Ok(())
    }
}
fn dct(b: &mut [f32; 64], t: &[[f32; 8]; 8]) {
    let mut o = [0.0f32; 64];
    for y in 0..8 { for u in 0..8 { o[y * 8 + u] = (0..8).map(|x| b[y * 8 + x] * t[u][x]).sum(); } }
    for u in 0..8 { for v in 0..8 { b[v * 8 + u] = (0..8).map(|y| o[y * 8 + u] * t[v][y]).sum(); } }
}

/// `rows(y, line)`: eight rows from `y` on (fewer past the end is fine), three bytes a pixel
pub fn write<W: Write>(out: W, w: usize, h: usize, quality: u32, mut rows: impl FnMut(usize, &mut [u8])) -> io::Result<()> {
    let mut o = io::BufWriter::new(out);
    let q = quality.clamp(1, 100);
    let k = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let quant = |t: &[u16; 64]| t.map(|v| ((v as u32 * k + 50) / 100).clamp(1, 255) as f32);
    let tabs = [quant(&LUM), quant(&CHR)];
    o.write_all(&[0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0])?;
    for (i, t) in tabs.iter().enumerate() { o.write_all(&[0xff, 0xdb, 0, 67, i as u8])?; for z in ZIG { o.write_all(&[t[z] as u8])?; } }
    o.write_all(&[0xff, 0xc0, 0, 17, 8, (h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1])?;
    let (acn, acv) = ac();
    for (id, n, v) in [(0u8, &DC, &DCV[..]), (0x10, &acn, &acv[..])] {
        let len = 19 + v.len();
        o.write_all(&[0xff, 0xc4, (len >> 8) as u8, len as u8, id])?; o.write_all(n)?; o.write_all(v)?;
    }
    o.write_all(&[0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0])?;
    let (dc, ac) = (codes(&DC, &DCV), codes(&acn, &acv));
    let t: [[f32; 8]; 8] = std::array::from_fn(|u| std::array::from_fn(|x| (if u == 0 { 0.125f32.sqrt() } else { 0.5 }) * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()));
    let mut b = Bits { w: o, acc: 0, n: 0 };
    let mut last = [0i32; 3];
    let mut strip = vec![0u8; w * 8 * 3];
    for y in (0..h).step_by(8) {
        rows(y, &mut strip);
        let deep = (h - y).min(8);
        for x in (0..w).step_by(8) {
            let mut c = [[0.0f32; 64]; 3];
            for j in 0..8 { for i in 0..8 {
                let at = (j.min(deep - 1) * w + (x + i).min(w - 1)) * 3;
                let (r, g, l) = (strip[at] as f32, strip[at + 1] as f32, strip[at + 2] as f32);
                c[0][j * 8 + i] = 0.299 * r + 0.587 * g + 0.114 * l - 128.0;
                c[1][j * 8 + i] = -0.168736 * r - 0.331264 * g + 0.5 * l;
                c[2][j * 8 + i] = 0.5 * r - 0.418688 * g - 0.081312 * l;
            } }
            for (n, c) in c.iter_mut().enumerate() {
                dct(c, &t);
                let q = &tabs[n.min(1)];
                let z: [i32; 64] = std::array::from_fn(|k| (c[ZIG[k]] / q[ZIG[k]]).round() as i32);
                let size = |v: i32| 32 - v.unsigned_abs().leading_zeros();
                let low = |v: i32, s: u32| if v < 0 { (v + (1 << s) - 1) as u32 } else { v as u32 };
                let d = z[0] - last[n]; last[n] = z[0];
                let s = size(d);
                b.put(dc[s as usize].0 as u32, dc[s as usize].1 as u32)?; b.put(low(d, s), s)?;
                let mut run = 0;
                let end = (1..64).rev().find(|k| z[*k] != 0).unwrap_or(0);
                for v in &z[1..=end] {
                    if *v == 0 { run += 1; continue; }
                    while run > 15 { b.put(ac[0xf0].0 as u32, ac[0xf0].1 as u32)?; run -= 16; }
                    let v = (*v).clamp(-1023, 1023); let s = size(v);
                    let e = ac[run << 4 | s as usize];
                    b.put(e.0 as u32, e.1 as u32)?; b.put(low(v, s), s)?;
                    run = 0;
                }
                if end < 63 { b.put(ac[0].0 as u32, ac[0].1 as u32)?; }
            }
        }
    }
    b.put(0x7f, 7)?;
    b.w.write_all(&[0xff, 0xd9])?;
    b.w.flush()
}

#[cfg(test)]
mod tests {
    /// written, then read by the decoder the shell shows pictures with: the same picture
    #[test]
    fn it_comes_back_the_same() {
        for (w, h) in [(64usize, 48usize), (61, 35), (8, 8), (3, 1)] {
            let at = |x: usize, y: usize| [(x * 4) as u8, (y * 5) as u8, if (x / 9 + y / 7) % 2 == 0 { 40 } else { 200 }];
            let mut v = Vec::new();
            super::write(&mut v, w, h, 95, |y, rows| for j in 0..8 { for x in 0..w { rows[(j * w + x) * 3..][..3].copy_from_slice(&at(x, (y + j).min(h - 1))); } }).unwrap();
            let mut d = jpeg_decoder::Decoder::new(&v[..]);
            let p = d.decode().unwrap();
            assert_eq!(p.len(), w * h * 3);
            let mut off = 0u64;
            for y in 0..h { for x in 0..w { for k in 0..3 { off += (p[(y * w + x) * 3 + k] as i32 - at(x, y)[k] as i32).unsigned_abs() as u64; } } }
            assert!(off / (w * h * 3) as u64 <= 6, "{w}x{h}: {off}");
        }
    }
}

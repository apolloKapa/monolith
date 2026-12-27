//! A QR code for a short text (the hotspot's name and password): bytes, medium correction, up to 213
//! bytes (versions 1 to 10).

/// (data bytes, correction bytes a block, blocks) for versions 1..=10, correction M
const V: [(usize, usize, usize); 10] = [(16, 10, 1), (28, 16, 1), (44, 26, 1), (64, 18, 2), (86, 24, 2), (108, 16, 4), (124, 18, 4), (154, 22, 4), (182, 22, 5), (216, 26, 5)];
const ALIGN: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

fn mul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a as u16, b, 0u16);
    while b > 0 { if b & 1 == 1 { r ^= a; } a <<= 1; if a & 0x100 != 0 { a ^= 0x11d; } b >>= 1; }
    r as u8
}
/// a block's correction bytes
fn correct(data: &[u8], n: usize) -> Vec<u8> {
    let mut poly = vec![0u8; n];
    poly[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n { poly[j] = mul(poly[j], root); if j + 1 < n { poly[j] ^= poly[j + 1]; } }
        root = mul(root, 2);
    }
    let mut rem = vec![0u8; n];
    for b in data {
        let f = b ^ rem.remove(0);
        rem.push(0);
        for (r, p) in rem.iter_mut().zip(&poly) { *r ^= mul(*p, f); }
    }
    rem
}

/// the code: its rows, true where it's dark (no quiet edge round it); None: too long
pub fn code(text: &str) -> Option<Vec<Vec<bool>>> {
    let b = text.as_bytes();
    let v = (0..10).find(|v| b.len() * 8 + 4 + if *v < 9 { 8 } else { 16 } <= V[*v].0 * 8)?;
    let (cap, ec, blocks) = V[v];
    // the bits: bytes, how many, them, then filled up
    let mut bits: Vec<bool> = Vec::new();
    let put = |bits: &mut Vec<bool>, x: usize, n: usize| for i in (0..n).rev() { bits.push(x >> i & 1 == 1); };
    put(&mut bits, 4, 4);
    put(&mut bits, b.len(), if v < 9 { 8 } else { 16 });
    for x in b { put(&mut bits, *x as usize, 8); }
    for _ in 0..4.min(cap * 8 - bits.len()) { bits.push(false); }
    while !bits.len().is_multiple_of(8) { bits.push(false); }
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, x| a << 1 | *x as u8)).collect();
    for i in 0.. { if data.len() >= cap { break; } data.push(if i % 2 == 0 { 0xec } else { 0x11 }); }
    // in blocks (the later ones a byte longer when it doesn't divide), each with its correction, woven
    let (short, long) = (cap / blocks, cap % blocks);
    let mut at = 0;
    let parts: Vec<(Vec<u8>, Vec<u8>)> = (0..blocks).map(|i| { let n = short + (i >= blocks - long) as usize; let d = data[at..at + n].to_vec(); at += n; let c = correct(&d, ec); (d, c) }).collect();
    let mut all: Vec<u8> = Vec::new();
    for i in 0..=short { all.extend(parts.iter().filter_map(|p| p.0.get(i))); }
    for i in 0..ec { all.extend(parts.iter().map(|p| p.1[i])); }
    // the fixed parts
    let n = 21 + 4 * v;
    let (mut m, mut fixed) = (vec![vec![false; n]; n], vec![vec![false; n]; n]);
    let mut set = |m: &mut Vec<Vec<bool>>, y: i32, x: i32, on: bool| if y >= 0 && x >= 0 && (y as usize) < n && (x as usize) < n { m[y as usize][x as usize] = on; fixed[y as usize][x as usize] = true; };
    for i in 0..n as i32 { set(&mut m, 6, i, i % 2 == 0); set(&mut m, i, 6, i % 2 == 0); }
    let far = n as i32 - 7;
    for (cy, cx) in [(0, 0), (0, far), (far, 0)] { for y in -1..8 { for x in -1..8 { let d = (y - 3i32).abs().max((x - 3i32).abs()); set(&mut m, cy + y, cx + x, d != 2 && d <= 3); } } }
    for &y in ALIGN[v] { for &x in ALIGN[v] {
        if (y, x) == (6, 6) || (y, x) == (6, n - 7) || (y, x) == (n - 7, 6) { continue; }
        for dy in -2..3i32 { for dx in -2..3i32 { set(&mut m, y as i32 + dy, x as i32 + dx, dy.abs().max(dx.abs()) != 1); } }
    } }
    // (the places of the format, filled in with the mask)
    for i in 0..9 { set(&mut m, 8, i, false); set(&mut m, i, 8, false); }
    for i in 0..8 { set(&mut m, 8, n as i32 - 1 - i, false); set(&mut m, n as i32 - 1 - i, 8, false); }
    if v >= 6 {
        let mut r = v + 1;
        for _ in 0..12 { r = r << 1 ^ (r >> 11) * 0x1f25; }
        let w = (v + 1) << 12 | r;
        for i in 0..18 { let on = w >> i & 1 == 1; let (a, b) = (n as i32 - 11 + (i % 3), i / 3); set(&mut m, a, b, on); set(&mut m, b, a, on); }
    }
    // the bytes, up and down in columns of two from the right
    let mut k = 0;
    let mut right = n as i32 - 1;
    while right > 0 {
        if right == 6 { right = 5; }
        let up = (right + 1) & 2 == 0;
        for i in 0..n { for x in [right, right - 1] {
            let y = if up { n - 1 - i } else { i };
            if !fixed[y][x as usize] && k < all.len() * 8 { m[y][x as usize] = all[k / 8] >> (7 - k % 8) & 1 == 1; k += 1; }
        } }
        right -= 2;
    }
    // the mask that leaves the calmest picture
    (0..8).map(|k| masked(&m, &fixed, k)).min_by_key(|m| rough(m))
}

fn masked(m: &[Vec<bool>], fixed: &[Vec<bool>], k: usize) -> Vec<Vec<bool>> {
    let n = m.len();
    let mut o = m.to_vec();
    for y in 0..n { for x in 0..n {
        let on = match k { 0 => (x + y) % 2 == 0, 1 => y % 2 == 0, 2 => x % 3 == 0, 3 => (x + y) % 3 == 0, 4 => (x / 3 + y / 2) % 2 == 0, 5 => x * y % 2 + x * y % 3 == 0, 6 => (x * y % 2 + x * y % 3) % 2 == 0, _ => ((x + y) % 2 + x * y % 3) % 2 == 0 };
        if on && !fixed[y][x] { o[y][x] = !o[y][x]; }
    } }
    // the format: correction M (00) and the mask, twice
    let mut r = k;
    for _ in 0..10 { r = r << 1 ^ (r >> 9) * 0x537; }
    let w = (k << 10 | r) ^ 0x5412;
    let bit = |i: usize| w >> i & 1 == 1;
    for i in 0..6 { o[i][8] = bit(i); }
    o[7][8] = bit(6); o[8][8] = bit(7); o[8][7] = bit(8);
    for i in 9..15 { o[8][14 - i] = bit(i); }
    for i in 0..8 { o[8][n - 1 - i] = bit(i); }
    for i in 8..15 { o[n - 15 + i][8] = bit(i); }
    o[n - 8][8] = true;
    o
}
/// how hard it is on a camera (the standard's four rules)
fn rough(m: &[Vec<bool>]) -> usize {
    let n = m.len();
    let mut s = 0;
    for turn in [false, true] { for a in 0..n {
        let line: Vec<bool> = (0..n).map(|b| if turn { m[b][a] } else { m[a][b] }).collect();
        for g in line.chunk_by(|x, y| x == y) { if g.len() >= 5 { s += g.len() - 2; } }
        for w in line.windows(11) { let f: Vec<u8> = w.iter().map(|x| *x as u8).collect(); if f == [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0] || f == [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1] { s += 40; } }
    } }
    for y in 1..n { for x in 1..n { let c = m[y][x]; if m[y - 1][x] == c && m[y][x - 1] == c && m[y - 1][x - 1] == c { s += 3; } } }
    let dark = m.iter().flatten().filter(|x| **x).count() * 100 / (n * n);
    s + dark.abs_diff(50) / 5 * 10
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_right_size() {
        for (len, n) in [(1, 21), (14, 21), (15, 25), (106, 41), (107, 45), (213, 57)] { assert_eq!(super::code(&"a".repeat(len)).map(|m| m.len()), Some(n), "{len}"); }
        assert!(super::code(&"a".repeat(214)).is_none());
        // (written as a picture to look at with zbarimg: MONOLITH_TEST_QR=folder)
        if let Some(d) = std::env::var_os("MONOLITH_TEST_QR") {
            for (i, len) in [5usize, 20, 40, 60, 80, 100, 120, 150, 178, 210].iter().enumerate() {
                let t: String = (0..*len).map(|k| (b'!' + (k * 7 % 90) as u8) as char).collect();
                let m = super::code(&t).unwrap();
                let (n, z) = (m.len() + 8, 6);
                let mut o = format!("P1\n{} {}\n", n * z, n * z);
                for y in 0..n * z { for x in 0..n * z { let (a, b) = ((y / z) as i32 - 4, (x / z) as i32 - 4); o += if a >= 0 && b >= 0 && m.get(a as usize).and_then(|r| r.get(b as usize)) == Some(&true) { "1 " } else { "0 " }; } o += "\n"; }
                std::fs::write(std::path::Path::new(&d).join(format!("{i}.pbm")), o).unwrap();
                std::fs::write(std::path::Path::new(&d).join(format!("{i}.txt")), t).unwrap();
            }
        }
    }
}

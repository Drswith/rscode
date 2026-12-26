//! Minimal pure-Rust PNG decoder and premultiplied-alpha area-averaging RGBA scaler.
//!
//! Zero external crates, `#![forbid(unsafe_code)]`. Supports non-interlaced and Adam7-interlaced
//! 8-bit Grayscale (`0`), RGB (`2`), Indexed Palette (`3`, with `tRNS`), Grayscale+Alpha (`4`),
//! and RGBA (`6`) PNGs, reusing the RFC 1951 DEFLATE inflation algorithm from
//! `crates/xtask/src/visual_audit/png_codec.rs`.

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_DIMENSION: u32 = 4096;
const MAX_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Decoded non-premultiplied RGBA8 image buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RgbaImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// Decodes a PNG byte slice into non-premultiplied 8-bit RGBA pixels.
pub(crate) fn decode_png_rgba(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 8 || &bytes[..8] != PNG_SIG {
        return Err("invalid PNG signature".to_owned());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut saw_ihdr = false;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();

    while pos + 8 <= bytes.len() {
        let len =
            u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let kind = &bytes[pos + 4..pos + 8];
        pos += 8;
        if pos.checked_add(len).and_then(|v| v.checked_add(4)).is_none_or(|end| end > bytes.len())
        {
            return Err("truncated PNG chunk".to_owned());
        }
        let data = &bytes[pos..pos + len];
        pos += len + 4;
        match kind {
            b"IHDR" => {
                if len < 13 {
                    return Err("invalid IHDR length".to_owned());
                }
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                bit_depth = data[8];
                color_type = data[9];
                let comp = data[10];
                let filter = data[11];
                interlace = data[12];
                if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
                    return Err(format!("unsupported PNG dimensions {width}x{height}"));
                }
                if bit_depth != 8 || !matches!(color_type, 0 | 2 | 3 | 4 | 6) {
                    return Err(format!(
                        "unsupported PNG format bit_depth={bit_depth} color_type={color_type}"
                    ));
                }
                if comp != 0 || filter != 0 || interlace > 1 {
                    return Err("unsupported PNG compression/filter/interlace".to_owned());
                }
                saw_ihdr = true;
            }
            b"PLTE" => {
                if !len.is_multiple_of(3) {
                    return Err("invalid PLTE chunk length".to_owned());
                }
                palette = data.as_chunks::<3>().0.to_vec();
            }
            b"tRNS" => {
                trns = data.to_vec();
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
    }
    if !saw_ihdr {
        return Err("missing IHDR chunk".to_owned());
    }
    if color_type == 3 && palette.is_empty() {
        return Err("indexed PNG missing PLTE chunk".to_owned());
    }

    let raw = zlib_decompress(&idat, MAX_DECOMPRESSED_BYTES)?;
    let bpp = match color_type {
        0 | 3 => 1usize,
        4 => 2usize,
        2 => 3usize,
        6 => 4usize,
        _ => unreachable!(),
    };
    let w = width as usize;
    let h = height as usize;
    let mut rgba = vec![0u8; w * h * 4];

    if interlace == 0 {
        let pass = unfilter_pass(&raw, 0, w, h, bpp)?.0;
        for y in 0..h {
            let row = &pass[y * w * bpp..(y + 1) * w * bpp];
            for x in 0..w {
                let px = sample_to_rgba(color_type, &row[x * bpp..(x + 1) * bpp], &palette, &trns);
                let dst = (y * w + x) * 4;
                rgba[dst..dst + 4].copy_from_slice(&px);
            }
        }
    } else {
        const X_OFF: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
        const Y_OFF: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
        const X_STEP: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
        const Y_STEP: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];
        let mut cursor = 0usize;
        for pass_idx in 0..7 {
            let pw = w.saturating_sub(X_OFF[pass_idx]).div_ceil(X_STEP[pass_idx]);
            let ph = h.saturating_sub(Y_OFF[pass_idx]).div_ceil(Y_STEP[pass_idx]);
            if pw == 0 || ph == 0 {
                continue;
            }
            let (pass, consumed) = unfilter_pass(&raw[cursor..], 0, pw, ph, bpp)?;
            cursor += consumed;
            for py in 0..ph {
                let y = Y_OFF[pass_idx] + py * Y_STEP[pass_idx];
                let row = &pass[py * pw * bpp..(py + 1) * pw * bpp];
                for px_i in 0..pw {
                    let x = X_OFF[pass_idx] + px_i * X_STEP[pass_idx];
                    let px = sample_to_rgba(
                        color_type,
                        &row[px_i * bpp..(px_i + 1) * bpp],
                        &palette,
                        &trns,
                    );
                    let dst = (y * w + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&px);
                }
            }
        }
    }

    let _ = bit_depth;
    Ok(RgbaImage { width, height, rgba })
}

fn unfilter_pass(
    raw: &[u8],
    offset: usize,
    w: usize,
    h: usize,
    bpp: usize,
) -> Result<(Vec<u8>, usize), String> {
    let stride = w * bpp;
    let needed = h * (stride + 1);
    if offset + needed > raw.len() {
        return Err(format!(
            "decompressed PNG stream truncated: got {} < {}",
            raw.len(),
            offset + needed
        ));
    }
    let mut recon = vec![0u8; h * stride];
    for y in 0..h {
        let base = offset + y * (stride + 1);
        let ftype = raw[base];
        let src = &raw[base + 1..base + 1 + stride];
        let row_start = y * stride;
        for x in 0..stride {
            let a = if x >= bpp { recon[row_start + x - bpp] } else { 0 };
            let b = if y > 0 { recon[row_start - stride + x] } else { 0 };
            let c = if y > 0 && x >= bpp {
                recon[row_start - stride + x - bpp]
            } else {
                0
            };
            recon[row_start + x] = match ftype {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(paeth(a, b, c)),
                other => return Err(format!("invalid PNG filter type {other}")),
            };
        }
    }
    Ok((recon, needed))
}

fn sample_to_rgba(color_type: u8, s: &[u8], palette: &[[u8; 3]], trns: &[u8]) -> [u8; 4] {
    match color_type {
        0 => {
            let a = if trns.len() >= 2 && s[0] == trns[1] {
                0
            } else {
                255
            };
            [s[0], s[0], s[0], a]
        }
        2 => {
            let a = if trns.len() >= 6
                && s[0] == trns[1]
                && s[1] == trns[3]
                && s[2] == trns[5]
            {
                0
            } else {
                255
            };
            [s[0], s[1], s[2], a]
        }
        3 => {
            let idx = s[0] as usize;
            let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
            let a = trns.get(idx).copied().unwrap_or(255);
            [rgb[0], rgb[1], rgb[2], a]
        }
        4 => [s[0], s[0], s[0], s[1]],
        6 => [s[0], s[1], s[2], s[3]],
        _ => [0, 0, 0, 0],
    }
}

/// Scales a non-premultiplied RGBA8 image to `target_w x target_h` using premultiplied-alpha
/// bilinear interpolation (used for `64→72` upscale before `2×2` box downscale to `36×36`).
pub(crate) fn scale_rgba_bilinear(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || target_w == 0 || target_h == 0 {
        return vec![0u8; (target_w * target_h * 4) as usize];
    }
    if src_w == target_w && src_h == target_h {
        return src.to_vec();
    }
    let mut out = vec![0u8; (target_w * target_h * 4) as usize];
    let sw_f = src_w as f64;
    let sh_f = src_h as f64;
    let tw_f = target_w as f64;
    let th_f = target_h as f64;

    for dy in 0..target_h {
        let fy = ((dy as f64 + 0.5) * sh_f / th_f - 0.5).max(0.0);
        let y0 = (fy.floor() as u32).min(src_h - 1);
        let y1 = (y0 + 1).min(src_h - 1);
        let ty = (fy - y0 as f64).clamp(0.0, 1.0);

        for dx in 0..target_w {
            let fx = ((dx as f64 + 0.5) * sw_f / tw_f - 0.5).max(0.0);
            let x0 = (fx.floor() as u32).min(src_w - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let tx = (fx - x0 as f64).clamp(0.0, 1.0);

            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;

            let i00 = ((y0 * src_w + x0) * 4) as usize;
            let i10 = ((y0 * src_w + x1) * 4) as usize;
            let i01 = ((y1 * src_w + x0) * 4) as usize;
            let i11 = ((y1 * src_w + x1) * 4) as usize;

            let a00 = f64::from(src[i00 + 3]) / 255.0;
            let a10 = f64::from(src[i10 + 3]) / 255.0;
            let a01 = f64::from(src[i01 + 3]) / 255.0;
            let a11 = f64::from(src[i11 + 3]) / 255.0;

            let pa = a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11;
            if pa > 1e-6 {
                let pr = f64::from(src[i00]) * a00 * w00
                    + f64::from(src[i10]) * a10 * w10
                    + f64::from(src[i01]) * a01 * w01
                    + f64::from(src[i11]) * a11 * w11;
                let pg = f64::from(src[i00 + 1]) * a00 * w00
                    + f64::from(src[i10 + 1]) * a10 * w10
                    + f64::from(src[i01 + 1]) * a01 * w01
                    + f64::from(src[i11 + 1]) * a11 * w11;
                let pb = f64::from(src[i00 + 2]) * a00 * w00
                    + f64::from(src[i10 + 2]) * a10 * w10
                    + f64::from(src[i01 + 2]) * a01 * w01
                    + f64::from(src[i11 + 2]) * a11 * w11;
                let dst = ((dy * target_w + dx) * 4) as usize;
                out[dst] = (pr / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 1] = (pg / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 2] = (pb / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 3] = (pa * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Scales a non-premultiplied RGBA8 image to `target_w x target_h` using premultiplied-alpha
/// area averaging (for downscaling) or bilinear sampling (for upscaling) with `object-fit: contain`.
pub(crate) fn scale_rgba_contain(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || target_w == 0 || target_h == 0 {
        return vec![0u8; (target_w * target_h * 4) as usize];
    }
    if src_w == target_w && src_h == target_h {
        return src.to_vec();
    }
    let scale = (target_w as f64 / src_w as f64).min(target_h as f64 / src_h as f64);
    let fit_w = (src_w as f64 * scale).round().max(1.0) as u32;
    let fit_h = (src_h as f64 * scale).round().max(1.0) as u32;
    let off_x = (target_w.saturating_sub(fit_w)) / 2;
    let off_y = (target_h.saturating_sub(fit_h)) / 2;

    let mut out = vec![0u8; (target_w * target_h * 4) as usize];
    let sx_ratio = src_w as f64 / fit_w as f64;
    let sy_ratio = src_h as f64 / fit_h as f64;

    for dy in 0..fit_h {
        let y0 = dy as f64 * sy_ratio;
        let y1 = (dy + 1) as f64 * sy_ratio;
        let iy0 = y0.floor() as u32;
        let iy1 = y1.ceil().min(src_h as f64) as u32;

        for dx in 0..fit_w {
            let x0 = dx as f64 * sx_ratio;
            let x1 = (dx + 1) as f64 * sx_ratio;
            let ix0 = x0.floor() as u32;
            let ix1 = x1.ceil().min(src_w as f64) as u32;

            let (mut pr, mut pg, mut pb, mut pa, mut wsum) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for sy in iy0..iy1 {
                let wy = (y1.min((sy + 1) as f64) - y0.max(sy as f64)).max(0.0);
                if wy <= 0.0 {
                    continue;
                }
                for sx in ix0..ix1 {
                    let wx = (x1.min((sx + 1) as f64) - x0.max(sx as f64)).max(0.0);
                    let w = wx * wy;
                    if w <= 0.0 {
                        continue;
                    }
                    let i = ((sy * src_w + sx) * 4) as usize;
                    let a = f64::from(src[i + 3]) / 255.0;
                    pr += f64::from(src[i]) * a * w;
                    pg += f64::from(src[i + 1]) * a * w;
                    pb += f64::from(src[i + 2]) * a * w;
                    pa += a * w;
                    wsum += w;
                }
            }
            if wsum > 0.0 && pa > 1e-6 {
                let out_a = (pa / wsum).clamp(0.0, 1.0);
                let dst = (((off_y + dy) * target_w + (off_x + dx)) * 4) as usize;
                out[dst] = (pr / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 1] = (pg / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 2] = (pb / pa).round().clamp(0.0, 255.0) as u8;
                out[dst + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn zlib_decompress(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib stream too short".to_owned());
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header".to_owned());
    }
    let start = if (flg & 0x20) != 0 { 6 } else { 2 };
    let mut br = BitReader::new(&data[start..data.len().saturating_sub(4)]);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()? as usize;
                if (len ^ nlen) != 0xFFFF {
                    return Err("invalid stored block length".to_owned());
                }
                if out.len().saturating_add(len) > max_out {
                    return Err("PNG decompression exceeded safety limit".to_owned());
                }
                for _ in 0..len {
                    out.push(br.read_u8()?);
                }
            }
            1 => {
                let (ll, dist) = fixed_tables();
                inflate_huffman(&mut br, &ll, &dist, &mut out, max_out)?;
            }
            2 => {
                let (ll, dist) = read_dynamic_tables(&mut br)?;
                inflate_huffman(&mut br, &ll, &dist, &mut out, max_out)?;
            }
            _ => return Err("reserved DEFLATE block type 3".to_owned()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, buf: 0, bits: 0 }
    }

    fn ensure(&mut self, n: u32) {
        while self.bits < n && self.pos < self.data.len() {
            self.buf |= u64::from(self.data[self.pos]) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        self.ensure(n);
        if self.bits < n {
            return Err("unexpected EOF in DEFLATE stream".to_owned());
        }
        let val = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.bits -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bits % 8;
        self.buf >>= drop;
        self.bits -= drop;
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        if self.bits >= 8 {
            let v = (self.buf & 0xFF) as u8;
            self.buf >>= 8;
            self.bits -= 8;
            return Ok(v);
        }
        if self.pos >= self.data.len() {
            return Err("unexpected EOF reading byte".to_owned());
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        let lo = u16::from(self.read_u8()?);
        let hi = u16::from(self.read_u8()?);
        Ok(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err("Huffman code length > 15".to_owned());
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offsets = [0usize; 16];
        let mut sum = 0usize;
        for bits in 1..16 {
            offsets[bits] = sum;
            sum += counts[bits] as usize;
        }
        let mut symbols = vec![0u16; sum];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize];
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..16 {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("invalid Huffman code".to_owned())
    }
}

fn fixed_tables() -> (HuffTable, HuffTable) {
    let mut ll = [0u8; 288];
    ll[..144].fill(8);
    ll[144..256].fill(9);
    ll[256..280].fill(7);
    ll[280..288].fill(8);
    let dist = [5u8; 32];
    (
        HuffTable::from_lengths(&ll).expect("fixed ll"),
        HuffTable::from_lengths(&dist).expect("fixed dist"),
    )
}

fn read_dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable), String> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_table = HuffTable::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_table.decode(br)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens.last().ok_or_else(|| "repeat without prev".to_owned())?;
                let rep = br.read_bits(2)? as usize + 3;
                lens.extend(std::iter::repeat_n(prev, rep));
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lens.resize(lens.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lens.resize(lens.len() + rep, 0);
            }
            _ => return Err(format!("invalid code-length symbol {sym}")),
        }
    }
    Ok((
        HuffTable::from_lengths(&lens[..hlit])?,
        HuffTable::from_lengths(&lens[hlit..total])?,
    ))
}

fn inflate_huffman(
    br: &mut BitReader<'_>,
    ll: &HuffTable,
    dist: &HuffTable,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), String> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    loop {
        let sym = ll.decode(br)?;
        if sym < 256 {
            if out.len() >= max_out {
                return Err("PNG decompression exceeded safety limit".to_owned());
            }
            out.push(sym as u8);
        } else if sym == 256 {
            break;
        } else {
            let lidx = (sym - 257) as usize;
            if lidx >= 29 {
                return Err(format!("invalid length symbol {sym}"));
            }
            let length = LEN_BASE[lidx] as usize + br.read_bits(LEN_EXTRA[lidx])? as usize;
            let dsym = dist.decode(br)? as usize;
            if dsym >= 30 {
                return Err(format!("invalid distance symbol {dsym}"));
            }
            let distance = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym])? as usize;
            if distance == 0 || distance > out.len() {
                return Err(format!(
                    "invalid DEFLATE back-reference distance={distance} len={}",
                    out.len()
                ));
            }
            if out.len().saturating_add(length) > max_out {
                return Err("PNG decompression exceeded safety limit".to_owned());
            }
            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        }
    }
    Ok(())
}

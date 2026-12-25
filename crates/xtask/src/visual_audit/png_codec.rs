//! Minimal pure-Rust 8-bit RGB/RGBA PNG codec (zero external crates).
//!
//! Supports decoding non-interlaced 8-bit RGB (`color_type=2`) and RGBA (`color_type=6`) PNGs
//! with RFC 1951 DEFLATE decompression (stored, fixed Huffman, and dynamic Huffman blocks) and
//! PNG unfiltering (`0..=4`), plus lossless uncompressed-zlib PNG encoding with CRC32/Adler32.

type Result<T> = std::result::Result<T, String>;

macro_rules! bail {
    ($($arg:tt)*) => {
        return Err(format!($($arg)*))
    };
}

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Packed 8-bit sRGB image buffer (`width * height * 3` bytes, row-major).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Packed RGB bytes (`3` bytes per pixel).
    pub data: Vec<u8>,
}

impl RgbImage {
    /// Allocates a solid-color RGB image.
    #[must_use]
    pub fn filled(width: u32, height: u32, rgb: [u8; 3]) -> Self {
        let mut data = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for _ in 0..(width as usize * height as usize) {
            data.extend_from_slice(&rgb);
        }
        Self { width, height, data }
    }

    /// Reads one pixel `[r, g, b]` clamped to image bounds.
    #[inline]
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let cx = x.min(self.width.saturating_sub(1)) as usize;
        let cy = y.min(self.height.saturating_sub(1)) as usize;
        let i = (cy * self.width as usize + cx) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// Writes one pixel `[r, g, b]` if inside bounds.
    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, rgb: [u8; 3]) {
        if x < self.width && y < self.height {
            let i = (y as usize * self.width as usize + x as usize) * 3;
            self.data[i..i + 3].copy_from_slice(&rgb);
        }
    }

    /// Decodes a PNG file from disk into packed RGB.
    pub fn load_png(path: &std::path::Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("failed reading PNG `{}`: {e}", path.display()))?;
        decode_png(&bytes)
            .map_err(|e| format!("failed decoding PNG `{}`: {e}", path.display()))
    }

    /// Encodes this RGB image as a valid lossless PNG and writes it to `path`.
    pub fn save_png(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating `{}`: {e}", parent.display()))?;
        }
        let encoded = encode_png(self)?;
        std::fs::write(path, encoded)
            .map_err(|e| format!("failed writing PNG `{}`: {e}", path.display()))
    }
}

/// Decodes an 8-bit non-interlaced RGB/RGBA PNG into [`RgbImage`].
pub fn decode_png(bytes: &[u8]) -> Result<RgbImage> {
    if bytes.len() < 8 || &bytes[..8] != PNG_SIG {
        bail!("invalid PNG signature");
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut saw_ihdr = false;
    let mut idat = Vec::new();

    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        pos += 8;
        if pos + len + 4 > bytes.len() {
            bail!("truncated PNG chunk");
        }
        let data = &bytes[pos..pos + len];
        pos += len + 4; // skip CRC
        match kind {
            b"IHDR" => {
                if len < 13 {
                    bail!("invalid IHDR length");
                }
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                let bit_depth = data[8];
                color_type = data[9];
                let comp = data[10];
                let filter = data[11];
                let interlace = data[12];
                if bit_depth != 8 || (color_type != 2 && color_type != 6) {
                    bail!("unsupported PNG format bit_depth={bit_depth} color_type={color_type}");
                }
                if comp != 0 || filter != 0 || interlace != 0 {
                    bail!("unsupported PNG compression/filter/interlace");
                }
                saw_ihdr = true;
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
    }
    if !saw_ihdr || width == 0 || height == 0 {
        bail!("missing or empty IHDR");
    }
    let raw = zlib_decompress(&idat)?;
    let bpp = if color_type == 6 { 4usize } else { 3usize };
    let stride = width as usize * bpp;
    let expected = height as usize * (stride + 1);
    if raw.len() < expected {
        bail!("decompressed PNG stream truncated: got {} < {expected}", raw.len());
    }
    let mut recon = vec![0u8; height as usize * stride];
    for y in 0..height as usize {
        let ftype = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..y * (stride + 1) + 1 + stride];
        let row_start = y * stride;
        for x in 0..stride {
            let a = if x >= bpp { recon[row_start + x - bpp] } else { 0 };
            let b = if y > 0 { recon[row_start - stride + x] } else { 0 };
            let c = if y > 0 && x >= bpp { recon[row_start - stride + x - bpp] } else { 0 };
            let v = match ftype {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(paeth(a, b, c)),
                other => bail!("invalid PNG filter type {other}"),
            };
            recon[row_start + x] = v;
        }
    }
    let data = if bpp == 3 {
        recon
    } else {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for px in recon.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        rgb
    };
    Ok(RgbImage { width, height, data })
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

/// Encodes [`RgbImage`] as a lossless 8-bit RGB PNG using uncompressed zlib stored blocks.
pub fn encode_png(img: &RgbImage) -> Result<Vec<u8>> {
    let stride = img.width as usize * 3;
    let mut scanlines = Vec::with_capacity(img.height as usize * (stride + 1));
    for y in 0..img.height as usize {
        scanlines.push(0u8); // filter None
        scanlines.extend_from_slice(&img.data[y * stride..(y + 1) * stride]);
    }
    let mut zlib = Vec::with_capacity(scanlines.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if scanlines.is_empty() {
        vec![&[]]
    } else {
        scanlines.chunks(65535).collect()
    };
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        zlib.push(u8::from(is_last));
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&scanlines).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(PNG_SIG);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // RGB
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, kind);
    crc = crc32_update(crc, data) ^ 0xFFFF_FFFF;
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

// --- Minimal RFC 1951 DEFLATE decompressor (stored + fixed + dynamic Huffman) ---

fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 6 {
        bail!("zlib stream too short");
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        bail!("invalid zlib header");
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
                    bail!("invalid stored block length");
                }
                for _ in 0..len {
                    out.push(br.read_u8()?);
                }
            }
            1 => {
                let (ll, dist) = fixed_tables();
                inflate_huffman(&mut br, &ll, &dist, &mut out)?;
            }
            2 => {
                let (ll, dist) = read_dynamic_tables(&mut br)?;
                inflate_huffman(&mut br, &ll, &dist, &mut out)?;
            }
            _ => bail!("reserved DEFLATE block type 3"),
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

    fn read_bits(&mut self, n: u32) -> Result<u32> {
        self.ensure(n);
        if self.bits < n {
            bail!("unexpected EOF in DEFLATE stream");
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

    fn read_u8(&mut self) -> Result<u8> {
        if self.bits >= 8 {
            let v = (self.buf & 0xFF) as u8;
            self.buf >>= 8;
            self.bits -= 8;
            return Ok(v);
        }
        if self.pos >= self.data.len() {
            bail!("unexpected EOF reading byte");
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_u16_le(&mut self) -> Result<u16> {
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
    fn from_lengths(lengths: &[u8]) -> Result<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                bail!("Huffman code length > 15");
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

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16> {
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
        bail!("invalid Huffman code")
    }
}

fn fixed_tables() -> (HuffTable, HuffTable) {
    let mut ll = [0u8; 288];
    for b in &mut ll[..144] { *b = 8; }
    for b in &mut ll[144..256] { *b = 9; }
    for b in &mut ll[256..280] { *b = 7; }
    for b in &mut ll[280..288] { *b = 8; }
    let dist = [5u8; 32];
    (
        HuffTable::from_lengths(&ll).expect("fixed ll"),
        HuffTable::from_lengths(&dist).expect("fixed dist"),
    )
}

fn read_dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable)> {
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
                for _ in 0..rep { lens.push(prev); }
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lens.resize(lens.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lens.resize(lens.len() + rep, 0);
            }
            _ => bail!("invalid code-length symbol {sym}"),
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
) -> Result<()> {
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
            out.push(sym as u8);
        } else if sym == 256 {
            break;
        } else {
            let lidx = (sym - 257) as usize;
            if lidx >= 29 {
                bail!("invalid length symbol {sym}");
            }
            let length = LEN_BASE[lidx] as usize + br.read_bits(LEN_EXTRA[lidx])? as usize;
            let dsym = dist.decode(br)? as usize;
            if dsym >= 30 {
                bail!("invalid distance symbol {dsym}");
            }
            let distance = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym])? as usize;
            if distance == 0 || distance > out.len() {
                bail!("invalid DEFLATE back-reference distance={distance} len={}", out.len());
            }
            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_and_decodes_live_golden_crop() {
        let src = RgbImage::filled(16, 8, [0x19, 0x1A, 0x1B]);
        let enc = encode_png(&src).expect("encode");
        let dec = decode_png(&enc).expect("decode");
        assert_eq!(dec, src);

        let crop_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../specs/golden-crops/dark_2026_modern/titlebar_command_center_idle.png");
        let crop = RgbImage::load_png(&crop_path).expect("decode live Electron golden crop");
        assert_eq!((crop.width, crop.height), (1280, 35));
        assert_eq!(crop.pixel(200, 17), [0x19, 0x1A, 0x1B]);
    }
}

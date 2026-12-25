//! 8-bit sRGB color primitives, contrast/HSL math, and JSONC comment/comma stripping.

/// 8-bit non-premultiplied sRGB color with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`, `255` = opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Constructs an opaque `Rgba8` from `0xRRGGBB`.
    #[must_use]
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
            a: 0xff,
        }
    }

    /// Constructs an `Rgba8` from `0xRRGGBBAA`.
    #[must_use]
    pub const fn rgba(hex: u32) -> Self {
        Self {
            r: ((hex >> 24) & 0xff) as u8,
            g: ((hex >> 16) & 0xff) as u8,
            b: ((hex >> 8) & 0xff) as u8,
            a: (hex & 0xff) as u8,
        }
    }

    /// Packs RGB channels as `0x00RRGGBB` for `cpui::Color::hex`.
    #[must_use]
    pub const fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Normalized alpha in `0.0..=1.0` for `cpui::Color::alpha`.
    #[must_use]
    pub fn alpha_f32(self) -> f32 {
        f32::from(self.a) / 255.0
    }

    /// Returns a copy of `self` with its alpha channel replaced by `a`.
    #[must_use]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a,
        }
    }

    /// Returns a copy of `self` with an opaque alpha channel (`0xff`).
    #[must_use]
    pub const fn opaque(self) -> Self {
        self.with_alpha(0xff)
    }

    /// Parses VS Code `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` strings.
    #[must_use]
    pub fn parse_vscode_hex(input: &str) -> Option<Self> {
        let hex = input.trim().strip_prefix('#')?;
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                Some(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                    a: 0xff,
                })
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                let a = u8::from_str_radix(&hex[3..4], 16).ok()?;
                Some(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                    a: a * 17,
                })
            }
            6 => u32::from_str_radix(hex, 16).ok().map(Self::rgb),
            8 => u32::from_str_radix(hex, 16).ok().map(Self::rgba),
            _ => None,
        }
    }

    /// Linearly mixes `self` toward `other` in sRGB space (`t = 0.0` keeps `self`, `t = 1.0` returns `other`).
    #[must_use]
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (f32::from(self.r) * inv + f32::from(other.r) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            g: (f32::from(self.g) * inv + f32::from(other.g) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            b: (f32::from(self.b) * inv + f32::from(other.b) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            a: (f32::from(self.a) * inv + f32::from(other.a) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
        }
    }

    /// Porter-Duff `source-over` alpha compositing in sRGB space matching Chromium/Skia within
    /// `<= 1/255` per channel. Works for both opaque and translucent `bg` backdrops.
    #[must_use]
    pub fn composite_over(self, bg: Self) -> Self {
        if self.a == 0xff {
            return self;
        }
        if self.a == 0 {
            return bg;
        }
        let sa = f64::from(self.a) / 255.0;
        let da = f64::from(bg.a) / 255.0;
        let inv = 1.0 - sa;
        let out_a = sa + da * inv;
        if out_a <= 0.0 {
            return Self {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            };
        }
        let blend = |s: u8, d: u8| -> u8 {
            let num = f64::from(s) * sa + f64::from(d) * da * inv;
            (num / out_a).round().clamp(0.0, 255.0) as u8
        };
        Self {
            r: blend(self.r, bg.r),
            g: blend(self.g, bg.g),
            b: blend(self.b, bg.b),
            a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        }
    }

    /// Alpha-composites `self` (foreground) over an opaque `backdrop`.
    #[must_use]
    pub fn blend_over(self, backdrop: Self) -> Self {
        self.composite_over(backdrop.opaque())
    }

    /// Computes WCAG 2.1 relative luminance in `0.0..=1.0` (ignores alpha; composite first if translucent).
    #[must_use]
    pub fn relative_luminance(self) -> f32 {
        fn channel(v: u8) -> f32 {
            let s = f32::from(v) / 255.0;
            if s <= 0.040_45 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// Computes WCAG 2.1 contrast ratio in `1.0..=21.0` between two opaque colors.
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Converts sRGB channels to `(hue_deg 0..360, saturation 0..1, lightness 0..1)`.
    #[must_use]
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let r = f32::from(self.r) / 255.0;
        let g = f32::from(self.g) / 255.0;
        let b = f32::from(self.b) / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let l = (max + min) * 0.5;
        if delta <= f32::EPSILON {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let h_raw = if (max - r).abs() <= f32::EPSILON {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max - g).abs() <= f32::EPSILON {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (h_raw * 60.0, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
    }

    /// Constructs an `Rgba8` from `(hue_deg, saturation 0..1, lightness 0..1, alpha)`.
    #[must_use]
    pub fn from_hsl(hue_deg: f32, sat: f32, light: f32, alpha: u8) -> Self {
        let h = hue_deg.rem_euclid(360.0) / 60.0;
        let s = sat.clamp(0.0, 1.0);
        let l = light.clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
        let (r1, g1, b1) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c * 0.5;
        Self {
            r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            a: alpha,
        }
    }
}

/// Strips JSONC `//` line comments, `/* ... */` block comments, and trailing commas before `}` or `]`
/// while preserving UTF-8 string literals verbatim.
#[must_use]
pub fn strip_jsonc(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut no_comments = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            no_comments.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                no_comments.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if b == b'"' {
            in_string = true;
            no_comments.push(b'"');
            i += 1;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push(b'\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            no_comments.push(b);
            i += 1;
        }
    }

    // `no_comments` only removes ASCII comment tokens outside string literals, so UTF-8 stays valid.
    let no_comments = String::from_utf8(no_comments)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());

    // Second pass: remove trailing commas outside string literals.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut idx = 0;
    let mut in_str = false;
    while idx < chars.len() {
        let c = chars[idx];
        if in_str {
            out.push(c);
            if c == '\\' && idx + 1 < chars.len() {
                out.push(chars[idx + 1]);
                idx += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            idx += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            idx += 1;
            continue;
        }
        if c == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && (chars[look] == '}' || chars[look] == ']') {
                idx += 1;
                continue;
            }
        }
        out.push(c);
        idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip_jsonc;

    #[test]
    fn strip_jsonc_preserves_utf8_cjk_strings() {
        let input = r#"{
  // 注释: 简体中文主题
  "name": "简体中文主题 (Dark)",
  "comment": "保留 /* 注释 */ 与 // 斜杠, 日本語, 한국어",
  "escaped": "引号\"与反斜杠\\", /* trailing */
}"#;
        let stripped = strip_jsonc(input);
        let parsed: serde_json::Value =
            serde_json::from_str(&stripped).expect("stripped JSONC must stay valid UTF-8 JSON");
        assert_eq!(parsed["name"], "简体中文主题 (Dark)");
        assert_eq!(parsed["comment"], "保留 /* 注释 */ 与 // 斜杠, 日本語, 한국어");
        assert_eq!(parsed["escaped"], "引号\"与反斜杠\\");
    }
}

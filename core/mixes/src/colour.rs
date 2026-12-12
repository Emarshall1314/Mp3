//! Artwork colour (docs/AUTO_MIXES.md §2): the dominant colours of a cover in OKLCH with each
//! one's share of the picture, ignoring borders and text, and the colour family a cover belongs to.

use serde::{Deserialize, Serialize};

use crate::config::ColourConfig;

/// One dominant colour: OKLCH (lightness 0–1, chroma, hue in degrees) and its share of the cover.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Colour {
    pub l: f32,
    pub c: f32,
    pub h: f32,
    pub share: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Earth,
    Monochrome,
}

impl Family {
    pub const ALL: [Family; 10] = [
        Family::Red,
        Family::Orange,
        Family::Yellow,
        Family::Green,
        Family::Teal,
        Family::Blue,
        Family::Purple,
        Family::Pink,
        Family::Earth,
        Family::Monochrome,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Family::Red => "red",
            Family::Orange => "orange",
            Family::Yellow => "yellow",
            Family::Green => "green",
            Family::Teal => "teal",
            Family::Blue => "blue",
            Family::Purple => "purple",
            Family::Pink => "pink",
            Family::Earth => "earth",
            Family::Monochrome => "monochrome",
        }
    }

    pub fn from_id(id: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|f| f.id() == id)
    }

    /// For titles: "Blue", "Earth Tones", "Black and White".
    pub fn title(self) -> &'static str {
        match self {
            Family::Red => "Red",
            Family::Orange => "Orange",
            Family::Yellow => "Yellow",
            Family::Green => "Green",
            Family::Teal => "Teal",
            Family::Blue => "Blue",
            Family::Purple => "Purple",
            Family::Pink => "Pink",
            Family::Earth => "Earth Tones",
            Family::Monochrome => "Black and White",
        }
    }

    /// A representative colour, as CSS, to tint the mix's card and page.
    pub fn css(self) -> &'static str {
        match self {
            Family::Red => "oklch(0.58 0.2 25)",
            Family::Orange => "oklch(0.7 0.17 55)",
            Family::Yellow => "oklch(0.86 0.16 95)",
            Family::Green => "oklch(0.65 0.16 145)",
            Family::Teal => "oklch(0.68 0.11 190)",
            Family::Blue => "oklch(0.56 0.17 255)",
            Family::Purple => "oklch(0.52 0.18 300)",
            Family::Pink => "oklch(0.72 0.15 350)",
            Family::Earth => "oklch(0.52 0.07 60)",
            Family::Monochrome => "oklch(0.45 0 0)",
        }
    }
}

/// sRGB (0–255) to OKLab.
fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let lin = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn lch(lab: [f32; 3]) -> (f32, f32, f32) {
    let c = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    let h = lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0);
    (lab[0], c, h)
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The dominant colours of a picture given as RGB pixels, row by row, most prominent first.
pub fn dominant(width: usize, height: usize, rgb: &[u8], cfg: &ColourConfig) -> Vec<Colour> {
    if width == 0 || height == 0 || rgb.len() < width * height * 3 {
        return Vec::new();
    }
    let bx = (width as f32 * cfg.border) as usize;
    let by = (height as f32 * cfg.border) as usize;
    let mut points = Vec::with_capacity(width * height);
    for y in by..height.saturating_sub(by) {
        for x in bx..width.saturating_sub(bx) {
            let i = (y * width + x) * 3;
            points.push(oklab([rgb[i], rgb[i + 1], rgb[i + 2]]));
        }
    }
    if points.is_empty() {
        return Vec::new();
    }
    let k = cfg.clusters.clamp(1, 12).min(points.len());
    // Seeds spread through the picture's lightness range: deterministic, and they cover dark,
    // mid and light areas.
    let mut by_light: Vec<usize> = (0..points.len()).collect();
    by_light.sort_by(|&a, &b| points[a][0].total_cmp(&points[b][0]));
    let mut centres: Vec<[f32; 3]> = (0..k)
        .map(|i| points[by_light[(i * 2 + 1) * by_light.len() / (2 * k)]])
        .collect();
    let mut assign = vec![0usize; points.len()];
    for _ in 0..12 {
        for (p, a) in points.iter().zip(assign.iter_mut()) {
            *a = (0..k)
                .min_by(|&i, &j| dist2(*p, centres[i]).total_cmp(&dist2(*p, centres[j])))
                .unwrap_or(0);
        }
        let mut sums = vec![([0.0f32; 3], 0usize); k];
        for (p, &a) in points.iter().zip(&assign) {
            for (sum, v) in sums[a].0.iter_mut().zip(p) {
                *sum += v;
            }
            sums[a].1 += 1;
        }
        for (c, (s, n)) in centres.iter_mut().zip(&sums) {
            if *n > 0 {
                *c = [s[0] / *n as f32, s[1] / *n as f32, s[2] / *n as f32];
            }
        }
    }
    let mut counts = vec![0usize; k];
    for &a in &assign {
        counts[a] += 1;
    }
    let total = points.len() as f32;
    let mut colours: Vec<(Colour, [f32; 3])> = centres
        .iter()
        .zip(&counts)
        .filter(|(_, n)| **n as f32 / total >= cfg.min_cluster)
        .map(|(c, &n)| {
            let (l, ch, h) = lch(*c);
            (
                Colour {
                    l,
                    c: ch,
                    h,
                    share: n as f32 / total,
                },
                *c,
            )
        })
        .collect();
    colours.sort_by(|a, b| b.0.share.total_cmp(&a.0.share));
    // Text: small clusters far lighter or darker than the main colour.
    if let Some(main) = colours.first().map(|c| c.0.l) {
        colours
            .retain(|(c, _)| !(c.share < cfg.text_share && (c.l - main).abs() > cfg.text_contrast));
    }
    let kept: f32 = colours.iter().map(|c| c.0.share).sum();
    colours
        .into_iter()
        .map(|(mut c, _)| {
            if kept > 0.0 {
                c.share /= kept;
            }
            c
        })
        .collect()
}

/// The family one colour falls in.
pub fn family_of(c: &Colour, cfg: &ColourConfig) -> Family {
    if c.c < cfg.mono_chroma {
        return Family::Monochrome;
    }
    if c.c < cfg.earth_chroma
        && (cfg.earth_hue.0..=cfg.earth_hue.1).contains(&c.h)
        && c.l < cfg.earth_lightness
    {
        return Family::Earth;
    }
    let order = [
        Family::Red,
        Family::Orange,
        Family::Yellow,
        Family::Green,
        Family::Teal,
        Family::Blue,
        Family::Purple,
        Family::Pink,
    ];
    for (bound, fam) in cfg.hue_bounds.iter().zip(order) {
        if c.h < *bound {
            return fam;
        }
    }
    Family::Red
}

/// The cover's main family and the share of the cover it takes (summing its colours).
pub fn main_family(colours: &[Colour], cfg: &ColourConfig) -> Option<(Family, f32)> {
    let mut shares: Vec<(Family, f32)> = Vec::new();
    for c in colours {
        let f = family_of(c, cfg);
        match shares.iter_mut().find(|(g, _)| *g == f) {
            Some((_, s)) => *s += c.share,
            None => shares.push((f, c.share)),
        }
    }
    shares.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture: `fill` everywhere, a white border, and a little black "text" in one corner.
    fn picture(fill: [u8; 3], text: bool) -> (usize, usize, Vec<u8>) {
        let (w, h) = (64, 64);
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let border = x < 3 || y < 3 || x >= w - 3 || y >= h - 3;
                let txt = text && (8..20).contains(&x) && (8..12).contains(&y);
                let c = if border {
                    [255, 255, 255]
                } else if txt {
                    [0, 0, 0]
                } else {
                    fill
                };
                px.extend_from_slice(&c);
            }
        }
        (w, h, px)
    }

    #[test]
    fn a_blue_cover_with_a_border_and_text_is_blue() {
        let cfg = ColourConfig::default();
        let (w, h, px) = picture([30, 70, 200], true);
        let colours = dominant(w, h, &px, &cfg);
        let (family, share) = main_family(&colours, &cfg).expect("family");
        assert_eq!(family, Family::Blue);
        assert!(
            share > 0.9,
            "share {share}, the border and text are ignored"
        );
    }

    #[test]
    fn families_follow_the_hue() {
        let cfg = ColourConfig::default();
        let fam = |rgb: [u8; 3]| {
            let (w, h, px) = picture(rgb, false);
            main_family(&dominant(w, h, &px, &cfg), &cfg).map(|f| f.0)
        };
        assert_eq!(fam([220, 30, 40]), Some(Family::Red));
        assert_eq!(fam([240, 140, 20]), Some(Family::Orange));
        assert_eq!(fam([240, 220, 40]), Some(Family::Yellow));
        assert_eq!(fam([40, 170, 60]), Some(Family::Green));
        assert_eq!(fam([30, 160, 160]), Some(Family::Teal));
        assert_eq!(fam([130, 50, 190]), Some(Family::Purple));
        assert_eq!(fam([240, 120, 180]), Some(Family::Pink));
        assert_eq!(fam([110, 85, 60]), Some(Family::Earth));
        assert_eq!(fam([128, 128, 128]), Some(Family::Monochrome));
    }

    #[test]
    fn a_two_colour_cover_reports_both_shares() {
        let cfg = ColourConfig::default();
        let (w, h) = (40, 40);
        let mut px = Vec::new();
        for y in 0..h {
            for _ in 0..w {
                px.extend_from_slice(if y < 30 {
                    &[200, 30, 30]
                } else {
                    &[30, 60, 200]
                });
            }
        }
        let colours = dominant(w, h, &px, &cfg);
        assert_eq!(colours.len(), 2);
        assert!(colours[0].share > colours[1].share);
        assert_eq!(family_of(&colours[0], &cfg), Family::Red);
        assert!((colours.iter().map(|c| c.share).sum::<f32>() - 1.0).abs() < 1e-4);
    }
}

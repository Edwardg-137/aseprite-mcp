//! Implementación en Rust puro de los 19 modos de mezcla (*blend modes*) de Aseprite
//! sobre canales RGBA de 8 bits, siguiendo las fórmulas estándar PDF/SVG/Aseprite.

use crate::types::{BlendMode, Rgba};

#[inline]
fn mul_un8(a: u8, b: u8) -> u8 {
    let t = (a as u32) * (b as u32) + 0x80;
    (((t >> 8) + t) >> 8) as u8
}

#[inline]
fn div_un8(a: u8, b: u8) -> u8 {
    if b == 0 {
        0
    } else {
        (((a as u32) * 255 + (b as u32 / 2)) / (b as u32)).min(255) as u8
    }
}

#[inline]
fn blend_multiply(b: u8, s: u8) -> u8 {
    mul_un8(b, s)
}

#[inline]
fn blend_screen(b: u8, s: u8) -> u8 {
    (b as u16 + s as u16 - mul_un8(b, s) as u16) as u8
}

#[inline]
fn blend_hard_light(b: u8, s: u8) -> u8 {
    if s < 128 {
        mul_un8(b, s << 1)
    } else {
        blend_screen(b, (s << 1).wrapping_sub(255))
    }
}

#[inline]
fn blend_overlay(b: u8, s: u8) -> u8 {
    blend_hard_light(s, b)
}

#[inline]
fn blend_color_dodge(b: u8, s: u8) -> u8 {
    if b == 0 {
        0
    } else if s == 255 {
        255
    } else {
        let denom = 255 - s;
        div_un8(b, denom)
    }
}

#[inline]
fn blend_color_burn(b: u8, s: u8) -> u8 {
    if b == 255 {
        255
    } else if s == 0 {
        0
    } else {
        255 - div_un8(255 - b, s)
    }
}

#[inline]
fn blend_soft_light(b_u8: u8, s_u8: u8) -> u8 {
    let b = (b_u8 as f32) / 255.0;
    let s = (s_u8 as f32) / 255.0;
    let d = if b <= 0.25 {
        ((16.0 * b - 12.0) * b + 4.0) * b
    } else {
        b.sqrt()
    };
    let r = if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        b + (2.0 * s - 1.0) * (d - b)
    };
    (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn blend_divide(b: u8, s: u8) -> u8 {
    if b == 0 {
        0
    } else if b >= s {
        255
    } else {
        div_un8(b, s)
    }
}

// Operaciones no separables HSL (estándar PDF/W3C usado por Aseprite).
#[inline]
fn lum(r: f32, g: f32, b: f32) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

#[inline]
fn clip_color(mut r: f32, mut g: f32, mut b: f32) -> (f32, f32, f32) {
    let l = lum(r, g, b);
    let n = r.min(g).min(b);
    let x = r.max(g).max(b);
    if n < 0.0 && (l - n).abs() > f32::EPSILON {
        r = l + (((r - l) * l) / (l - n));
        g = l + (((g - l) * l) / (l - n));
        b = l + (((b - l) * l) / (l - n));
    }
    if x > 1.0 && (x - l).abs() > f32::EPSILON {
        r = l + (((r - l) * (1.0 - l)) / (x - l));
        g = l + (((g - l) * (1.0 - l)) / (x - l));
        b = l + (((b - l) * (1.0 - l)) / (x - l));
    }
    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0))
}

#[inline]
fn set_lum(r: f32, g: f32, b: f32, l: f32) -> (f32, f32, f32) {
    let d = l - lum(r, g, b);
    clip_color(r + d, g + d, b + d)
}

#[inline]
fn sat(r: f32, g: f32, b: f32) -> f32 {
    r.max(g).max(b) - r.min(g).min(b)
}

fn set_sat(r: f32, g: f32, b: f32, s: f32) -> (f32, f32, f32) {
    let mut chans = [(0usize, r), (1usize, g), (2usize, b)];
    chans.sort_by(|a, b| a.1.total_cmp(&b.1));
    let c_min = chans[0].1;
    let c_mid = chans[1].1;
    let c_max = chans[2].1;

    let (new_min, new_mid, new_max) = if c_max > c_min {
        let mid = ((c_mid - c_min) * s) / (c_max - c_min);
        (0.0, mid, s)
    } else {
        (0.0, 0.0, 0.0)
    };

    let mut out = [0.0f32; 3];
    out[chans[0].0] = new_min;
    out[chans[1].0] = new_mid;
    out[chans[2].0] = new_max;
    (out[0], out[1], out[2])
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn blend_rgb(backdrop: Rgba, src: Rgba, mode: BlendMode) -> (u8, u8, u8) {
    match mode {
        BlendMode::Normal | BlendMode::Unknown(_) => (src.r, src.g, src.b),
        BlendMode::Multiply => (
            blend_multiply(backdrop.r, src.r),
            blend_multiply(backdrop.g, src.g),
            blend_multiply(backdrop.b, src.b),
        ),
        BlendMode::Screen => (
            blend_screen(backdrop.r, src.r),
            blend_screen(backdrop.g, src.g),
            blend_screen(backdrop.b, src.b),
        ),
        BlendMode::Overlay => (
            blend_overlay(backdrop.r, src.r),
            blend_overlay(backdrop.g, src.g),
            blend_overlay(backdrop.b, src.b),
        ),
        BlendMode::Darken => (
            backdrop.r.min(src.r),
            backdrop.g.min(src.g),
            backdrop.b.min(src.b),
        ),
        BlendMode::Lighten => (
            backdrop.r.max(src.r),
            backdrop.g.max(src.g),
            backdrop.b.max(src.b),
        ),
        BlendMode::ColorDodge => (
            blend_color_dodge(backdrop.r, src.r),
            blend_color_dodge(backdrop.g, src.g),
            blend_color_dodge(backdrop.b, src.b),
        ),
        BlendMode::ColorBurn => (
            blend_color_burn(backdrop.r, src.r),
            blend_color_burn(backdrop.g, src.g),
            blend_color_burn(backdrop.b, src.b),
        ),
        BlendMode::HardLight => (
            blend_hard_light(backdrop.r, src.r),
            blend_hard_light(backdrop.g, src.g),
            blend_hard_light(backdrop.b, src.b),
        ),
        BlendMode::SoftLight => (
            blend_soft_light(backdrop.r, src.r),
            blend_soft_light(backdrop.g, src.g),
            blend_soft_light(backdrop.b, src.b),
        ),
        BlendMode::Difference => (
            backdrop.r.abs_diff(src.r),
            backdrop.g.abs_diff(src.g),
            backdrop.b.abs_diff(src.b),
        ),
        BlendMode::Exclusion => {
            let ex = |b: u8, s: u8| -> u8 {
                let prod = mul_un8(b, s) as i32;
                (b as i32 + s as i32 - 2 * prod).clamp(0, 255) as u8
            };
            (
                ex(backdrop.r, src.r),
                ex(backdrop.g, src.g),
                ex(backdrop.b, src.b),
            )
        }
        BlendMode::Addition => (
            backdrop.r.saturating_add(src.r),
            backdrop.g.saturating_add(src.g),
            backdrop.b.saturating_add(src.b),
        ),
        BlendMode::Subtract => (
            backdrop.r.saturating_sub(src.r),
            backdrop.g.saturating_sub(src.g),
            backdrop.b.saturating_sub(src.b),
        ),
        BlendMode::Divide => (
            blend_divide(backdrop.r, src.r),
            blend_divide(backdrop.g, src.g),
            blend_divide(backdrop.b, src.b),
        ),
        BlendMode::Hue => {
            let (br, bg, bb) = (
                backdrop.r as f32 / 255.0,
                backdrop.g as f32 / 255.0,
                backdrop.b as f32 / 255.0,
            );
            let (sr, sg, sb) = (
                src.r as f32 / 255.0,
                src.g as f32 / 255.0,
                src.b as f32 / 255.0,
            );
            let (tr, tg, tb) = set_sat(sr, sg, sb, sat(br, bg, bb));
            let (rr, rg, rb) = set_lum(tr, tg, tb, lum(br, bg, bb));
            (to_u8(rr), to_u8(rg), to_u8(rb))
        }
        BlendMode::Saturation => {
            let (br, bg, bb) = (
                backdrop.r as f32 / 255.0,
                backdrop.g as f32 / 255.0,
                backdrop.b as f32 / 255.0,
            );
            let (sr, sg, sb) = (
                src.r as f32 / 255.0,
                src.g as f32 / 255.0,
                src.b as f32 / 255.0,
            );
            let (tr, tg, tb) = set_sat(br, bg, bb, sat(sr, sg, sb));
            let (rr, rg, rb) = set_lum(tr, tg, tb, lum(br, bg, bb));
            (to_u8(rr), to_u8(rg), to_u8(rb))
        }
        BlendMode::Color => {
            let (br, bg, bb) = (
                backdrop.r as f32 / 255.0,
                backdrop.g as f32 / 255.0,
                backdrop.b as f32 / 255.0,
            );
            let (sr, sg, sb) = (
                src.r as f32 / 255.0,
                src.g as f32 / 255.0,
                src.b as f32 / 255.0,
            );
            let (rr, rg, rb) = set_lum(sr, sg, sb, lum(br, bg, bb));
            (to_u8(rr), to_u8(rg), to_u8(rb))
        }
        BlendMode::Luminosity => {
            let (br, bg, bb) = (
                backdrop.r as f32 / 255.0,
                backdrop.g as f32 / 255.0,
                backdrop.b as f32 / 255.0,
            );
            let (sr, sg, sb) = (
                src.r as f32 / 255.0,
                src.g as f32 / 255.0,
                src.b as f32 / 255.0,
            );
            let (rr, rg, rb) = set_lum(br, bg, bb, lum(sr, sg, sb));
            (to_u8(rr), to_u8(rg), to_u8(rb))
        }
    }
}

/// Compone un píxel `src` sobre `backdrop` aplicando `opacity` adicional (`0..=255`)
/// y el modo de mezcla `mode`.
pub fn blend_pixel(backdrop: Rgba, src: Rgba, opacity: u8, mode: BlendMode) -> Rgba {
    if src.a == 0 || opacity == 0 {
        return backdrop;
    }
    let sa = mul_un8(src.a, opacity);
    if sa == 0 {
        return backdrop;
    }
    if backdrop.a == 0 {
        // En Aseprite, salvo Subtract (que sobre transparente no aporta luz si se resta),
        // pintar sobre transparente con Porter-Duff src-over produce el color fuente con alfa `sa`.
        return Rgba::new(src.r, src.g, src.b, sa);
    }

    let (mut br, mut bg, mut bb) = (src.r, src.g, src.b);
    if mode != BlendMode::Normal {
        let (mr, mg, mb) = blend_rgb(backdrop, src, mode);
        // Mezcla ponderada por alfa del fondo: Cs' = (1 - ab)*Cs + ab*B(Cb, Cs)
        let ba = backdrop.a;
        let inv_ba = 255 - ba;
        br = (mul_un8(src.r, inv_ba) as u16 + mul_un8(mr, ba) as u16).min(255) as u8;
        bg = (mul_un8(src.g, inv_ba) as u16 + mul_un8(mg, ba) as u16).min(255) as u8;
        bb = (mul_un8(src.b, inv_ba) as u16 + mul_un8(mb, ba) as u16).min(255) as u8;
    }

    // Composición estándar Porter-Duff src-over en alfa no premultiplicado:
    // Ra = Sa + Ba * (1 - Sa)
    let inv_sa = 255 - sa;
    let out_a = (sa as u16 + mul_un8(backdrop.a, inv_sa) as u16).min(255) as u8;
    if out_a == 0 {
        return Rgba::TRANSPARENT;
    }

    // Rc = (Sa * Cs' + Ba * (1 - Sa) * Cb) / Ra
    let ba_keep = mul_un8(backdrop.a, inv_sa) as u32;
    let sa_u32 = sa as u32;
    let ra_u32 = out_a as u32;

    let out_r = (((br as u32) * sa_u32 + (backdrop.r as u32) * ba_keep + ra_u32 / 2) / ra_u32)
        .min(255) as u8;
    let out_g = (((bg as u32) * sa_u32 + (backdrop.g as u32) * ba_keep + ra_u32 / 2) / ra_u32)
        .min(255) as u8;
    let out_b = (((bb as u32) * sa_u32 + (backdrop.b as u32) * ba_keep + ra_u32 / 2) / ra_u32)
        .min(255) as u8;

    Rgba::new(out_r, out_g, out_b, out_a)
}

use super::{read_sprite, tool_error, tool_json};
use crate::AsepriteMcpServer;
use aseprite_format::{ColorMode, Rgba};
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct FileParams {
    /// Ruta del archivo `.aseprite`.
    pub filename: String,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ColorRampParams {
    /// Color alrededor del cual se construye la rampa.
    pub base_color: String,
    /// Cantidad de colores, de 2 a 16. El paso central de una rampa impar es el color base.
    pub steps: u32,
    /// Giro de tono de un extremo al otro, en grados. Usa 0 para mantener el tono.
    pub hue_shift_degrees: f64,
    /// Amplitud de luminosidad, de 0 a 1.
    pub lightness_range: f64,
}

#[tool_router(router = palette_router, vis = "pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "get_palette",
        description = "Lee la paleta del archivo .aseprite en memoria, sin abrir Aseprite. Devuelve el modo de color y los colores en hexadecimal.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn get_palette(
        &self,
        Parameters(params): Parameters<FileParams>,
    ) -> Result<CallToolResult, McpError> {
        let sprite = match read_sprite(&params.filename) {
            Ok(sprite) => sprite,
            Err(error) => return tool_error(error),
        };
        let colors = sprite
            .palette
            .iter()
            .map(|entry| entry.color.to_hex_compact())
            .collect::<Vec<_>>();
        tool_json(&serde_json::json!({
            "modo": mode_label(sprite.color_mode),
            "cantidad": colors.len(),
            "colores": colors,
        }))
    }

    #[tool(
        name = "generate_color_ramp",
        description = "Calcula una rampa de sombreado, de oscuro a claro, con desplazamiento de tono. No modifica ningún archivo. En una rampa de pasos impares, el color central es el color base.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn generate_color_ramp(
        &self,
        Parameters(params): Parameters<ColorRampParams>,
    ) -> Result<CallToolResult, McpError> {
        match color_ramp(
            &params.base_color,
            params.steps,
            params.hue_shift_degrees,
            params.lightness_range,
        ) {
            Ok(colors) => tool_json(&serde_json::json!({ "colores": colors })),
            Err(message) => tool_error(message),
        }
    }
}
fn mode_label(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Rgba => "rgba",
        ColorMode::Grayscale => "gris",
        ColorMode::Indexed => "indexado",
    }
}

pub(super) fn rgb_of(value: &str) -> Result<Rgba, String> {
    let hex = value.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Color inválido. Usa #RGB, #RGBA, #RRGGBB o #RRGGBBAA".into());
    }
    let expanded = if hex.len() <= 4 {
        hex.chars().flat_map(|c| [c, c]).collect()
    } else {
        hex.to_owned()
    };
    let channel = |i: usize| u8::from_str_radix(&expanded[i..i + 2], 16).map_err(|e| e.to_string());
    Ok(Rgba::new(
        channel(0)?,
        channel(2)?,
        channel(4)?,
        if expanded.len() == 8 {
            channel(6)?
        } else {
            255
        },
    ))
}
fn color_ramp(
    base: &str,
    steps: u32,
    hue_shift: f64,
    lightness_range: f64,
) -> Result<Vec<String>, String> {
    if !(2..=16).contains(&steps) {
        return Err("La rampa necesita entre 2 y 16 pasos".to_string());
    }
    if !hue_shift.is_finite() {
        return Err("El desplazamiento de tono tiene que ser un número".to_string());
    }
    if !lightness_range.is_finite() || !(0.0..=1.0).contains(&lightness_range) {
        return Err("La amplitud de luminosidad debe estar entre 0 y 1".to_string());
    }
    let color = rgb_of(base)?;
    let (hue, lightness, saturation) = rgb_to_hls(color.r, color.g, color.b);
    let mid = f64::from(steps - 1) / 2.0;
    let mut colors = Vec::with_capacity(steps as usize);
    for index in 0..steps {
        let t = (f64::from(index) - mid) / f64::from(steps - 1);
        if t == 0.0 {
            colors.push(color.to_hex_compact());
            continue;
        }
        let next_h = (hue - t * (hue_shift / 360.0)).rem_euclid(1.0);
        let next_l = (lightness + t * lightness_range).clamp(0.0, 1.0);

        let (r, g, b) = hls_to_rgb(next_h, next_l, saturation);
        colors.push(Rgba::new(r, g, b, color.a).to_hex_compact());
    }
    Ok(colors)
}

fn rgb_to_hls(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let r = f64::from(r) / 255.0;
    let g = f64::from(g) / 255.0;
    let b = f64::from(b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, lightness, 0.0);
    }
    let range = max - min;
    let saturation = if lightness <= 0.5 {
        range / (max + min)
    } else {
        range / (2.0 - max - min)
    };
    // Misma convención que `colorsys.rgb_to_hls`: el tono sale en [0, 1).
    let hue = if r == max {
        (g - b) / range
    } else if g == max {
        2.0 + (b - r) / range
    } else {
        4.0 + (r - g) / range
    };
    ((hue / 6.0).rem_euclid(1.0), lightness, saturation)
}

fn hls_channel(m1: f64, m2: f64, mut hue: f64) -> f64 {
    hue = hue.rem_euclid(1.0);
    if hue < 1.0 / 6.0 {
        m1 + (m2 - m1) * hue * 6.0
    } else if hue < 0.5 {
        m2
    } else if hue < 2.0 / 3.0 {
        m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
    } else {
        m1
    }
}

fn hls_to_rgb(hue: f64, lightness: f64, saturation: f64) -> (u8, u8, u8) {
    let channel = |value: f64| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    if saturation <= f64::EPSILON {
        let gray = channel(lightness);
        return (gray, gray, gray);
    }
    let m2 = if lightness <= 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let m1 = 2.0 * lightness - m2;
    (
        channel(hls_channel(m1, m2, hue + 1.0 / 3.0)),
        channel(hls_channel(m1, m2, hue)),
        channel(hls_channel(m1, m2, hue - 1.0 / 3.0)),
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    fn luma(hex: &str) -> u32 {
        let color = rgb_of(hex).expect("hex");
        u32::from(color.r) + u32::from(color.g) + u32::from(color.b)
    }

    #[test]
    fn la_rampa_impar_conserva_el_color_central_y_aclara() {
        let colors = color_ramp("#FF0000", 5, 20.0, 0.5).unwrap();
        assert_eq!(colors.len(), 5);
        assert_eq!(colors[2], "#FF0000");
        assert!(luma(&colors[0]) < luma(&colors[4]));
        assert!(color_ramp("#FF0000", 1, 0.0, 0.5).is_err());
        assert!(color_ramp("#FF0000", 5, 0.0, 1.5).is_err());
        assert!(color_ramp("rojo", 4, 0.0, 0.5).is_err());
    }
}

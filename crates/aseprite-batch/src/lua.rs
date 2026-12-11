//! Literales Lua seguros y fragmentos reutilizables de búsqueda de capas,
//! normalización de *cels*, píxeles y color.

use std::path::{Component, Path};

use crate::error::BatchError;

/// Busca una capa por nombre exacto (BFS) o por ruta `grupo/hijo`.
pub const FIND_LAYER: &str = include_str!("lua/find_layer.lua");
/// Oculta todas las capas salvo el objetivo y los grupos que lo contienen.
pub const ISOLATE_LAYER: &str = include_str!("lua/isolate_layer.lua");
/// Expande un cel al tamaño del lienzo anclado en `(0, 0)`.
pub const NORMALIZE_CEL: &str = include_str!("lua/normalize_cel.lua");
/// `putPixel` que ignora coordenadas fuera de la imagen.
pub const PSET: &str = include_str!("lua/pset.lua");
/// Conversión RGB ↔ HSL en el propio script.
pub const HSL: &str = include_str!("lua/hsl.lua");

/// Rectángulo opcional para limitar un comando nativo de Aseprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaRegion {
    /// Columna izquierda, en píxeles del sprite.
    pub x: i32,
    /// Fila superior, en píxeles del sprite.
    pub y: i32,
    /// Ancho en píxeles.
    pub width: u32,
    /// Alto en píxeles.
    pub height: u32,
}

/// Escapa `value` para incrustarlo en un literal Lua entre comillas dobles.
///
/// Cubre barra invertida, comillas, saltos de línea y el resto de controles
/// ASCII. Los caracteres no ASCII se dejan en UTF-8, que es la codificación
/// del script temporal.
pub fn lua_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 32 || other == '\u{7f}' => {
                use std::fmt::Write;
                write!(out, "\\{code:03}", code = other as u32)
                    .expect("escribir en String no falla");
            }
            other => out.push(other),
        }
    }
    out
}

/// Envuelve `value` en un literal Lua entre comillas dobles ya escapado.
pub fn lua_quote(value: &str) -> String {
    format!("\"{}\"", lua_escape(value))
}

/// Rechaza rutas vacías o con un segmento `..`.
///
/// `foo..bar.aseprite` es un nombre válido y se acepta. Las rutas absolutas
/// también: esta función solo corta el *path traversal*.
pub fn validate_sprite_path(raw: &str) -> Result<(), BatchError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BatchError::EmptyPath);
    }
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(BatchError::PathTraversal {
            path: trimmed.to_string(),
        });
    }
    Ok(())
}

/// Fragmentos que necesitan las herramientas de dibujo por píxel.
pub fn drawing_prelude() -> String {
    format!("{FIND_LAYER}\n{NORMALIZE_CEL}\n{PSET}\n")
}

/// Envuelve `body` en `app.transaction` para que Aseprite lo deshaga como un solo paso.
pub fn wrap_in_transaction(body: &str) -> String {
    format!("app.transaction(function()\n{body}\nend)\n")
}

/// Prepara un `app.command.*` con frame, capa y selección opcionales.
///
/// `command_lua` se inserta tal cual dentro de la transacción: quien lo
/// construye debe escapar cualquier texto que venga del usuario. `layer_name`
/// sí se escapa aquí. El script activa el objetivo, ejecuta el comando,
/// guarda el sprite e imprime `OK`, o `ERROR:` si falta el sprite, el frame
/// o la capa.
pub fn wrap_native_command(
    command_lua: &str,
    layer_name: &str,
    frame_index: i32,
    region: Option<LuaRegion>,
) -> String {
    let layer = lua_escape(layer_name);
    let (select, deselect) = match region {
        Some(LuaRegion {
            x,
            y,
            width,
            height,
        }) => (
            format!("spr.selection = Selection(Rectangle({x}, {y}, {width}, {height}))\n"),
            "spr.selection:deselect()\n".to_string(),
        ),
        None => (String::new(), String::new()),
    };
    format!(
        "{FIND_LAYER}\n\
local spr = app.activeSprite\n\
if not spr then\n\
    print(\"ERROR:No hay un sprite activo\")\n\
    return\n\
end\n\
local idx = {frame_index}\n\
if idx < 1 or idx > #spr.frames then\n\
    print(\"ERROR:El frame está fuera de rango\")\n\
    return\n\
end\n\
app.activeFrame = spr.frames[idx]\n\
if \"{layer}\" ~= \"\" then\n\
    local target = find_layer(spr, \"{layer}\")\n\
    if not target then\n\
        print(\"ERROR:No se encontró la capa\")\n\
        return\n\
    end\n\
    app.activeLayer = target\n\
end\n\
{select}app.transaction(function()\n\
{command_lua}\n\
end)\n\
{deselect}spr:saveAs(spr.filename)\n\
print(\"OK\")\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapa_comillas_barras_y_controles_sin_romper_el_literal() {
        assert_eq!(lua_escape(r#"a"b\c"#), r#"a\"b\\c"#);
        assert_eq!(lua_escape("uno\ndos\r\0tres\t"), r"uno\ndos\r\0tres\t");
        assert_eq!(lua_escape("línea"), "línea");
        assert_eq!(lua_escape("\u{0001}2"), r"\0012");
        let quoted = lua_quote("di \"hola\"");
        assert_eq!(quoted, r#""di \"hola\"""#);
    }

    #[test]
    fn rechaza_traversal_y_acepta_puntos_en_el_nombre() {
        assert!(validate_sprite_path("arte/hero.aseprite").is_ok());
        assert!(validate_sprite_path("foo..bar.aseprite").is_ok());
        assert!(validate_sprite_path("C:/arte/hero.aseprite").is_ok());
        assert!(matches!(
            validate_sprite_path("   "),
            Err(BatchError::EmptyPath)
        ));
        assert!(matches!(
            validate_sprite_path("arte/../secreto.aseprite"),
            Err(BatchError::PathTraversal { .. })
        ));
        #[cfg(windows)]
        assert!(matches!(
            validate_sprite_path("..\\secreto.aseprite"),
            Err(BatchError::PathTraversal { .. })
        ));
    }

    #[test]
    fn la_transaccion_y_el_comando_nativo_dejan_el_texto_dentro_del_literal() {
        let body = wrap_in_transaction("pset(img, 0, 0, 1)");
        assert!(body.contains("app.transaction(function()"));
        assert!(body.contains("pset(img, 0, 0, 1)"));

        let evil = "\"); print(\"PWNED";
        let script = wrap_native_command(
            "app.command.InvertColor{ ui = false }",
            evil,
            2,
            Some(LuaRegion {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            }),
        );
        assert!(script.contains("find_layer"));
        assert!(script.contains("app.transaction(function()"));
        assert!(script.contains("app.command.InvertColor{ ui = false }"));
        assert!(script.contains("Rectangle(1, 2, 3, 4)"));
        assert!(script.contains("local idx = 2"));
        assert!(script.contains(r#"find_layer(spr, "\"); print(\"PWNED")"#));
        assert!(!script.contains("print(\"PWNED\")"));

        let sin_region = wrap_native_command("app.command.Undo{ ui = false }", "", 1, None);
        assert!(!sin_region.contains("Selection("));
        assert!(sin_region.contains("if \"\" ~= \"\""));
    }

    #[test]
    fn el_preludio_de_dibujo_incluye_los_tres_fragmentos() {
        let prelude = drawing_prelude();
        assert!(prelude.contains("local function find_layer"));
        assert!(prelude.contains("local function normalize_cel"));
        assert!(prelude.contains("local function pset"));
        assert!(ISOLATE_LAYER.contains("local function isolate_layer"));
        assert!(HSL.contains("local function hsl_to_rgb"));
    }

    #[tokio::test]
    async fn los_fragmentos_se_ejecutan_en_aseprite_si_esta_instalado() {
        let Ok(runner) = crate::AsepriteRunner::from_env() else {
            eprintln!("Aseprite no está disponible; se omite la prueba Lua real");
            return;
        };

        for sample in ["simple", "a\"b\\c", "línea\n\r\0\t", "\u{0001}2"] {
            let (len, sum) = checksum(sample);
            let script = format!(
                "local v = {}\nlocal n = 0\nfor i = 1, #v do\n  n = (n * 131 + string.byte(v, i)) % 1000003\nend\nprint('LEN:' .. #v .. ' SUM:' .. n)\n",
                lua_quote(sample)
            );
            let out = runner
                .execute_script(&script, None)
                .await
                .expect("literal Lua");
            let expected = format!("LEN:{len} SUM:{sum}");
            assert!(
                out.stdout.contains(&expected),
                "literal {sample:?} produjo {}",
                out.stdout
            );
        }

        let script = snippet_selftest();
        let out = runner
            .execute_script(&script, None)
            .await
            .expect("fragmentos Lua");
        assert!(
            out.stdout.contains("SNIPPETS_OK"),
            "salida inesperada: {}",
            out.stdout
        );
    }

    fn snippet_selftest() -> String {
        format!(
            "{FIND_LAYER}\n{ISOLATE_LAYER}\n{NORMALIZE_CEL}\n{PSET}\n{HSL}\n{}",
            include_str!("lua/selftest.lua")
        )
    }

    fn checksum(value: &str) -> (usize, u32) {
        let bytes = value.as_bytes();
        let mut sum = 0u32;
        for byte in bytes {
            sum = (sum.wrapping_mul(131).wrapping_add(u32::from(*byte))) % 1_000_003;
        }
        (bytes.len(), sum)
    }
}

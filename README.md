# aseprite-mcp

Servidor MCP en Rust para crear, inspeccionar y animar cualquier tipo de pixel art en Aseprite desde un IDE o una terminal. Servirá para ilustraciones, personajes, iconos, escenarios, mosaicos, efectos y obras abstractas, entre otros trabajos.

**La dirección artística pertenece a cada proyecto.** El MCP no impondrá estética, orientación, perspectiva, resolución, paleta, proporciones ni nivel de detalle. Solo analizará el estilo de una imagen de referencia cuando lo pidas expresamente.

**Estado actual · Desarrollo de v0.1.0.** El servidor MCP ofrece once consultas de solo lectura. Funciona sin Aseprite instalado. La edición, los archivos de diseño, los respaldos y los siete comandos están previstos para fases posteriores.

## Probar el servidor local

Con Rust estable (mínimo 1.88), ejecuta desde la raíz del repositorio

```sh
cargo test --workspace --locked
cargo build --release --locked -p aseprite-mcp
```

En un cliente MCP con transporte `stdio`, usa la ruta absoluta a `target/release/aseprite-mcp` (en Windows, `target\release\aseprite-mcp.exe`) sin argumentos. El cliente inicia el proceso y envía las solicitudes JSON-RPC. La ayuda `--help` se imprime en la salida de diagnóstico.

| Consulta | Herramientas disponibles |
| --- | --- |
| Capas, tiempos y píxeles | `get_sprite_info`, `read_pixels`, `view_sprite` |
| Color y patrones de píxeles | `get_palette`, `color_stats`, `lint_sprite`, `generate_color_ramp` |
| Fotogramas y vínculos | `compare_frames`, `audit_animation` |
| Mapas y pivotes | `get_tilemap`, `list_slices` |

Por ejemplo, llama a `read_pixels` con `{"filename":"puerto.aseprite","frame":1,"region":"3,4","format":"rgba"}` para consultar un píxel. Las rutas relativas parten del directorio de trabajo del proceso. Se admiten archivos `.aseprite` y `.ase` sin segmentos `..`. Las vistas PNG vuelven al cliente en memoria. `view_sprite` rechaza `output_filename`.

Para calcular una rampa indica `base_color`, `steps` (2 a 16), `hue_shift_degrees` y `lightness_range` (0 a 1). La herramienta conserva la saturación y el canal alfa del color base. El resultado no modifica ninguna paleta.

## Cómo se trabajará

El servidor lee los sprites guardados en memoria. Usará Aseprite en modo `--batch` para dibujar sobre capas y fotogramas editables.

Cada sprite tendrá un archivo gemelo, por ejemplo `puerto.design.md` junto a `puerto.aseprite`. Podrás definir allí sus decisiones particulares y enlazar un archivo general opcional, como `master-archipielago.design.md`, para compartir el estilo con otros trabajos del proyecto.

Antes de cada cambio gestionado, el servidor guardará en disco el estado anterior. Al revertir se recuperarán juntos el dibujo y su ficha. Una edición manual posterior quedará protegida.

## Siete comandos independientes

- **Ilustración o mosaico** — `/boceto` → `/acabado` → `/validar`.
- **Animación articulada desde cero** — `/espinas` → `/boceto` → `/poses` → `/transicion` → `/acabado` → `/validar-animacion`.
- **Dibujo existente** — podrás añadir huesos con `/espinas`, retocar un detalle con `/acabado` o ir directamente a una validación.

El orden es orientativo. Cada comando se invocará por separado. Las dos validaciones serán de solo lectura.

- [Comandos y ejemplos](docs/comandos.md)
- [Archivos gemelos, maestros y restauración](docs/archivos-gemelos.md)
- [Arquitectura y límites del servidor](docs/arquitectura.md)
- [Cómo contribuir](CONTRIBUTING.md)

## Créditos y licencia

La implementación original en Rust de Edwardg-137 se inspiró en el flujo artístico de [aseprite-mcp de Divyansh Singh](https://github.com/divyansh0x59/aseprite-mcp). El diseño de archivos gemelos toma como referencia [krita-assistant-mcp](https://github.com/Edwardg-137/krita-assistant-mcp), de Jorge Eduardo González Martínez.

Distribuido bajo la [licencia MIT](LICENSE).

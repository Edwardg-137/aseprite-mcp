# aseprite-mcp

![Banner de aseprite-mcp](assets/aseprite-mcp/banner.png)

Servidor MCP en Rust para crear, inspeccionar y editar cualquier tipo de pixel art en Aseprite desde un IDE o una terminal. Sirve para ilustraciones, personajes, iconos, escenarios, mosaicos, efectos y obras abstractas, entre otros trabajos.

**La dirección artística pertenece a cada proyecto.** El MCP no impondrá estética, orientación, perspectiva, resolución, paleta, proporciones ni nivel de detalle. Solo analizará el estilo de una imagen de referencia cuando lo pidas expresamente.

La rama `main` ofrece 70 herramientas y siete prompts independientes. Puedes inspeccionar sprites, exportar, copiar, consultar diseños, comparar y restaurar respaldos, y reordenar fotogramas sin Aseprite instalado. Las operaciones de dibujo y la transferencia de celdas usan Aseprite.

## Instalación rápida

Descarga el ZIP de [v0.1.0](https://github.com/Edwardg-137/aseprite-mcp/releases/tag/v0.1.0) y extráelo en la carpeta donde quieras conservar el servidor. El ejecutable viene listo para usar.

El ZIP de v0.1.0 incluye 67 herramientas. Para usar las tres nuevas, [compila desde `main`](docs/instalacion.md#elegir-el-binario).

- [Windows x64](https://github.com/Edwardg-137/aseprite-mcp/releases/download/v0.1.0/aseprite-mcp-v0.1.0-x86_64-pc-windows-msvc.zip)
- [Linux x64](https://github.com/Edwardg-137/aseprite-mcp/releases/download/v0.1.0/aseprite-mcp-v0.1.0-x86_64-unknown-linux-gnu.zip)
- [macOS Apple Silicon](https://github.com/Edwardg-137/aseprite-mcp/releases/download/v0.1.0/aseprite-mcp-v0.1.0-aarch64-apple-darwin.zip)

### Codex

Registra el servidor con la ruta absoluta al ejecutable extraído. Usa el comando de tu sistema.

```powershell
# Windows
codex mcp add aseprite -- "C:/Herramientas/aseprite-mcp/aseprite-mcp.exe"
```

```sh
# Linux o macOS
chmod +x /ruta/a/aseprite-mcp/aseprite-mcp
codex mcp add aseprite -- /ruta/a/aseprite-mcp/aseprite-mcp
```

Comprueba el registro con `codex mcp list` y abre una nueva sesión de Codex. Para dibujar o editar, instala Aseprite y déjalo en `PATH` o [indica su ruta al registrar el servidor](docs/instalacion.md#codex-con-aseprite).

### Otros CLI e IDE

Añade un servidor MCP local de tipo `stdio`. En `command` pon la ruta absoluta al ejecutable que extrajiste y deja `args` vacío. Si Aseprite está fuera de `PATH`, configura `ASEPRITE_PATH` con su ruta absoluta en el entorno del servidor.

[Configuración JSON, compilación desde el código, primera prueba y migración](docs/instalacion.md)

## Herramientas

| Función | Herramientas disponibles |
| --- | --- |
| Capas, tiempos y píxeles | `get_sprite_info`, `read_pixels`, `view_sprite` |
| Color y patrones de píxeles | `get_palette`, `color_stats`, `lint_sprite`, `generate_color_ramp` |
| Fotogramas y vínculos | `compare_frames`, `audit_animation` |
| Línea de tiempo y etiquetas | `add_frames`, `delete_frames`, `set_frame_duration`, `duplicate_frames`, `copy_frames`, `reorder_frames`, `set_tag` |
| Celdas y poses | `place_cel`, `offset_cels`, `tween_cels`, `oscillate_cels`, `transfer_cels` |
| Mapas y pivotes | `create_tilemap`, `edit_tiles`, `get_tilemap`, `set_slice`, `list_slices` |
| Diseño del trabajo o del proyecto | `read_design`, `update_design` |
| Lienzos | `create_canvas`, `copy_sprite` |
| Capas y grupos | `add_layer`, `add_group`, `delete_layer`, `rename_layer`, `duplicate_layer`, `reorder_layer`, `set_layer_props`, `merge_layers` |
| Dibujo | `draw_pixels`, `draw_rows`, `draw_line`, `draw_path`, `draw_rect`, `draw_ellipse`, `draw_polygon`, `fill_area`, `draw_gradient`, `draw_iso_box`, `draw_text` |
| Transformaciones | `move_region`, `copy_region`, `erase_region`, `flip`, `rotate`, `resize_canvas`, `crop_canvas` |
| Paleta y filtros | `set_palette`, `quantize_palette`, `replace_color`, `outline`, `dither`, `adjust_color`, `apply_convolution` |
| Importación y exportación | `import_layer`, `export_sprite`, `export_sheet` |
| Lua de confianza | `run_lua_script` |
| Historial persistente | `list_snapshots`, `compare_snapshot`, `revert_snapshot` |

Por ejemplo, llama a `read_pixels` con `{"filename":"puerto.aseprite","frame":1,"region":"3,4","format":"rgba"}` para consultar un píxel. Las rutas relativas parten del directorio de trabajo del proceso. Se admiten archivos `.aseprite` y `.ase` sin segmentos `..`. Las vistas PNG vuelven al cliente en memoria. `view_sprite` guarda una copia si indicas `output_filename`.

Para calcular una rampa indica `base_color`, `steps` (2 a 16), `hue_shift_degrees` y `lightness_range` (0 a 1). La herramienta conserva la saturación y el canal alfa del color base. El resultado no modifica ninguna paleta.

## Edición

`create_canvas` recibe por ejemplo `{"filename":"puerto.aseprite","width":48,"height":64}`. Para copiar sus bytes usa `copy_sprite` con `filename` y `output_filename`. Ambos requieren `overwrite: true` si ya existe el sprite de destino. Cada operación genera o actualiza el gemelo con los datos medidos, el registro y el identificador del respaldo.

Para una guía independiente crea un grupo con `group_name`, después una capa con `layer_name` y `group`. Usa `set_layer_props` con `layer` y `visible: false` para ocultarla. La posición 1 es el fondo de la pila. Las rutas ambiguas o las acciones que romperían los vínculos de la estructura se rechazan.

Indica `layer` cuando haya varias capas de imagen. El primer `frame` es 1. Los colores se escriben como `#RGB`, `#RRGGBB` o `#RRGGBBAA`. En modo indexado se exigen colores presentes en la paleta. En gris se requieren canales iguales. `region` recorta el dibujo a `x,y,ancho,alto`. Las coordenadas del dibujo deben caber en el lienzo. Una celda compartida, bloqueada o con contenido fuera del lienzo detiene la edición. Por ejemplo, `draw_line` acepta `{"filename":"puerto.aseprite","x1":3,"y1":4,"x2":15,"y2":8,"color":"#176789","thickness":1}`.

Para mover o copiar indica `x`, `y`, `width`, `height`, `dest_x` y `dest_y`. El destino conserva los píxeles bajo las transparencias. `flip` y `rotate` operan dentro de `region` o en el lienzo de la celda. Los giros de 90 y 270 grados necesitan una región cuadrada. `resize_canvas` escala el sprite completo y `crop_canvas` lo recorta. Ambos se detienen ante estructuras, slices, capas protegidas o mapas.

`set_palette` recibe `colors` con hasta 256 colores explícitos. `confirm_global: true` autoriza un cambio de paleta indexada, una conversión de modo o una extracción global (`quantize_palette` con `action: "extract"` y `max_colors`). No se eligen paletas por defecto. `snap` aproxima los píxeles de la capa y región a la paleta actual. Los filtros locales conservan la paleta. Las convoluciones disponibles son `blur-3x3`, `sharpen-3x3`, `edges-find` y `misc-emboss`.

**Lua libre tiene acceso al sistema.** Usa `run_lua_script` solo con código de confianza. Requiere `filename` de un sprite existente y `script` de hasta 65 536 bytes. `spr` y `app.activeSprite` apuntan a la copia temporal. El servidor la guarda al terminar. Los efectos externos, incluidos los accesos a rutas escritas dentro del código, quedan fuera del respaldo. No pases rutas de originales a Lua.

## Animación, mapas y salidas

Los rangos de fotogramas son inclusivos. Usa `set_frame_duration` para cambiar tiempos sin editar celdas. `tween_cels` rellena los intermedios y conserva las claves. Para aplicar una pose desde la estructura del gemelo, pasa `frame` y `bone_rotations` con los giros locales en grados a `place_cel`, por ejemplo `{"filename":"lampara.aseprite","frame":5,"bone_rotations":{"brazo":30}}`. Las capas vinculadas a los huesos afectados se editan en una transacción desde el fotograma de referencia. La variante con `layer` permite colocar una celda sin estructura. Los vínculos entre celdas se comprueban antes de editar.

`reorder_frames` recibe `start_frame`, `end_frame` y `target_frame`. El destino es la posición del primer fotograma del bloque en el orden final. Para mover F3–F5 al inicio usa `{"filename":"lampara.aseprite","start_frame":3,"end_frame":5,"target_frame":1}`. Conserva las duraciones y los grupos de celdas vinculadas. Rechaza un movimiento que divida una etiqueta. [Límites de la operación](docs/arquitectura.md#alcance-de-una-edición)

`transfer_cels` copia de `source_filename` y `source_layer` a una capa `target_layer` existente del sprite `filename`. El rango `start_frame` a `end_frame` se coloca a partir de `target_frame`, en fotogramas existentes. Conserva la posición y opacidad de las celdas y deja intactos los fotogramas de destino que correspondan a huecos en el origen. Usa `overwrite: true` si autorizas sustituir celdas ocupadas. Los sprites deben compartir modo de color y, en modo indexado, paleta e índice transparente.

`create_tilemap` crea una capa de mapa. `edit_tiles` usa `kind: "paint"` para pintar un mosaico del tileset, o `kind: "place"` para colocar índices en el mapa. El índice 0 vacía una posición. Si el mosaico pintado se usa fuera de la capa y el rango elegidos, la herramienta indica dónde se utiliza. `set_slice` crea o edita la clave del primer fotograma y admite centro de nueve parches y pivote.

`import_layer` lee `image` (PNG o GIF) y la coloca en la capa indicada por `layer`, desde `frame` y la posición `x`, `y`. Para sustituir celdas añade `overwrite: true`. Para incorporar fotogramas nuevos añade `extend_frames: true`.

`export_sprite` recibe `output` para un PNG o GIF. `export_sheet` admite un PNG con un JSON opcional en `data`. Las exportaciones excluyen la guía declarada en el gemelo y la vista de trabajo la muestra según la visibilidad del sprite. Los GIF guardan los tiempos con precisión de 10 ms. Todas las salidas de una llamada van a un mismo directorio existente. Las sustituciones requieren `overwrite: true` y el resultado devuelve `history_filename` para consultar o restaurar ese respaldo por separado. [Historial de derivados](docs/archivos-gemelos.md#derivados)

## Diseños y respaldos

Llama a `read_design` con `{"filename":"puerto.aseprite"}` para consultar el gemelo y los datos medidos. Si aún no hay ficha, la consulta deja la carpeta intacta.

Para guardar una decisión explícita, `update_design` acepta, por ejemplo, `{"filename":"puerto.aseprite","changes":{"style":{"contorno":"sin contorno"}}}`. Crea o actualiza `puerto.design.md`, conserva el sprite y devuelve el identificador del respaldo. Cada trabajo puede enlazar un maestro local opcional. En la [guía de diseños](docs/archivos-gemelos.md) se explica cómo hacerlo y cómo recuperar versiones con `list_snapshots` y `revert_snapshot`.

Antes de restaurar, pasa a `compare_snapshot` el `filename` del sprite o su gemelo y el `snapshot_id` de `list_snapshots`. La comparación muestra cambios visibles por fotograma, duraciones, metadatos y campos del gemelo, sin escribir archivos.

Las escrituras requieren una carpeta de confianza con permisos para crear `.aseprite-backups/`. Los cambios abiertos en el editor deben guardarse antes de trabajar con el servidor.

## Siete comandos independientes

- **Ilustración o mosaico** — `/boceto` → `/acabado` → `/validar`.
- **Animación articulada desde cero** — `/espinas` → `/boceto` → `/poses` → `/transicion` → `/acabado` → `/validar-animacion`.
- **Dibujo existente** — puedes añadir huesos con `/espinas`, retocar un detalle con `/acabado` o ir directamente a una validación.

El orden es orientativo. Puedes empezar por `/poses` en una figura articulada. El prompt incluye el método de `/espinas` para completar la estructura inicial si falta y usar la guía de cada clave. Cada comando se invoca por separado como prompt MCP (sin la barra inicial) y obtener sus instrucciones no modifica archivos. Las dos validaciones son de solo lectura.

- [Comandos y ejemplos](docs/comandos.md)
- [Archivos gemelos, maestros y restauración](docs/archivos-gemelos.md)
- [Arquitectura y límites del servidor](docs/arquitectura.md)
- [Cómo contribuir](CONTRIBUTING.md)

## Ejemplo · Rata poseída

La rata toma impulso, salta a la roca, se aferra y estalla. La etiqueta `explosion` reúne 22 fotogramas en 1,86 s sobre un lienzo de 304 × 180 px. El GIF se exportó a 2× con `export_sprite`.

![Rata poseída. Animación de 22 fotogramas desde el reposo hasta el estallido.](assets/ejemplo/rata-poseida.gif)

| Comando | Qué muestra la captura |
| --- | --- |
| `/boceto` | Las masas de la rata y la roca dejan espacio para el salto. [Ver captura](assets/ejemplo/boceto.png) |
| `/acabado` | El acercamiento de F1 muestra el pelaje gris, las fisuras rojas y el reflejo del ojo. [Ver captura](assets/ejemplo/acabado.png) |
| `/validar` | La revisión de F1 confirmó el apoyo de las patas y el reflejo del ojo tras centrarlo en una edición separada. [Ver captura](assets/ejemplo/validar.png) |
| `/espinas` | La guía marca la pelvis, la columna, las patas y la cola sobre la silueta. [Ver captura](assets/ejemplo/espinas.png) |
| `/poses` | La última vista del agarre muestra el apoyo de las garras y el avance del brillo de F11 a F15. [Ver captura](assets/ejemplo/poses.png) |
| `/transicion` | La hoja tras los ajustes recorre el barrido del salto, el agarre, el estallido y la dispersión. [Ver captura](assets/ejemplo/transicion.png) |
| `/validar-animacion` | La revisión del sprite final comprobó los 22 fotogramas. La roca conserva su posición y cambia en cinco cuadros durante y después del estallido. F22 muestra las marcas que deja el efecto. [Ver captura de la revisión final](assets/ejemplo/validar-animacion.png) |

## Créditos y licencia

La implementación original en Rust de Edwardg-137 se inspiró en el flujo artístico de [aseprite-mcp de Divyansh Singh](https://github.com/divyansh0x59/aseprite-mcp). El diseño de archivos gemelos toma como referencia [krita-assistant-mcp](https://github.com/Edwardg-137/krita-assistant-mcp), de Jorge Eduardo González Martínez.

Distribuido bajo la [licencia MIT](LICENSE).

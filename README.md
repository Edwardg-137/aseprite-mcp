# aseprite-mcp

Servidor MCP en Rust para crear, inspeccionar y animar pixel art en Aseprite desde un IDE o una terminal.

**Estado actual · Planificación.** Este repositorio contiene el diseño de la primera versión, `v0.1.0`. Aún no hay código, instalador ni binarios disponibles.

## Cómo se trabajará

El cliente se comunicará con un único ejecutable por `stdio`. El servidor leerá los sprites en memoria y usará Aseprite en modo `--batch` para dibujar sobre capas y fotogramas editables.

Cada sprite tendrá un archivo Markdown junto a él. Por ejemplo, `zarek-idle.design.md` guardará las decisiones de `zarek-idle.aseprite`. Podrá enlazar `master-zarek.design.md` para compartir la identidad y la paleta con otras animaciones.

Antes de cada cambio gestionado, el servidor guardará en disco el estado anterior. Al revertir se recuperarán juntos el dibujo y su ficha. Una edición manual posterior quedará protegida.

## Recorrido sugerido

`/boceto` → `/espinas` → `/validar` → `/poses` → `/transicion` → `/validar-animacion`

Cada comando se invocará por separado. Para revisar un sprite existente se podrá empezar directamente por una validación.

- [Comandos y ejemplos](docs/comandos.md)
- [Archivos gemelos, maestros y restauración](docs/archivos-gemelos.md)
- [Arquitectura y límites del servidor](docs/arquitectura.md)
- [Cómo contribuir](CONTRIBUTING.md)

## Créditos y licencia

La implementación original en Rust de Edwardg-137 se inspiró en el flujo artístico de [aseprite-mcp de Divyansh Singh](https://github.com/divyansh0x59/aseprite-mcp). El diseño de archivos gemelos toma como referencia [krita-assistant-mcp](https://github.com/Edwardg-137/krita-assistant-mcp), de Jorge Eduardo González Martínez.

Distribuido bajo la [licencia MIT](LICENSE).

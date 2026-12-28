# aseprite-mcp

Servidor MCP en Rust para crear, inspeccionar y animar cualquier tipo de pixel art en Aseprite desde un IDE o una terminal. Servirá para ilustraciones, personajes, iconos, escenarios, mosaicos, efectos y obras abstractas, entre otros trabajos.

**La dirección artística pertenece a cada proyecto.** El MCP no impondrá estética, orientación, perspectiva, resolución, paleta, proporciones ni nivel de detalle. Solo analizará el estilo de una imagen de referencia cuando lo pidas expresamente.

**Estado actual · Desarrollo de v0.1.0.** La biblioteca `aseprite-format` lee y compone sprites en memoria, analiza píxeles y genera hojas de contacto PNG. Las pruebas usan datos sintéticos y funcionan sin Aseprite. El servidor MCP está previsto para la siguiente fase.

Con Rust estable (mínimo 1.88), ejecuta `cargo test --workspace` desde la raíz del repositorio para comprobar el lector.

## Cómo se trabajará

El cliente se comunicará con un único ejecutable por `stdio`. El servidor leerá los sprites en memoria y usará Aseprite en modo `--batch` para dibujar sobre capas y fotogramas editables.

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

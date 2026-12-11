# aseprite-mcp

Servidor **Model Context Protocol (MCP)** en **Rust** para creación, análisis y animación de Pixel Art con [Aseprite](https://www.aseprite.org/), diseñado como un único ejecutable multiplataforma con motor de lectura binaria en memoria y entorno visual opcional (**Live Studio**).

## Características Principales

- **Motor Híbrido (Rust en memoria + Aseprite CLI):** Decodificación directa del formato binario `.aseprite` (`0xA5E0`), composición RGBA de capas/grupos/tilemaps, hojas de contacto (`view_sprite`), métricas de color y auditorías de calidad en milisegundos sin abrir procesos externos para tareas de lectura.
- **Ejecución Transaccional Segura:** Mutaciones de dibujo, animación y filtros nativos sobre `aseprite --batch` con serialización por archivo, control de tiempos de espera y capturas de estado (*snapshots*) reversibles.
- **Pureza `stdio` y Modo Headless por Defecto:** Compatible con cualquier IDE o CLI que soporte MCP sobre `stdio` (`stdout` reservado estrictamente a JSON-RPC; registros dirigidos a `stderr`), con **0 % de sobrecarga visual** mientras no se solicite la interfaz.
- **Live Studio y Editor Visual de Knowledge (Bajo Demanda):** Visor web local integrado en el propio binario para observar trazos en tiempo real, inspeccionar diferencias Antes/Después, restaurar *snapshots* y editar *skills*, *briefs* y referencias multimedia en Markdown.
- **Catálogo MCP Consolidado:** Herramientas unificadas con parámetros de ámbito consistentes (`layer`, `frame`, `region`) para reducir el consumo de contexto del modelo sin sacrificar capacidades artísticas.

## Estructura del Workspace

```text
aseprite-mcp/
├── Cargo.toml
├── LICENSE
├── README.md
├── crates/
│   ├── aseprite-format/      # Parser binario .aseprite, compositor RGBA, lints y hojas de contacto
│   ├── aseprite-batch/       # Generador Lua seguro, cola por archivo, snapshots y ejecución --batch
│   ├── aseprite-knowledge/   # Motor Markdown + frontmatter, grafo wiki-links y referencias multimedia
│   └── aseprite-mcp/         # Binario principal: servidor MCP (stdio) + servidor Live Studio
└── ui/                       # Aplicación web ligera del Live Studio y Editor de Knowledge
```

## Estado de Desarrollo

- [x] **Fase 1:** Estructura del workspace, lector/compositor nativo `.aseprite` en memoria y herramientas MCP de inspección y calidad *(en progreso)*.
- [ ] **Fase 2:** Motor transaccional Lua (`aseprite --batch`), gestor de *snapshots* y catálogo consolidado de creación y animación.
- [ ] **Fase 3:** Motor de *Knowledge* en Markdown y referencias multimedia (`view_reference`).
- [ ] **Fase 4:** Interfaz web **Live Studio** embebida y Editor Visual de *Knowledge*.
- [ ] **Fase 5:** Pipeline CI/CD multiplataforma y lanzamiento `v0.1.0`.

## Requisitos

- **Rust** (Edición 2024 / toolchain estable reciente) para compilar desde el código fuente.
- **Aseprite** accesible en `PATH` o mediante la variable de entorno `ASEPRITE_PATH` para las herramientas de dibujo, edición y filtros nativos (las herramientas de inspección y lectura binaria funcionan directamente en memoria).

## Compilación y Pruebas

```bash
cargo build --release
cargo test --workspace
```

## Reconocimientos

Este proyecto es una implementación independiente desde cero en Rust inspirada en el flujo artístico y sistema de *Knowledge* del proyecto open source [`aseprite-mcp`](https://github.com/divyansh0x59/aseprite-mcp) creado originalmente en Python por Divyansh Singh bajo licencia MIT.

## Licencia

Distribuido bajo la licencia [MIT](./LICENSE).

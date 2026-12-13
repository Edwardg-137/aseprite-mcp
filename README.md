# aseprite-mcp

Servidor **Model Context Protocol (MCP)** en **Rust** para creación, análisis y animación de Pixel Art con [Aseprite](https://www.aseprite.org/), diseñado como un único ejecutable multiplataforma con motor de lectura binaria en memoria y entorno visual opcional (**Live Studio**).

## Características Principales

- **Motor Híbrido (Rust en memoria + Aseprite CLI):** Decodificación directa del formato binario `.aseprite` (`0xA5E0`), composición RGBA de capas/grupos/tilemaps, hojas de contacto (`view_sprite`), métricas de color y auditorías de calidad en milisegundos sin abrir procesos externos para tareas de lectura.
- **Ejecución Transaccional Segura:** Mutaciones de dibujo, animación y filtros nativos sobre `aseprite --batch` con serialización por archivo, control de tiempos de espera y capturas de estado (*snapshots*) reversibles.
- **Pureza `stdio` y Modo Headless por Defecto:** Compatible con cualquier IDE o CLI que soporte MCP sobre `stdio` (`stdout` reservado estrictamente a JSON-RPC; registros dirigidos a `stderr`), con **0 % de sobrecarga visual** mientras no se solicite la interfaz.
- **Live Studio y Editor Visual de Knowledge (Bajo Demanda):** Visor web local compilado dentro del binario para observar trazos en tiempo real, inspeccionar diferencias Antes/Después, restaurar *snapshots* y editar *skills*, *briefs* y referencias multimedia en Markdown.
- **Catálogo MCP Consolidado:** Herramientas unificadas con parámetros de ámbito consistentes (`layer`, `frame`, `region`) para reducir el consumo de contexto del modelo sin sacrificar capacidades artísticas.

## Estructura del Workspace

```text
aseprite-mcp/
├── Cargo.toml
├── LICENSE
├── README.md
├── docs/conocimiento.md      # Cómo crear skills, guías y referencias
├── crates/
│   ├── aseprite-format/      # Parser binario .aseprite, compositor RGBA, lints y hojas de contacto
│   ├── aseprite-batch/       # Generador Lua seguro, cola por archivo, snapshots y ejecución --batch
│   ├── aseprite-knowledge/   # Motor Markdown + frontmatter, grafo wiki-links y referencias multimedia
│   └── aseprite-mcp/         # Binario principal: servidor MCP (stdio) + Live Studio embebido
└── .github/workflows/ci.yml  # Tests, clippy y binarios de release
```

## Estado de Desarrollo

- [x] **Fase 1:** Estructura del workspace, lector/compositor nativo `.aseprite` en memoria y herramientas MCP de inspección y calidad.
- [ ] **Fase 2:** Motor transaccional Lua (`aseprite --batch`), gestor de *snapshots* y catálogo consolidado de creación y animación.
- [ ] **Fase 3:** Motor de *Knowledge* en Markdown y referencias multimedia (`view_reference`).
- [ ] **Fase 4:** Interfaz web **Live Studio** embebida y Editor Visual de *Knowledge*.
- [ ] **Fase 5:** Pipeline CI/CD multiplataforma y lanzamiento `v0.1.0`.

## Requisitos

- **Rust** (Edición 2024 / toolchain estable reciente) para compilar desde el código fuente.
- **Aseprite** accesible en `PATH` o mediante la variable de entorno `ASEPRITE_PATH` para las herramientas de dibujo, edición y filtros nativos (las herramientas de inspección y lectura binaria funcionan directamente en memoria).
- **ffmpeg** en `PATH` o en `FFMPEG_PATH` solo si vas a inspeccionar un vídeo con `view_reference`.

## Modos

El mismo binario incluye la página de Live Studio.

| Modo | Cómo se arranca | Qué hace |
| :--- | :--- | :--- |
| Headless | `aseprite-mcp` | Solo MCP por `stdio`. `stdout` es el protocolo; el diagnóstico va a `stderr`. |
| MCP y estudio | `aseprite-mcp --ui` o `ASEPRITE_UI=1` | MCP por `stdio` y Live Studio en `127.0.0.1:8420`. Si el puerto está ocupado, prueba los 32 siguientes. Si no puede abrir el puerto, la sesión MCP sigue. No abre el navegador. |
| Estudio | `aseprite-mcp studio` | Abre el navegador con el lienzo y el editor de Knowledge, y espera a Ctrl+C. |

`--port` elige el puerto preferido (`ASEPRITE_UI_PORT` en el modo con `--ui`). La herramienta `studio_control` con `action=open` levanta el estudio desde una sesión ya abierta; `action=status` solo dice si está activo.

## Variables

| Variable | Uso |
| :--- | :--- |
| `ASEPRITE_PATH` | Ejecutable de Aseprite. Si falta, se busca en `PATH`. |
| `ASEPRITE_TIMEOUT_SECONDS` | Tope de cada proceso de Aseprite. Por defecto 60. |
| `ASEPRITE_SNAPSHOT_LIMIT` | Snapshots que se conservan por archivo. Por defecto 30. `0` desactiva el historial. |
| `ASEPRITE_KNOWLEDGE_DIR` | Carpeta de skills y guías. Si falta, se usa la del repositorio git o `~/.aseprite-mcp/knowledge`. |
| `ASEPRITE_UI` | `1` equivale a `--ui`. |
| `FFMPEG_PATH` | Ejecutable de ffmpeg para referencias de vídeo. |

## Configuración en un IDE o CLI

Cualquier cliente MCP que lance un proceso por `stdio` sirve. En Cursor, el servidor se declara así (la ruta del comando es la del binario si no está en `PATH`):

```json
{
  "mcpServers": {
    "aseprite": {
      "command": "aseprite-mcp",
      "env": {
        "ASEPRITE_PATH": "/ruta/a/aseprite"
      }
    }
  }
}
```

Para ver el lienzo durante la sesión, añade `"ASEPRITE_UI": "1"`.

## Knowledge

La guía para crear skills, guías de proyecto y referencias está en [docs/conocimiento.md](docs/conocimiento.md).

## Compilación y pruebas

```bash
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Al publicar una etiqueta `v*`, el workflow de GitHub Actions compila el binario en Linux, Windows y macOS y lo adjunta al release.

## Reconocimientos

Este proyecto es una implementación independiente desde cero en Rust inspirada en el flujo artístico y sistema de *Knowledge* del proyecto open source [`aseprite-mcp`](https://github.com/divyansh0x59/aseprite-mcp) creado originalmente en Python por Divyansh Singh bajo licencia MIT.

## Licencia

Distribuido bajo la licencia [MIT](./LICENSE).

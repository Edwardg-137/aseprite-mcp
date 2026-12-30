# Cómo contribuir

Describe las funciones previstas en futuro y distingue las pruebas planificadas de las ejecutadas.

## Convenciones

- Rama principal `main`. Un cambio comprobable por commit, con el asunto en español, en infinitivo y sin punto final.
- Usa `feat:` para capacidades, `fix:` para correcciones, `docs:` para documentación y `chore:` para mantenimiento. Ejemplo de asunto válido — `docs: definir la restauración del sprite y su gemelo`.
- Escribe en español la documentación, los comentarios, los diagnósticos y los nombres de los comandos artísticos. Escribe en inglés los textos que guían al modelo por MCP, incluidos los prompts, las instrucciones del servidor, las descripciones de herramientas y la ayuda de sus argumentos, también en esquemas anidados. Conserva en inglés los identificadores de Rust, las herramientas MCP y sus parámetros.
- Guarda texto UTF-8 con finales LF. Conserva la licencia MIT, sus avisos y la autoría real de las contribuciones.

## Criterio artístico

El proyecto admite cualquier tipo de pixel art. Documenta cuándo resulta útil una técnica y cuándo conviene omitirla. Los ejemplos, las convenciones de un tutorial y las preferencias del autor no se convertirán en valores predeterminados ni en criterios universales de validación.

Al cambiar un comando, comprueba dos proyectos con decisiones visuales opuestas y un caso sin estilo definido. Incluye una referencia adjunta sin petición de análisis y otra con una petición limitada a un rasgo. Comprueba que haya aislamiento entre proyectos y que el archivo general solo cambie por solicitud expresa.

## Revisión

Revisa los enlaces relativos, los nombres de comandos y la coherencia de los ejemplos. Ejecuta `git diff --cached --check` antes de confirmar. Excluye planes internos, archivos de trabajo, respaldos, secretos y ajustes personales. Usa ejemplos sintéticos en las pruebas.

Cada cambio de comportamiento incluye una prueba y actualiza sus consumidores, esquemas y documentación. El workspace usa Rust estable, edición 2024 y mínimo 1.88. Comprueba los cambios en Linux, Windows y macOS según la disponibilidad de cada plataforma.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo +stable test --workspace --locked
cargo +1.88.0 test --workspace --locked
cargo build --release --locked -p aseprite-mcp
```

Las pruebas de lectura y las simuladas deben funcionar sin Aseprite instalado. Identifica por separado las pruebas que usaron el ejecutable real y las que se omitieron. Las pruebas de escritura solo usan archivos desechables.

## Pruebas con Aseprite

Configura `ASEPRITE_PATH` con la ruta absoluta del ejecutable en el proceso de prueba. Ejecuta el siguiente comando desde la raíz. Se crean carpetas temporales con datos sintéticos y se usa el binario MCP por `stdio`.

```sh
cargo test --locked -p aseprite-mcp --test mcp_inspect_e2e real_ -- --ignored --nocapture
```

Las pruebas ordinarias de Cargo omiten estos casos de integración. El ejecutor simulado, las pruebas del coordinador y el catálogo de herramientas se ejecutan sin Aseprite.

## Distribución

Desde la raíz, con Rust estable y PowerShell 7.4 o posterior, ejecuta `pwsh -NoProfile -File ./scripts/package-release.ps1`. El script compila con `Cargo.lock` para el destino nativo de Rust e imprime la ruta a `target/aseprite-mcp-v<versión>-<destino>.zip`. Un paquete contiene el ejecutable (`aseprite-mcp.exe` en Windows, `aseprite-mcp` en Linux y macOS), `LICENSE`, `README.md`, `CONTRIBUTING.md`, las cuatro guías `docs/{instalacion,arquitectura,archivos-gemelos,comandos}.md` y las imágenes enlazadas en el README. Los créditos viajan en el README.

El inventario publicable del repositorio incluye manifiestos, lockfile, fuentes y pruebas sintéticas de los crates, documentación pública, licencia, convenciones de Git, script de empaquetado, flujo de CI y los archivos de marca y vistas del ejemplo en `assets/`. La planificación privada, Graphify, los editables del ejemplo, las credenciales, los ajustes personales, los respaldos y los resultados de pruebas quedan fuera del repositorio y del ZIP.

GitHub Actions comprueba Windows, Linux y macOS. Cada sistema ejecuta las pruebas con Rust estable y 1.88.0, y formato y Clippy con estable. Cuando pasan las comprobaciones, la matriz de empaquetado sube un ZIP por sistema como artefacto del trabajo. La publicación de versiones corresponde al propietario.

Para verificar un candidato, extrae el ZIP fuera del repositorio. Comprueba el inventario, conecta el binario extraído a un cliente MCP y sigue la [primera prueba](docs/instalacion.md#primera-prueba). Con Aseprite disponible, crea un sprite sintético, edítalo, reinicia el servidor y restaura la pareja mediante el identificador del respaldo. Compara los bytes del sprite y su gemelo. Anota versiones, plataforma y qué comprobaciones siguen pendientes.

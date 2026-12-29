# Cómo contribuir

El desarrollo de `v0.1.0` es incremental. Describe las funciones previstas en futuro y distingue las pruebas planificadas de las ejecutadas.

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
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p aseprite-mcp
```

Las pruebas de lectura y las simuladas deben funcionar sin Aseprite instalado. Identifica por separado las pruebas que usaron el ejecutable real y las que se omitieron. Las pruebas de escritura solo usan archivos desechables.

## Pruebas con Aseprite

Configura `ASEPRITE_PATH` con la ruta absoluta del ejecutable en el proceso de prueba. Ejecuta el siguiente comando desde la raíz. Se crean carpetas temporales con datos sintéticos y se usa el binario MCP por `stdio`.

```sh
cargo test -p aseprite-mcp --test mcp_inspect_e2e real_ -- --ignored --nocapture
```

Las pruebas ordinarias de Cargo omiten estos casos de integración. El ejecutor simulado, las pruebas del coordinador y el catálogo de herramientas se ejecutan sin Aseprite.

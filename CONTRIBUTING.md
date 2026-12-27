# Cómo contribuir

Esta etapa define el contrato de `v0.1.0`. Los cambios actuales son documentales. Describe las funciones previstas en futuro y distingue las pruebas planificadas de las ejecutadas.

## Convenciones

- Rama principal `main`. Un cambio comprobable por commit, con el asunto en español, en infinitivo y sin punto final.
- Usa `feat:` para capacidades, `fix:` para correcciones, `docs:` para documentación y `chore:` para mantenimiento. Ejemplo de asunto válido — `docs: definir la restauración del sprite y su gemelo`.
- Escribe en español la documentación, los comentarios, los diagnósticos y los comandos artísticos. Conserva en inglés los identificadores de Rust, las herramientas MCP y sus parámetros.
- Guarda texto UTF-8 con finales LF. Conserva la licencia MIT, sus avisos y la autoría real de las contribuciones.

## Criterio artístico

El proyecto admite cualquier tipo de pixel art. Documenta cuándo resulta útil una técnica y cuándo conviene omitirla. Los ejemplos, las convenciones de un tutorial y las preferencias del autor no se convertirán en valores predeterminados ni en criterios universales de validación.

Al cambiar un comando, comprueba dos proyectos con decisiones visuales opuestas y un caso sin estilo definido. Incluye una referencia adjunta sin petición de análisis y otra con una petición limitada a un rasgo. Comprueba que haya aislamiento entre proyectos y que el archivo general solo cambie por solicitud expresa.

## Revisión

Revisa los enlaces relativos, los nombres de comandos y la coherencia de los ejemplos. Ejecuta `git diff --cached --check` antes de confirmar. Excluye planes internos, archivos de trabajo, respaldos, secretos y ajustes personales. Usa ejemplos sintéticos en las pruebas.

Cuando exista el workspace de Rust, cada cambio de comportamiento incluirá una prueba y actualizará sus consumidores, esquemas y documentación. Se comprobará en Linux, Windows y macOS con Rust estable, edición 2024 y mínimo previsto 1.88.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p aseprite-mcp
```

Las pruebas de lectura y las simuladas deben funcionar sin Aseprite instalado. Identifica por separado las pruebas que usaron el ejecutable real y las que se omitieron. Las pruebas de escritura solo usan archivos desechables.

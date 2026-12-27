# Instrucciones para trabajar en aseprite-mcp

Lee [README.md](README.md) y [CONTRIBUTING.md](CONTRIBUTING.md). Si existe `planeacion/`, consulta primero `00-vision.md` y `06-fases-desarrollo.md`. La documentación pública debe poder entenderse sin esos archivos locales.

## Alcance actual

- La base inicial es documental. Empieza a implementar cuando se solicite la fase de desarrollo.
- Mantén el repositorio local. El propietario gestiona la eliminación, recreación y publicación en GitHub.
- Conserva los originales y el historial de referencia. Recupera solo los componentes de cada fase junto con sus pruebas y avisos de licencia. No copies configuraciones personales ni arte del usuario.
- Respeta los cambios locales ajenos y revisa el índice antes de cada commit. Nunca fuerces la inclusión de `planeacion/` o respaldos.

## Contratos para el desarrollo

- Un binario Rust, MCP por `stdio`. Reserva `stdout` para JSON-RPC y dirige los diagnósticos a `stderr`. Mantén `unsafe_code = "forbid"`.
- Usa los contratos de [arquitectura](docs/arquitectura.md), [gemelos](docs/archivos-gemelos.md) y [comandos](docs/comandos.md). No introduzcas una interfaz web, un catálogo global de conocimiento ni un comando que encadene etapas.
- Centraliza toda escritura gestionada. Valida rutas, respalda antes de modificar, comprueba el resultado y evita sobrescribir cambios manuales. Las validaciones no escriben.
- Al cerrar una fase, comprueba sus criterios, registra los límites conocidos y distingue las pruebas reales de las simuladas.

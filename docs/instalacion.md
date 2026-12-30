# Instalación y migración

## Elegir el binario

- **Desde un paquete**. Descarga el ZIP de tu plataforma en la [instalación rápida](../README.md#instalación-rápida) y extráelo. Esta opción funciona sin Rust. Usa `aseprite-mcp.exe` en Windows y `aseprite-mcp` en Linux o macOS. Si el extractor omite el permiso de ejecución en Linux o macOS, aplica `chmod +x ./aseprite-mcp` en la carpeta extraída.
- **Desde el código**. Usa Rust estable (mínimo 1.88) y el enlazador de tu plataforma. Desde la raíz ejecuta `cargo build --release --locked -p aseprite-mcp`. El ejecutable queda en `target/release/`.

Aseprite se instala por separado. Hazlo accesible en el `PATH` del cliente o indica su ejecutable con `ASEPRITE_PATH` para crear lienzos, dibujar, editar capas, transferir celdas, importar imágenes y ejecutar Lua. Inspección, vistas, exportación, copia exacta, diseño, historial y `reorder_frames` funcionan sin lanzarlo. Consulta los [límites de arquitectura](arquitectura.md#límites) y las [condiciones de escritura](arquitectura.md#alcance-de-una-edición).

## Codex con Aseprite

Si Aseprite está fuera de `PATH`, usa `--env` al registrar `aseprite`. Sustituye ambas rutas por las de tu instalación y ejecuta el comando de tu sistema.

```powershell
# Windows
codex mcp add aseprite --env "ASEPRITE_PATH=C:/Program Files/Aseprite/Aseprite.exe" -- "C:/Herramientas/aseprite-mcp/aseprite-mcp.exe"
```

```sh
# Linux o macOS
codex mcp add aseprite --env "ASEPRITE_PATH=/ruta/a/aseprite" -- "/ruta/a/aseprite-mcp/aseprite-mcp"
```

Comprueba la entrada con `codex mcp list` y reinicia la sesión. [Documentación oficial de MCP en Codex](https://developers.openai.com/codex/mcp)

## Configurar otros clientes MCP

Crea una conexión MCP local con transporte `stdio`. Usa la ruta absoluta del servidor como `command` y deja vacía la lista `args`. Pasa `ASEPRITE_PATH` en el entorno del proceso solo si necesitas indicar el ejecutable de Aseprite. Cada cliente tiene su propio archivo o pantalla de configuración.

Para un cliente que acepte JSON con `mcpServers`, un ejemplo en Windows sería

```json
{
  "mcpServers": {
    "aseprite": {
      "command": "C:/Herramientas/aseprite-mcp/aseprite-mcp.exe",
      "args": [],
      "env": {
        "ASEPRITE_PATH": "C:/Program Files/Aseprite/Aseprite.exe"
      }
    }
  }
}
```

Ejemplo en Linux o macOS para inspección de archivos guardados

```json
{
  "mcpServers": {
    "aseprite": {
      "command": "/opt/aseprite-mcp/aseprite-mcp",
      "args": []
    }
  }
}
```

Usa rutas de sprite absolutas si el cliente no permite fijar el directorio de trabajo. Las relativas parten del directorio de trabajo del proceso servidor. Se admiten espacios y Unicode en las rutas. Usa una carpeta de proyecto de confianza, con permisos de escritura para `.aseprite-backups/` cuando vayas a editar.

| Variable | Uso |
| --- | --- |
| `ASEPRITE_PATH` | Ruta absoluta a Aseprite. Si se omite, el servidor lo busca en `PATH`. |
| `ASEPRITE_TIMEOUT_SECONDS` | Límite de cada ejecución de Aseprite. Por defecto 60 segundos. |
| `ASEPRITE_SNAPSHOT_LIMIT` | Retención de respaldos confirmados por trabajo. Por defecto 30. Con `0` se conserva al menos el último respaldo. |

## Primera prueba

1. Conecta el servidor desde el cliente. El ZIP de v0.1.0 presenta 67 herramientas y la compilación desde `main` presenta 70. Si el cliente admite prompts MCP, puedes pedirle que liste los siete [comandos independientes](comandos.md).
2. Usa un sprite desechable guardado. Llama a `get_sprite_info` con `{"filename":"/ruta/al/proyecto/prueba.aseprite"}` y comprueba que devuelve las dimensiones, capas y tiempos esperados. También puedes pedir `view_sprite` para ver el fotograma sin guardar un PNG.
3. Para probar escritura con Aseprite disponible, crea un lienzo en una carpeta desechable con `create_canvas`, usando `filename`, `width: 16` y `height: 16`. Dibuja un punto con `draw_pixels` y guarda el `snapshot_id` devuelto. Cierra la sesión MCP, vuelve a conectar y llama a `list_snapshots` y `revert_snapshot` con el mismo `filename` y el identificador. Comprueba el estado previo en el sprite y en su [gemelo](archivos-gemelos.md).

Para diagnosticar el arranque, ejecuta el binario con `--help`. El mensaje incluye la versión y sale por `stderr`. Al iniciar el servidor sin argumentos, `stdout` se reserva para JSON-RPC. Los pasos de inspección funcionan aunque la ruta de Aseprite no exista. Las llamadas de edición que lo requieren devuelven un error en esa llamada.

## Migrar desde Live Studio y Knowledge

1. Conserva una copia de los sprites, sus respaldos históricos y los Markdown de Knowledge. Sustituye `command` por la ruta del binario nuevo. Si usabas `studio` como subcomando, `--ui` o `--port` y su valor, retíralos de `args` y usa `stdio`.
2. Retira `ASEPRITE_UI`, `ASEPRITE_UI_PORT`, `ASEPRITE_KNOWLEDGE_DIR` y `FFMPEG_PATH` de la configuración de este servidor. Conserva `ASEPRITE_PATH` y los ajustes de tiempo y retención que uses. Revisa el significado de `ASEPRITE_SNAPSHOT_LIMIT=0` antes de migrar.
3. Actualiza las llamadas guardadas a `studio_control`, `list_knowledge`, `get_knowledge`, `save_skill`, `save_project_guide`, `animation_workflow_guide` y `view_reference`. Para inspeccionar en el cliente, usa `view_sprite`. Para instrucciones de trabajo, elige el prompt pertinente. Adjunta las referencias que quieras usar en un cliente que pueda mostrarlas al modelo.
4. Si quieres reutilizar una decisión artística, traslada explícitamente ese campo al gemelo del sprite o a un maestro local enlazado. `read_design` muestra el origen del valor y `update_design` guarda los cambios autorizados. Conserva las fuentes originales como referencia. El historial nuevo comienza con la primera escritura gestionada de cada destino. Las fichas de Knowledge y los respaldos anteriores requieren revisión manual para aprovechar su contenido. [Formato, precedencia y recuperación](archivos-gemelos.md)

Reinicia la conexión y repite la primera prueba con datos desechables antes de apuntar el cliente a tus proyectos.

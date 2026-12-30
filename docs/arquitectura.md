# Arquitectura de aseprite-mcp

Un cliente MCP inicia el ejecutable local. Las solicitudes entran por `stdin`, las respuestas JSON-RPC salen por `stdout` y los diagnósticos van a `stderr`. El servidor funciona sin abrir ventanas ni escuchar puertos. El ejecutable `aseprite-mcp` integra las tres bibliotecas internas y llama a Aseprite en modo batch para las ediciones gráficas.

```text
IDE o terminal
    └── aseprite-mcp
        ├── aseprite-format   lectura, composición y análisis
        ├── aseprite-design   Markdown, herencia y registro
        └── aseprite-batch    bloqueo, respaldos y escritura
            └── Aseprite --batch + Lua
```

## Lectura

La biblioteca `aseprite-format` lee los bytes de archivos `.aseprite` y `.ase`. Compone capas y grupos, muestra fotogramas, consulta colores y compara imágenes sin ejecutar Aseprite. Los informes incluyen duraciones, sentido de etiquetas, pivotes de slices y permisos de capa. La auditoría con `report_cels` indica el fotograma de origen de cada vínculo, incluso en celdas sin píxeles visibles. Los comandos de validación devuelven los hallazgos al cliente sin guardar informes en el proyecto.

Las coordenadas se miden desde la esquina superior izquierda, con origen `(0, 0)`. Los fotogramas empiezan en 1. Una capa se identifica por nombre o por su ruta, por ejemplo `personaje/torso`. Una selección ambigua se rechaza.

El lector admite hasta 256 MiB de archivo, 256 MiB para datos de imagen decodificados y rutas de capas, 16 777 216 píxeles de lienzo y 64 niveles de anidación. Cada hoja de contacto reúne hasta 16 fotogramas y 67 108 864 píxeles de origen. Estos límites de procesamiento no determinan las dimensiones del arte. El lector solo aplica mezcla y opacidad propias del grupo cuando la cabecera las habilita. La composición usa la última paleta leída y solo carga mosaicos incrustados. No se ha comprobado la fidelidad de todas las mezclas con el editor.

## Decisiones artísticas y herramientas

Los [siete comandos](comandos.md) ofrecen instrucciones especializadas. El modelo interpreta la solicitud y el [diseño del proyecto](archivos-gemelos.md). Rust calcula medidas y verifica los datos, y las herramientas de dibujo ejecutan los cambios solicitados. La presencia de una herramienta de contorno, tramado o interpolación no obliga a usarla.

El análisis de estilo de imágenes es opcional y explícito. El modelo utiliza la imagen facilitada en el cliente o una vista en memoria del sprite indicado. Si el cliente no puede mostrarla al modelo, se informa de la limitación. El servidor no recorre carpetas en busca de ejemplos ni conserva un estilo compartido entre proyectos.

`/espinas` representa la jerarquía y los pivotes en el gemelo y dibuja una guía editable aparte. `/poses` comparte esas instrucciones para preparar la referencia y usar una guía por clave articulada. Cada postura ocupa una celda de guía independiente y el gemelo conserva una sola jerarquía de referencia. `/transicion` puede usarla para colocar piezas y redibujar celdas. La guía no incorpora un motor de deformación de mallas ni depende de Spine.

## Escritura

El coordinador de archivos de `aseprite-batch` serializa los cambios por directorio real. Las sesiones comparten un bloqueo de sistema en `.aseprite-backups/.lock`. El maestro tiene su propio historial. Cada versión de un trabajo conserva la pareja completa y distingue un archivo ausente de otro de cero bytes.

Antes de intervenir guarda y comprueba la copia, escribe un manifiesto pendiente y prepara los temporales en el mismo volumen. Verifica tamaños y huellas SHA-256 y confirma la operación después de comprobar el resultado. Cada sustitución es individual. Si el proceso se interrumpe, la siguiente escritura gestionada recupera el estado previo cuando todos los miembros son versiones conocidas. Ante contenido ajeno conserva las copias y notifica el conflicto.

La coordinación cubre a los procesos que respetan estos bloqueos. Evita guardar simultáneamente desde un editor externo durante una sustitución. Las huellas permiten detectar corrupción accidental. El historial debe estar en una carpeta de confianza.

El servidor resuelve el [diseño efectivo](archivos-gemelos.md) en memoria y restaura los archivos directamente en disco. Usa el ejecutable de Aseprite para las operaciones de dibujo.

La respuesta de una modificación incluye los archivos afectados, el identificador del respaldo y el resultado. Las ediciones de sprites devuelven el recuento y la caja de diferencias de la composición en todos los fotogramas. Una franja añadida o recortada cuenta completa. Un lienzo nuevo se compara con transparencia. Un cambio de duración o de nombre de capa también cuenta aunque la imagen compuesta siga igual.

Las salidas PNG, GIF y hojas de sprites son archivos derivados. Se codifican en memoria y se publican juntas en un directorio existente mediante el mismo manifiesto de recuperación. El historial de salida se consulta con el nombre devuelto por la exportación. Las comprobaciones de ruta rechazan rutas reservadas, alias del original y colisiones entre los destinos de una llamada. Exportar conserva el original y su gemelo byte por byte. `view_sprite` sigue disponible en memoria y acepta un destino PNG explícito.

## Límites

- Se trabaja con archivos guardados. El servidor carece de acceso a cambios abiertos en el editor que aún no se hayan guardado.
- Las operaciones que necesiten Aseprite buscan `ASEPRITE_PATH` o el ejecutable en `PATH`. La ausencia del binario afecta solo a esas llamadas.
- Lua libre tiene acceso a los recursos del proceso y requiere código de confianza. No se admite ejecutar sin archivo. El respaldo cubre los destinos gestionados por el servidor. Los efectos externos de un script arbitrario quedan fuera de esa garantía.
- Los prompts MCP son independientes. El cliente determina cómo mostrarlos y cómo invocarlos. Obtener sus instrucciones no modifica archivos.

## Ejecución por lotes

El ejecutor inicia Aseprite con `--batch` y `--script` en una carpeta temporal exclusiva. El proceso solo recibe nombres internos. El límite de `ASEPRITE_TIMEOUT_SECONDS` es de 60 segundos por defecto y admite fracciones. Se exige una confirmación del script y un archivo de salida nuevo. Un código fallido, una línea que comienza con `ERROR:` o más de 65 536 bytes en cualquiera de los dos canales cancela la operación.

La primera versión del manifiesto pendiente tiene `after` vacío. En ese estado aún no se inició la publicación y la recuperación puede cancelar sin tocar los archivos. Tras validar el resultado y el gemelo se vuelve a verificar el respaldo y se incorporan las huellas de salida antes de sustituir el primer archivo.

## Alcance de una edición

Rust resuelve la ruta de capa una sola vez y Lua usa su posición en el recorrido jerárquico. Para dibujo y filtros locales se requiere una capa de imagen editable. Se rechazan las capas de referencia, los fondos opacos, los mapas y las celdas vinculadas. Puedes añadir una capa de imagen independiente para una guía. Los filtros locales leen la imagen previa y escriben solo dentro del área elegida. Antes de publicar se comprueban las duraciones, otras celdas, las capas, las etiquetas, los slices y la paleta. Cuando hay una región explícita se contrastan además los píxeles de la capa fuera de ella, incluso si está oculta. Si Aseprite normaliza datos protegidos al guardar, la operación puede rechazarse por precaución.

`changed_pixels` y `changed_bounds` describen la composición visible. `structure_changed` señala cambios en las medidas, las capas, las etiquetas, los slices o la paleta. El registro del gemelo incluye la acción y el alcance indicado sin copiar el código Lua. La reversión restaura ambos archivos anteriores, incluso cuando la diferencia visible es cero.

El límite regional y los controles de capa se aplican a las herramientas específicas. Un script libre decide sus propias operaciones. Tiene acceso a los archivos del usuario con los permisos de Aseprite. No es un entorno aislado y no se debe ejecutar código procedente del Markdown ni de fuentes sin verificar.

Las operaciones de línea de tiempo verifican los fotogramas supervivientes, los vínculos y los metadatos renumerados. Las poses usan el fotograma de referencia del gemelo, aplican giros locales de padre a hijo y verifican las capas afectadas antes de publicar. En mapas, la colocación comprueba el fotograma y las posiciones pedidas. La pintura de un mosaico comprueba sus usos en el tileset compartido. La guía enlazada se excluye de la composición exportada sin cambiar su visibilidad guardada.

`reorder_frames` trabaja sobre el formato nativo. Conserva las imágenes compartidas y, cuando un vínculo quedaría apuntando hacia delante, usa como origen la primera celda del grupo en el nuevo orden. Rechaza los movimientos que dividen una etiqueta o que dejarían un slice sin clave después de su activación. Admite los metadatos globales en el primer fotograma y rechaza archivos con paletas por fotograma u otros bloques temporales que desconoce.

`transfer_cels` usa una copia temporal del origen. Los vínculos de origen se convierten en imágenes independientes y se protegen los vínculos del destino. Los tiempos, el lienzo y las capas del destino se verifican antes de publicar su sprite y gemelo.

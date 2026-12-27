# Arquitectura prevista para v0.1.0

Un cliente MCP iniciará el ejecutable local. Las llamadas y respuestas irán por `stdio`, con JSON-RPC en `stdout` y registros en `stderr`. El servidor funcionará sin abrir ventanas ni escuchar puertos.

```text
IDE o terminal
    └── aseprite-mcp
        ├── aseprite-format   lectura, composición y análisis
        ├── aseprite-design   Markdown, herencia y registro
        └── aseprite-batch    bloqueo, respaldos y escritura
            └── Aseprite --batch + Lua
```

## Lectura

El lector trabajará sobre los bytes del archivo guardado. Podrá componer capas, mostrar fotogramas, consultar colores y comparar imágenes sin ejecutar Aseprite. Los comandos de validación devolverán los hallazgos al cliente sin guardar informes en el proyecto.

Las coordenadas se medirán desde la esquina superior izquierda, con origen `(0, 0)`. Los fotogramas empezarán en 1. Una capa se identificará por nombre o por su ruta, por ejemplo `personaje/torso`. Una selección ambigua requerirá una ruta más precisa.

## Decisiones artísticas y herramientas

Los [siete comandos](comandos.md) ofrecerán instrucciones especializadas. El modelo interpretará la solicitud y el [diseño del proyecto](archivos-gemelos.md). Rust calculará medidas y verificará los datos, y las herramientas de dibujo ejecutarán los cambios solicitados. La presencia de una herramienta de contorno, tramado o interpolación no obligará a usarla.

El análisis de estilo de imágenes será opcional y explícito. El modelo utilizará la imagen facilitada en el cliente o una vista en memoria del sprite indicado. Si el cliente no puede mostrarla al modelo, se informará de la limitación. El servidor no recorrerá carpetas en busca de ejemplos ni conservará un estilo compartido entre proyectos.

`/espinas` representará la jerarquía y los pivotes en el gemelo y dibujará una guía editable aparte. `/poses` y `/transicion` podrán usarla para colocar piezas y redibujar celdas. En esta primera versión se prevé animación por fotogramas. La guía no incorporará un motor de deformación de mallas ni dependerá de Spine.

## Escritura

El servidor resolverá el [diseño efectivo](archivos-gemelos.md), bloqueará los destinos y guardará el estado anterior antes de escribir. Usará el ejecutable de Aseprite para las operaciones de dibujo. La copia de un sprite y la restauración de archivos se podrán resolver directamente en disco.

La respuesta de una modificación incluirá los archivos afectados, el identificador del respaldo y el resultado. Se informarán los cambios de píxeles cuando sea posible. Un cambio de duración o de nombre de capa también cuenta aunque la imagen compuesta siga igual.

Las salidas PNG, GIF y hojas de sprites serán archivos derivados. Exportar dejará intactos el original y su gemelo. Se comprobarán los destinos antes de escribir para evitar sustituir los originales.

## Límites

- Se trabajará con archivos guardados. El servidor carece de acceso a cambios abiertos en el editor que aún no se hayan guardado.
- Las operaciones que necesiten Aseprite buscarán `ASEPRITE_PATH` o el ejecutable en `PATH`. La ausencia del binario afectará solo a esas llamadas.
- Lua libre tendrá acceso a los recursos del proceso. Solo se usará con código de confianza. El respaldo cubrirá los destinos gestionados por el servidor. Los efectos externos de un script arbitrario quedan fuera de esa garantía.
- Los prompts MCP serán independientes. El cliente determinará cómo mostrarlos y cómo invocarlos. Obtener sus instrucciones no modificará archivos.

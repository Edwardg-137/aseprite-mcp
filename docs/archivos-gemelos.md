# Archivos gemelos y respaldos

Cada trabajo puede tener un documento Markdown con el mismo nombre base. Por ejemplo, `puerto.v2.aseprite` se vincula con `puerto.v2.design.md`. También puedes enlazar un archivo general opcional llamado **maestro** para compartir decisiones con otros trabajos. Las consultas son de solo lectura. `update_design` permite preparar la ficha incluso antes de crear el sprite.

```text
personajes/
├── master-zarek.design.md
├── zarek-idle.aseprite
├── zarek-idle.design.md
├── zarek-walk.aseprite
├── zarek-walk.design.md
└── .aseprite-backups/
```

## Trabajar desde el cliente MCP

Las cuatro herramientas reciben `filename`. Puedes indicar el sprite, su gemelo o un maestro. Los archivos `.ase` y `.aseprite` con la misma base no pueden compartir carpeta si quieres gestionar su diseño. El prefijo `master-` está reservado para maestros.

1. Si quieres compartir decisiones, crea o edita el maestro mediante `update_design`.

```json
{
  "filename": "master-puerto.design.md",
  "changes": {
    "style": {"contorno": "sin contorno"},
    "palette": {"Agua": "#186077"}
  }
}
```

2. Vincula el gemelo mediante otra llamada a `update_design`. El nombre del maestro debe ser local, sin subdirectorios. El servidor solo modifica el documento elegido. Para quitar el vínculo indica `"master": ""`.

```json
{
  "filename": "puerto.v2.aseprite",
  "changes": {
    "master": "master-puerto.design.md",
    "palette": {"Luz": "#FAE9B0"},
    "decision": "Reservar este brillo para las ventanas por la noche."
  }
}
```

3. Consulta `read_design` con una excepción temporal si la necesitas.

```json
{
  "filename": "puerto.v2.aseprite",
  "request": {"style": {"contorno": "solo en el muelle"}}
}
```

En `effective`, cada clave tiene `value` y `source`. En el ejemplo, `style.contorno` procede de `request`, `palette.Luz` de `twin` y `palette.Agua` de `master`. Un campo ausente queda sin definir. Los valores vacíos permiten heredar. El cero y el booleano falso son valores explícitos. `observed` contiene las medidas del archivo guardado y `warnings` avisa de incidencias como un maestro ausente.

## Formato admitido

La biblioteca `aseprite-design` interpreta los encabezados de nivel dos y las tablas de los ejemplos. Conserva las secciones desconocidas, los comentarios y los bloques de código delimitados por tres o más acentos graves o virgulillas. Los nombres de los rasgos y de los usos de color distinguen mayúsculas. Las entradas duplicadas en una misma sección son ambiguas. La edición se detiene si encuentra un conflicto.

| Campo en `changes` | Efecto |
| --- | --- |
| `subject`, `proportions`, `animation` | Actualiza una línea de prosa. Si hay varias líneas manuales, detiene el cambio. La animación pertenece al trabajo. |
| `style`, `palette` | Actualiza los rasgos o usos indicados. Los rasgos admiten texto, números y booleanos. |
| `reference`, `pending`, `decision` | Añade una entrada. Las decisiones reciben fecha UTC. Incluye el motivo y, si corresponde, la fuente y el alcance autorizados. |
| `structure` | Sustituye la estructura del trabajo con `frame`, `bones` y, opcionalmente, `guide` y `support`. |
| `master` | Define el enlace del trabajo. Un maestro no puede enlazar otro. |

El servidor actualiza su línea `Medición MCP` si existe el sprite y agrega una entrada al registro con fecha, acción e identificador de respaldo. Las demás anotaciones técnicas se conservan. Las fichas deben ser UTF-8 de hasta 8 MiB.

## Qué prevalece

Para cada decisión artística se aplicará el primer valor definido en este orden.

1. Instrucción explícita de la solicitud actual.
2. Gemelo del trabajo.
3. Maestro enlazado.

Si nadie define un rasgo, quedará abierto. Los valores técnicos predeterminados, como el tiempo de espera de un proceso, no decidirán la estética. Se conservará el trabajo existente. En una creación libre, las decisiones que delegues valdrán para ese encargo. Si falta una decisión imprescindible, se pedirá solo ese dato.

Puedes especificar en el maestro la perspectiva, los materiales o cualquier criterio propio, y cambiarlos por campo en el gemelo. Por ejemplo, un proyecto puede pedir fondos sin contorno y una pieza concreta puede requerirlo. Un cambio del maestro influirá en la siguiente lectura de los trabajos vinculados sin redibujarlos. Los datos observados y el registro técnico no se convertirán en reglas de estilo.

## Referencias visuales

Adjuntar una imagen, importarla o mencionar su ruta en `Referencias` no autoriza a deducir su estilo. Indica qué quieres analizar y para qué. Estas tres peticiones tienen alcances distintos.

| Petición | Resultado |
| --- | --- |
| «Describe solo la textura de la imagen adjunta» | Observaciones en la respuesta, sin cambios en disco. |
| «Usa su paleta para este fondo» | Aplica solo los colores al trabajo solicitado. Registra la edición sin convertirla en una regla permanente. |
| «Extrae la paleta y guárdala en el maestro del proyecto» | Respalda el maestro y guarda los colores y su procedencia. Los trabajos vinculados podrán heredarlos. |

Para conservar una decisión en una sola pieza, pide guardarla en el gemelo. La regla guardada se podrá reutilizar sin volver a analizar la imagen. Si la referencia no está disponible, el modelo avisará y dejará sin resolver los rasgos que dependan de ella.

## Estructura opcional

`/espinas` podrá guardar una pose de referencia antes de dibujar el sujeto. Este ejemplo muestra una lámpara articulada. Las coordenadas se expresan en píxeles desde la esquina superior izquierda del lienzo. Cada fila identifica el hueso padre y la pieza asociada, si ya está dibujada.

```markdown
## Estructura
- fotograma de referencia: 1
- guía: guias/espinas
- apoyo fijo: base

| Hueso | Padre | Pivote | Extremo | Capa |
| --- | --- | --- | --- | --- |
| base | — | (24, 58) | (24, 54) | soporte |
| brazo inferior | base | (24, 54) | (12, 32) | brazo A |
| brazo superior | brazo inferior | (12, 32) | (32, 18) | brazo B |
| pantalla | brazo superior | (32, 18) | (37, 24) | luz |
```

Al girar el brazo inferior, se desplazarán el superior y la pantalla. La base permanecerá fija. Las poses posteriores conservarán la jerarquía y podrán variar los ángulos. Una obra sin articulaciones puede prescindir de esta sección.

Cada elemento de `structure.bones` incluye `name`, `pivot` y `end`. Las coordenadas son pares de enteros, por ejemplo `[24, 58]`. Usa `parent` para nombrar al padre y `layer` para vincular una capa existente. La raíz omite `parent`. Los vínculos son opcionales. El servidor comprueba la raíz, los padres, los ciclos y las capas cuando hay sprite. La escritura de esta tabla no dibuja la guía.

## Ejemplo de maestro

El siguiente personaje ilustra decisiones de un proyecto concreto. Los campos artísticos son opcionales.

```markdown
# Zarek

## Identidad y sujeto
Espadachín de perfil. La bufanda siempre cae hacia atrás.

## Estilo
- contorno: un píxel
- sombras: planas

## Proporciones
Altura de cuatro cabezas.

## Paleta
| Uso | Color |
| --- | --- |
| Contorno | #241C35 |
| Bufanda | #CF465C |

## Reglas y decisiones
- 2026-12-27 — Mantener visible la empuñadura para leer la silueta.
```

## Ejemplo de gemelo

```markdown
# Zarek en reposo

## Trabajo
- archivo: zarek-idle.aseprite
- master: master-zarek.design.md
- tipo: animación

## Sujeto
Respiración suave mirando a la derecha.

## Estilo
- iluminación: desde arriba a la izquierda.

## Proporciones
Pies en y=29. Pivote de cadera en (15, 20).

## Paleta
| Uso | Color |
| --- | --- |
| Brillo | #F7DBAA |

## Estado del sprite
- lienzo: 32 × 32 px
- modo: RGBA
- capas: boceto, guias/espinas, personaje
- fotogramas: 8
- duración: 100 ms por fotograma
- etiquetas: reposo 1–8

## Animación
Claves 1 y 5. Bucle con pies fijos.

## Referencias
Boceto de perfil en referencias/zarek.png.

## Decisiones
- 2026-12-27 — Bajar la espada un píxel para separar la punta del borde.

## Registro
- 2026-12-27T18:30:00Z — /poses · personaje · 1 y 5 · respaldo .aseprite-backups/zarek-idle/0001/

## Pendientes
- [ ] Revisar el cierre de 8 a 1.
```

La tabla de paleta se resuelve por uso. En el ejemplo, el trabajo añade brillo y hereda contorno y bufanda. El servidor conservará el texto manual, los apartados desconocidos y las decisiones anteriores. Las correcciones de criterio se añadirán con su motivo.

## Volver a una versión anterior

1. Llama a `list_snapshots` con el nombre del trabajo. Verifica las copias y devuelve `snapshots` en orden del más reciente al más antiguo. Cada identificador representa el estado **anterior** a la acción indicada. La consulta informa de cambios externos en `external_changes` y de una operación interrumpida en `pending`.
2. Para revisar un sprite y su gemelo, llama a `compare_snapshot` con el `filename` y el `snapshot_id` elegido. Devuelve las diferencias visibles por fotograma, duración, metadatos y campos del gemelo. `design_changed` también registra modificaciones del Markdown manual o del registro. La consulta no escribe archivos.
3. Llama a `revert_snapshot` con el mismo `filename` y el `snapshot_id` elegido. La restauración se detiene si los archivos actuales difieren de la última versión confirmada o si falla una verificación.
4. Si recuperar una ausencia implica retirar archivos, el servidor enumera los nombres. Solo tras autorizar esa retirada repite la solicitud con `confirm_removal` en `true`.
5. El resultado identifica la versión recuperada en `restored_id` y la nueva copia para deshacer la restauración en `snapshot_id`. El Markdown anterior se restaura byte por byte. El historial de la restauración queda en el manifiesto.

Los respaldos persisten en `.aseprite-backups/<nombre>/<id>/`. Se conservan 30 estados confirmados por trabajo de forma predeterminada. La variable `ASEPRITE_SNAPSHOT_LIMIT` admite ajustar ese límite. El mínimo efectivo es uno. Los maestros tienen un historial propio.

Si se interrumpe una sustitución, las consultas no reparan archivos. La próxima escritura gestionada intentará recuperar la pareja previa. Si encuentra contenido desconocido se detendrá sin sobrescribirlo. Consulta los [límites de la coordinación](arquitectura.md#escritura).

## Copia y creación

Un diseño escrito antes de crear un lienzo se conserva y se respalda. Una copia nueva hereda el texto del origen y adapta el campo de archivo. Si ya hay texto en destino se conserva ese documento y se rechazan incompatibilidades de campos, estructura o maestro. El maestro enlazado debe estar disponible con el mismo contenido desde la carpeta de destino. El servidor no copia ni modifica maestros automáticamente. El registro de copia identifica el archivo de procedencia.

## Derivados

Al guardar una vista, exportar una secuencia o generar una hoja, el servidor devuelve `history_filename` y `snapshot_id`. Pasa ese nombre a `list_snapshots` o `revert_snapshot`. En una secuencia puede ser el nombre base indicado en la exportación, aunque los archivos resultantes tengan números. Para autorizar la retirada de archivos que antes no existían, usa `confirm_removal: true`. La restauración opera sobre el conjunto de archivos de esa versión.

El historial de derivados está en `.aseprite-backups/.salidas/` dentro del directorio de destino. Sus manifiestos registran los archivos de cada operación. Una exportación conserva el sprite y el gemelo de origen byte por byte. Se requiere autorización explícita para sustituir un derivado ya existente.

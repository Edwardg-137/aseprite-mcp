# Archivos gemelos y respaldos

Al crear o modificar un sprite mediante el servidor, este mantendrá automáticamente un documento Markdown con el mismo nombre base. Cada trabajo podrá enlazar un archivo general opcional, también llamado **maestro**, con el nombre `master-<nombre>.design.md`. Puede definir el estilo de un proyecto completo, una serie o un conjunto de piezas. Solo lo heredarán los trabajos que lo enlacen.

```text
personajes/
├── master-zarek.design.md
├── zarek-idle.aseprite
├── zarek-idle.design.md
├── zarek-walk.aseprite
├── zarek-walk.design.md
└── .aseprite-backups/
```

## Formato admitido

La biblioteca `aseprite-design` interpreta los encabezados de nivel dos y las tablas de los ejemplos. Conserva las secciones desconocidas, los comentarios y los bloques de código delimitados por tres o más acentos graves o virgulillas. Los nombres de los rasgos y de los usos de color distinguen mayúsculas. Las entradas duplicadas en una misma sección son ambiguas. La edición se detiene si encuentra un conflicto.

## Qué prevalece

Para cada decisión artística se aplicará el primer valor definido en este orden.

1. Instrucción explícita de la solicitud actual.
2. Gemelo del trabajo.
3. Maestro enlazado.

Si nadie define un rasgo, quedará abierto. Los valores técnicos predeterminados, como el tiempo de espera de un proceso, no decidirán la estética. Se conservará el trabajo existente. En una creación libre, las decisiones que delegues valdrán para ese encargo. Si falta una decisión imprescindible, se pedirá solo ese dato.

Podrás especificar en el maestro la perspectiva, los materiales o cualquier criterio propio, y cambiarlos por campo en el gemelo. Por ejemplo, un proyecto puede pedir fondos sin contorno y una pieza concreta puede requerirlo. Un cambio del maestro influirá en la siguiente lectura de los trabajos vinculados sin redibujarlos. Los datos observados y el registro técnico no se convertirán en reglas de estilo.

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

La tabla de paleta se resolverá por uso. En el ejemplo, el trabajo añade brillo y hereda contorno y bufanda. El servidor conservará el texto manual, los apartados desconocidos y las decisiones anteriores. Las correcciones de criterio se añadirán con su motivo.

## Volver a una versión anterior

Antes de cada modificación se guardará una copia persistente de los archivos afectados. Si falta alguno, el respaldo registrará su ausencia. Cuando falle la copia, la operación se detendrá. Las consultas y validaciones no crearán gemelos ni respaldos.

1. Pide el historial del trabajo. `list_snapshots` mostrará los identificadores disponibles, la fecha y la acción que siguió a cada copia.
2. Elige el estado **anterior** al cambio que quieras deshacer. `revert_snapshot` comprobará si alguien ha editado los archivos desde la última escritura del servidor.
3. Si coinciden, se respaldará primero el estado actual y se recuperará el conjunto elegido. Las decisiones posteriores seguirán disponibles en la copia recién guardada.

Revertir una creación puede retirar los archivos creados en ese paso. El servidor avisará antes de hacerlo. Si detecta cambios manuales, detendrá la restauración y conservará ambas versiones. Los respaldos estarán en la carpeta de trabajo y podrán consultarse después de reiniciar el servidor.

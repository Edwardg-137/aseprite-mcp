# Archivos gemelos y respaldos

Al crear o modificar un sprite mediante el servidor, este mantendrá automáticamente un documento Markdown con el mismo nombre base. Cada trabajo podrá enlazar un maestro opcional para compartir rasgos entre varios sprites.

```text
personajes/
├── master-zarek.design.md
├── zarek-idle.aseprite
├── zarek-idle.design.md
├── zarek-walk.aseprite
├── zarek-walk.design.md
└── .aseprite-backups/
```

## Qué prevalece

Para cada decisión artística se aplicará el primer valor definido en este orden.

1. Instrucción explícita de la solicitud actual.
2. Gemelo del trabajo.
3. Maestro enlazado.
4. Valor predeterminado del servidor.

Una excepción puntual solo afectará al trabajo solicitado. Para cambiar una regla permanente habrá que pedirlo expresamente. Los datos observados del archivo, como sus dimensiones reales, se distinguirán de las metas artísticas.

## Ejemplo de maestro

```markdown
# Zarek

## Identidad y sujeto
Espadachín de perfil. La bufanda siempre cae hacia atrás.

## Estilo
Contorno de un píxel y sombras planas.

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
Luz desde arriba a la izquierda.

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

# Siete comandos de pixel art

Cada comando se usa por separado, se puede repetir o se puede saltar. La barra representa la invocación en el cliente; los prompts MCP están registrados sin ella (`boceto`, `espinas`, `acabado`, `validar`, `poses`, `transicion` y `validar-animacion`). Todos sus argumentos son cadenas opcionales (`filename`, `request` y, según el comando, `layer`, `frame` o `frames`, `region` y `tag`). Obtener un prompt devuelve sus instrucciones en memoria sin tocar el disco. Al terminar, el modelo puede sugerir otro paso y espera a que lo solicites.

El servidor entrega al modelo las instrucciones y descripciones de los prompts en inglés. Puedes formular tu solicitud en español y recibir la respuesta en el mismo idioma.

## Elegir un recorrido

| Quiero… | Recorrido posible |
| --- | --- |
| Diseñar una textura que se repita | `/boceto` → `/acabado` → `/validar` |
| Construir una figura articulada desde cero | `/espinas` → `/boceto` → `/acabado` → `/validar` |
| Animar un dibujo ya terminado | `/espinas` → `/poses` → `/transicion` → `/validar-animacion` |
| Animar un destello sin huesos | `/poses` → `/transicion` → `/acabado` → `/validar-animacion` |
| Revisar un trabajo existente | `/validar` o `/validar-animacion` |

**Tú defines el estilo.** Los comandos respetan la indicación actual, el gemelo y el archivo general enlazado. Todos los tamaños, vistas, tiempos y técnicas de esta guía pertenecen a los ejemplos. Puedes trabajar sin definir un estilo o delegar una decisión puntual. Para analizar una imagen como referencia de estilo tienes que [pedirlo expresamente](archivos-gemelos.md#referencias-visuales).

## /boceto

Plantea la composición en una capa editable. Puede partir de una idea, un dibujo o una estructura. Según el encargo, trabaja con masas, líneas, espacios vacíos, grupos de píxeles, perspectiva o continuidad entre bordes. Respeta las dimensiones del trabajo existente. Si necesita crear un lienzo y falta una medida imprescindible, la solicita.

> `/boceto` Diseña una baldosa de 24 × 16 px que forme un río continuo al repetirla horizontalmente. Deja libre la orilla superior.

## /espinas

Crea un esqueleto desde cero o sobre un dibujo. Representa la línea de acción, una raíz, huesos emparentados, articulaciones, apoyos y pivotes según lo que deba moverse. Vincula las piezas identificadas y guarda la estructura en el gemelo. Al cambiar una pose, los descendientes acompañan a su padre alrededor del pivote correspondiente.

La guía se puede ocultar sin alterar el arte. En un dibujo de una sola capa se pueden marcar articulaciones sin recortarlo. La separación de piezas requiere que la solicites.

> `/espinas` Crea un lienzo de 48 × 64 px y construye el esqueleto de una lámpara con base fija, dos brazos y una pantalla articulada. Todavía no la dibujes.

> `/espinas` Sobre mi criatura, marca la columna, los apoyos y una cadena para la cola. Respeta la postura actual.

## /acabado

Termina o retoca una región, una capa, un dibujo completo o una selección de fotogramas. Puede limpiar líneas, ajustar grupos de píxeles, trabajar color, materiales, luz, sombras y texturas o preservar deliberadamente irregularidades. Aplica solo las técnicas elegidas para el trabajo. Conserva los pivotes, tiempos y zonas ajenas al encargo.

> `/acabado` Ajusta solo las uniones de las baldosas. Conserva el tramado y los bordes irregulares. No añadas contornos.

> `/acabado` En los fotogramas 2 a 5, termina los reflejos de la pantalla con la paleta del proyecto. Mantén intacta la base.

## /validar

Revisa el dibujo según el encargo. Distingue los datos medidos, los incumplimientos de reglas explícitas y las observaciones visuales. Puede revisar uniones, límites, colores, siluetas o pivotes según corresponda. Indica la ubicación, aporta evidencia y sugiere ajustes sin modificar archivos.

> `/validar` Comprueba si las baldosas encajan al repetirlas. Los puntos sueltos en el agua son reflejos intencionales.

## /poses

Para figuras articuladas, aplica el método de `/espinas` antes de dibujar las poses. Usa el fotograma de referencia del gemelo o, si falta, el inicial del sujeto. Si faltan la jerarquía o la guía inicial, completa lo que falte y lo comprueba. Puedes empezar directamente por `/poses`.

En cada clave usa su guía existente o dibuja los ejes y pivotes de esa postura en una celda independiente de la misma capa. Compara la perspectiva, el escorzo, las proporciones y los apoyos con la referencia y las claves vecinas. Conserva la jerarquía de referencia, respeta las guías manuales y deja las nuevas ocultas para la reproducción.

Los efectos sin articulaciones y los ajustes exclusivos de tiempo no requieren huesos. Si pides guardar las claves, duraciones y restricciones acordadas, las registra en el gemelo. Deja libres los intermedios y protege los fotogramas ajenos al encargo.

> `/poses` En ocho fotogramas de 100 ms, prepara la lámpara erguida en 1 e inclinada en 5. Mantén la base fija y deja que la pantalla siga al segundo brazo.

## /transicion

Completa los huecos entre claves existentes. Puede usar trayectorias, pausas, cambios de forma o redibujado según la intención. Preserva los extremos y el ritmo acordado. Si faltan claves o una celda ocupada o vinculada afectaría a trabajo fuera del encargo, se detiene antes de sobrescribirlo.

> `/transicion` Completa 2–4 y 6–8. Haz que la pantalla se retrase ligeramente al subir. Vuelve a la posición inicial sin duplicar el fotograma 1.

## /validar-animacion

Revisa el rango, el sentido de reproducción, las duraciones y las transiciones efectivas. Comprueba los apoyos y pivotes cuando estén definidos. Distingue una pausa intencional de una posible duplicación y revisa el cierre según el tipo de ciclo. Informa los pares afectados sin corregirlos.

> `/validar-animacion` Comprueba el ciclo de la lámpara, incluido el paso 8 → 1. Verifica la duración de 800 ms y si la base se desplaza.

Las dos validaciones son de solo lectura. Sin gemelo o maestro indican qué se puede medir y qué falta para emitir un juicio. Las ediciones devuelven el identificador del respaldo previo.

# Seis comandos de pixel art

El orden sugerido para una animación completa será `/boceto` → `/espinas` → `/validar` → `/poses` → `/transicion` → `/validar-animacion`. Para un dibujo estático bastará con llegar a `/validar`. Se podrá repetir, saltar o ejecutar cualquier comando sobre material existente.

Cada invocación terminará con su resultado y, cuando proceda, una sugerencia del siguiente paso. El servidor no lo ejecutará automáticamente. La barra representa la invocación desde el cliente. Los nombres de los prompts MCP se registrarán sin ella.

## /boceto

Define la silueta, la escala y las masas principales en una capa editable. Usa el lienzo existente o las dimensiones indicadas para uno nuevo. Conserva el trabajo previo y deja el acabado para después.

> `/boceto` Crea zarek-idle.aseprite de 32 × 32 px. Vista lateral, pies en la fila 29 y espacio libre para la espada.

## /espinas

Traza la línea de acción y el esqueleto guía. Marca articulaciones, apoyos y pivotes en una capa separada que pueda ocultarse. Adapta la estructura al sujeto. En una criatura con cola, por ejemplo, marca los segmentos de la cola y su unión con la pelvis.

> `/espinas` En el fotograma 1 marca columna, hombros, cadera, rodillas y pivote del arma. Conserva el pie de apoyo.

## /validar

Inspecciona el dibujo frente al diseño. Comprueba límites, silueta, proporciones, paleta, píxeles aislados y coherencia de los pivotes disponibles. Separa los defectos medibles de las observaciones visuales. Devuelve ubicación, evidencia y corrección sugerida sin modificar archivos.

> `/validar` Comprueba si la espada sale del lienzo y si el personaje respeta los seis colores del maestro.

## /poses

Construye o ajusta las poses clave en los fotogramas elegidos. Mantiene los apoyos, los pivotes y el volumen del sujeto. Identifica las claves y su duración en el gemelo. Respeta los fotogramas ajenos al alcance pedido.

> `/poses` Prepara un ciclo de ocho fotogramas. Marca reposo en 1 e inhalación máxima en 5. Mantén los pies fijos.

## /transicion

Completa los intermedios entre claves existentes. Respeta los extremos, la trayectoria, la exposición y la cuadrícula de píxeles. Si faltan extremos o hay celdas ocupadas sin permiso para sustituirlas, indica cuáles y conserva el original.

> `/transicion` Completa 2–4 y 6–8. Regresa a la pose 1 sin repetirla al final.

## /validar-animacion

Revisa el rango o la etiqueta indicados. Compara fotogramas, duraciones, apoyos, saltos de posición, cambios de volumen y continuidad. Comprueba el paso del último al primero solo en ciclos. Informa los pares afectados y distingue una pausa intencional de una duplicación sospechosa. Es una operación de lectura.

> `/validar-animacion` Revisa el ciclo de reposo de 1 a 8. Señala deslizamientos de los pies y el cambio entre 8 y 1.

Las validaciones pueden trabajar sin gemelo. En ese caso indicarán qué reglas faltan y qué se ha podido medir. Consulta [cómo se resuelve el diseño](archivos-gemelos.md).

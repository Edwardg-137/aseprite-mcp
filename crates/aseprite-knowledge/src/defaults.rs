//! Cuatro skills de partida. Se escriben solo si el archivo todavía no existe.

pub(crate) struct DefaultSkill {
    pub slug: &'static str,
    pub title: &'static str,
    pub tags: &'static [&'static str],
    pub skills: &'static [&'static str],
    pub lines: &'static [&'static str],
}

pub(crate) fn default_skills() -> &'static [DefaultSkill] {
    &[
        DefaultSkill {
            slug: "character",
            title: "Animación de personajes",
            tags: &[
                "personaje",
                "combate",
                "ataque",
                "salto",
                "caminar",
                "smear",
            ],
            skills: &["idle", "general"],
            lines: &[
                "# Animación de personajes",
                "",
                "- Anota las poses clave antes de dibujar. Un salto es agacharse, estirarse al despegar, ir en el aire y aplastarse al caer. Un ataque es preparación, golpe y recuperación. Un ataque ocupa 4-6 frames, un salto 5-7 y una caminata 6-8.",
                "- Dibuja cada pose clave en su propio frame. Con `copy_frames` parte de la pose anterior, borra con `erase_region` lo que se mueve y redibújalo. No pintes el miembro nuevo encima del viejo.",
                "- En un gesto grande participa todo el cuerpo: el peso se desplaza, el torso se inclina o gira y la cabeza sigue al torso. En un gesto pequeño deja al menos 1 px de balanceo o inclinación. Los pies siguen en la misma línea de suelo salvo que el personaje esté en el aire.",
                "- Reutiliza las cajas de píxeles del dibujo quieto: la cabeza conserva alto y ancho en todos los frames. Compruébalo con `view_sprite` (`scale` 6, `onion_before` y `onion_after`), `get_sprite_info` con `include_bounds` (la subida y la bajada deberían reflejarse) y `compare_frames` (`layer` y `region` aíslan una parte). Un 0 % significa que no cambió. Una caja de cambio que cubre todo el sprite en un gesto pequeño significa que se desplazó.",
                "- Añade anticipación antes de los gestos grandes: inclinarse atrás antes de un golpe, agacharse antes de un salto.",
                "- Aplasta en el impacto y estira en el movimiento rápido, manteniendo el volumen parecido. Los cuerpos blandos (slime, gelatina) se deforman mucho más, un 30-50 % de su tamaño, y cambian de forma en cada frame del aire, no solo al despegar y al aterrizar.",
                "- En un movimiento muy rápido usa un solo frame de smear en lugar de intermedios: los colores del arma o del miembro estirados a lo largo del arco, un frame, 50-80 ms.",
                "- Varía el tiempo con `set_frame_duration`: 80-120 ms en los frames normales, 150-250 ms en la pausa de anticipación y 50-80 ms en el golpe.",
                "- `color_stats` en cada frame debe informar la misma cantidad de colores y los mismos colores. Si uno se desvía, usa `set_palette` con tus rampas y `quantize_palette`.",
                "- Contorno: un solo color oscuro es lo más seguro por debajo de 32 px. En sprites mayores el contorno puede ser más claro en la luz y más oscuro en la sombra, pero siempre es más oscuro que el relleno que bordea y que el fondo. `outline` traza 1 px.",
                "- Los bucles de espera y de caminata tienen que cerrar: el último frame enlaza con el frame 1. Para la respiración, `set_tag` con `direction` `pingpong`.",
                "- Usa `tween_cels`, `offset_cels` u `oscillate_cels` solo para objetos rígidos y movimiento secundario (balanceo, respiración, pelo, capas), nunca como el movimiento principal.",
                "- Marca el rango con `set_tag` y revísalo con `view_sprite` (`frames` con el rango, por ejemplo 1-8). Un GIF no se inspecciona frame a frame. `export_sprite` con `kind` `gif`, `scale`, `background` o `tag` es la entrega final.",
                "- Pasa `audit_animation` para detectar cels ausentes y problemas de capas.",
                "- Ejemplo, un tajo de 4 frames: 1) preparación, el cuerpo se echa atrás y la espada queda detrás de la cabeza, 180 ms; 2) golpe, la espada barre hacia delante como un arco de smear, 60 ms; 3) extensión, brazo y espada del todo hacia delante y el torso girado, 100 ms; 4) recuperación, espada baja y el peso se asienta, 120 ms.",
            ],
        },
        DefaultSkill {
            slug: "idle",
            title: "Bucles de espera y respiración",
            tags: &["idle", "respiración", "pose", "bucle", "personaje"],
            skills: &["character"],
            lines: &[
                "# Bucles de espera y respiración",
                "",
                "- Una espera es un bucle de respiración de 2 a 6 frames, nunca una pose congelada. Un luchador espera antes y después de cada ataque, y el ataque sale de la pose de espera y vuelve a ella.",
                "- Postura: los pies a la anchura de los hombros o más juntos, y las rodillas casi rectas. Una postura abierta con las rodillas dobladas se lee como un baile en cuanto se balancea.",
                "- Respiración: torso, hombros y cabeza suben y bajan 1 px juntos, en el mismo frame. La cabeza se mueve con los hombros. Solo el pelo, la tela y las capas se retrasan un frame.",
                "- Cuando las caderas bajan 1 px, las rodillas se doblan hacia delante 1 px. Los pies no se mueven.",
                "- Los brazos y un arma sostenida siguen a los hombros 1 px. La punta del arma puede retrasarse un frame, como la tela.",
                "- Tiempos: 150-300 ms por frame con `set_frame_duration`. Cierra el bucle: el último frame enlaza con el frame 1. `set_tag` con `direction` `pingpong` encaja en una respiración de 2 o 3 frames.",
                "- Comprueba con `compare_frames` (`layer` y `region` sobre los pies) que los pies no cambian, y con `get_sprite_info` (`include_bounds`) que la coronilla se mueve 1 px como máximo.",
            ],
        },
        DefaultSkill {
            slug: "environment",
            title: "Animación de entorno y fondo",
            tags: &["entorno", "escena", "fondo", "efectos", "bucle"],
            skills: &["general"],
            lines: &[
                "# Animación de entorno y fondo",
                "",
                "- Elige la paleta primero con `set_palette` (colores o un preset) para que todas las capas la compartan.",
                "- Mantén el fondo con menos contraste y menos saturación que el primer plano, para que los personajes se lean encima.",
                "- Construye la escena base una vez y cópiala con `copy_sprite` para las variantes.",
                "- Copia las capas quietas (cielo, montañas, suelo) al resto de frames con `copy_frames`.",
                "- Anima solo las capas que se mueven (nubes, pájaros, agua). `tween_cels` y `offset_cels` encajan bien aquí.",
                "- Los bucles tienen que casar: el último frame enlaza con el primero. Revísalo con `view_sprite` (`onion_before` y `onion_after`).",
                "- Trae un dibujo ya exportado a otra escena con `import_layer`.",
                "- Marca los bucles con `set_tag` y saca un GIF con `export_sprite` (`kind` `gif`) para comprobar el ritmo.",
                "- Pasa `audit_animation` para validar la cobertura de capas y los solapes.",
            ],
        },
        DefaultSkill {
            slug: "general",
            title: "Principios generales de animación",
            tags: &["general", "claves", "tiempos", "auditoría"],
            skills: &[],
            lines: &[
                "# Principios generales de animación",
                "",
                "- Planea primero las poses o estados clave y dibuja cada uno en su propio frame.",
                "- Redibuja lo que cambia entre claves. Mueve o interpola cels con `tween_cels`, `offset_cels` u `oscillate_cels` solo en partes rígidas y en el movimiento secundario.",
                "- Pasa `layer` en las herramientas de dibujo para no depender del cel activo.",
                "- Copia las capas quietas a todo el rango con `copy_frames`.",
                "- Varía la duración con `set_frame_duration`: sostén más tiempo los frames importantes.",
                "- Usa `set_tag` para los rangos del bucle y saca una vista previa pronto con `export_sprite`.",
                "- Pasa `audit_animation` para validar la cobertura de capas y los solapes.",
            ],
        },
    ]
}

pub(crate) fn join_lines(lines: &[&str]) -> String {
    lines.join("\n")
}

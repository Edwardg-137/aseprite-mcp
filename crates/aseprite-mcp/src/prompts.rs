//! Siete prompts MCP artísticos independientes y de lectura pura en `prompts/get`.

use crate::AsepriteMcpServer;
use rmcp::{
    handler::server::{router::prompt::PromptRouter, wrapper::Parameters},
    model::{GetPromptResult, PromptMessage, Role},
    prompt, prompt_router,
    schemars::{self, JsonSchema},
};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BocetoArgs {
    /// Ruta del archivo .aseprite o .ase existente o por crear.
    #[serde(default)]
    filename: Option<String>,
    /// Encargo artístico o técnico puntual del usuario.
    #[serde(default)]
    request: Option<String>,
    /// Capa o ruta jerárquica editable donde plantear el boceto.
    #[serde(default)]
    layer: Option<String>,
    /// Región opcional x,y,ancho,alto dentro del lienzo.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EspinasArgs {
    /// Ruta del archivo .aseprite o .ase existente o por crear.
    #[serde(default)]
    filename: Option<String>,
    /// Descripción del sujeto, articulaciones, apoyos o lienzo pedido.
    #[serde(default)]
    request: Option<String>,
    /// Ruta de la capa de imagen normal destinada a dibujar la guía ocultable.
    #[serde(default)]
    layer: Option<String>,
    /// Fotograma de referencia en base 1 para registrar la estructura.
    #[serde(default)]
    frame: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcabadoArgs {
    /// Ruta del archivo .aseprite o .ase sobre el que intervenir.
    #[serde(default)]
    filename: Option<String>,
    /// Retoque puntual solicitado y elementos que deben conservarse.
    #[serde(default)]
    request: Option<String>,
    /// Capa o ruta jerárquica editable que delimita el acabado.
    #[serde(default)]
    layer: Option<String>,
    /// Fotograma único o rango inclusivo en base 1, por ejemplo 2-5.
    #[serde(default)]
    frames: Option<String>,
    /// Región opcional x,y,ancho,alto a la que restringir los cambios.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidarArgs {
    /// Ruta del archivo .aseprite o .ase a inspeccionar en modo de solo lectura.
    #[serde(default)]
    filename: Option<String>,
    /// Aspectos concretos, reglas o excepciones intencionales que revisar.
    #[serde(default)]
    request: Option<String>,
    /// Capa o ruta jerárquica opcional en la que centrar la revisión.
    #[serde(default)]
    layer: Option<String>,
    /// Fotograma en base 1 que revisar; por omisión se inspecciona el trabajo relevante.
    #[serde(default)]
    frame: Option<String>,
    /// Región opcional x,y,ancho,alto para acotar mediciones de píxeles.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PosesArgs {
    /// Ruta del archivo .aseprite o .ase donde definir estados clave y ritmo.
    #[serde(default)]
    filename: Option<String>,
    /// Acción, claves, pausas, apoyos o duraciones solicitadas.
    #[serde(default)]
    request: Option<String>,
    /// Fotogramas clave o rango de trabajo en base 1.
    #[serde(default)]
    frames: Option<String>,
    /// Etiqueta de animación opcional que crear o actualizar.
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TransicionArgs {
    /// Ruta del archivo .aseprite o .ase con claves ya presentes.
    #[serde(default)]
    filename: Option<String>,
    /// Trayectoria, ritmo, retardo secundario o tipo de intermedio pedido.
    #[serde(default)]
    request: Option<String>,
    /// Huecos intermedios o rango entre claves en base 1, por ejemplo 2-4.
    #[serde(default)]
    frames: Option<String>,
    /// Capa o ruta jerárquica opcional si la transición se limita a una pieza.
    #[serde(default)]
    layer: Option<String>,
    /// Etiqueta opcional para contextualizar el tramo o el ciclo.
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidarAnimacionArgs {
    /// Ruta del archivo .aseprite o .ase cuya secuencia se revisará sin escribir.
    #[serde(default)]
    filename: Option<String>,
    /// Criterios del movimiento, cierre de ciclo, apoyos o pausas previstas.
    #[serde(default)]
    request: Option<String>,
    /// Rango opcional de fotogramas en base 1 a auditar.
    #[serde(default)]
    frames: Option<String>,
    /// Etiqueta opcional cuyo sentido de reproducción y duración se evaluarán.
    #[serde(default)]
    tag: Option<String>,
}

const PRECEDENCE_AND_NEUTRALITY: &str = "\
## Precedencia artística y neutralidad
- Resuelve cada decisión artística en este orden estricto: 1) `solicitud` actual del usuario, 2) `gemelo` del trabajo (`<nombre>.design.md`), 3) `maestro` enlazado (`master-<nombre>.design.md`).
- Todo rasgo ausente en los tres niveles queda abierto: no impongas estética, orientación, perspectiva, resolución, anatomía, proporciones, paleta, contorno, sombreado, tramado, ritmo ni nivel de detalle.
- Los valores predeterminados técnicos del servidor jamás definen reglas visuales. No traslades decisiones ni colores de un proyecto o maestro a otro.";

const VISUAL_REFERENCES_POLICY: &str = "\
## Referencias visuales y capacidad del cliente
- Citar una ruta en `Referencias`, adjuntar una imagen o importar una capa no autoriza deducir ni copiar su estilo. Analiza una referencia únicamente si el usuario lo pide de forma expresa y limítate a los rasgos autorizados:
  1. **Descripción puntual**: observa la imagen del cliente o `view_sprite` en memoria (sin `output_filename`) y responde solo con texto, sin escribir ni modificar archivos.
  2. **Aplicación puntual**: usa el rasgo autorizado solo en la edición actual del trabajo, sin guardar reglas permanentes en el gemelo ni en el maestro.
  3. **Persistencia explícita**: llama a `update_design` únicamente cuando el usuario pida guardar la regla e indique el documento de destino (gemelo o maestro), registrando valor, fuente/procedencia y alcance autorizado.
- Si la imagen es inaccesible o el cliente carece de entrada visual para mostrarla al modelo, informa esa limitación con claridad, no inventes atributos visuales y deja abiertos los rasgos que dependan de ella.";

const EDIT_STOP_AND_SNAPSHOTS: &str = "\
## Condiciones de parada, respaldos y cierre
- Si falta un dato imprescindible para actuar (como `filename` o medidas de un lienzo nuevo), pide únicamente ese dato antes de escribir.
- Detente sin modificar archivos si la ruta de capa es ambigua, si una capa está bloqueada o es de referencia, o si una celda vinculada o paleta compartida afectaría fotogramas o piezas fuera del alcance pedido.
- Conserva el primer `snapshot_id` devuelto por la primera escritura (estado previo al comando) y anota cada llamada confirmada. Si una llamada posterior falla o encuentra un conflicto externo, detente de inmediato, informa qué quedó guardado y explica cómo volver al inicio con `revert_snapshot` y ese primer `snapshot_id` (pidiendo autorización antes de `confirm_removal: true` si implicara retirar archivos nuevos).
- Resume al final los archivos afectados, el alcance intervenido y el `snapshot_id` inicial. La última línea puede sugerir un siguiente comando orientativo sin invocar otro prompt ni ejecutar llamadas adicionales.";

const READ_ONLY_CLOSURE: &str = "\
## Garantía estricta de solo lectura y cierre
- Este comando es exclusivamente de lectura: no llames a herramientas de creación, dibujo, transformación, filtros, capas, animación de escritura, importación, exportación, Lua, `update_design` ni `revert_snapshot`.
- Al usar `view_sprite`, hazlo siempre en memoria: queda prohibido pasar `output_filename`. No crees fichas `.design.md`, carpetas `.aseprite-backups/` ni archivos derivados.
- Funciona aunque no existan gemelo ni maestro: indica qué se puede medir directamente en el sprite y qué reglas faltan para emitir un juicio de diseño.
- La última línea puede sugerir un siguiente comando orientativo sin invocar otro prompt ni ejecutar correcciones automáticas.";

fn clean(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn format_context(fields: &[(&str, Option<&str>)]) -> String {
    let mut lines = Vec::new();
    for (label, value) in fields {
        if let Some(v) = clean(*value) {
            lines.push(format!("- `{label}`: {v}"));
        }
    }
    if lines.is_empty() {
        "- Sin argumentos explícitos en la invocación; revisa el mensaje del usuario y solicita solo el dato imprescindible que falte (por ejemplo `filename`).".to_string()
    } else {
        lines.join("\n")
    }
}

fn build_prompt(description: &str, sections: &[&str]) -> GetPromptResult {
    GetPromptResult::new(vec![PromptMessage::new_text(
        Role::User,
        sections.join("\n\n"),
    )])
    .with_description(description)
}

impl AsepriteMcpServer {
    pub(crate) fn prompts() -> PromptRouter<Self> {
        Self::prompt_router()
    }
}

#[prompt_router]
impl AsepriteMcpServer {
    #[prompt(
        name = "boceto",
        description = "Plantea la composición inicial en una capa editable, respetando el propósito, el lienzo y una estructura previa opcional."
    )]
    async fn boceto(&self, Parameters(args): Parameters<BocetoArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/boceto` · Construcción según el encargo\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Protocolo de ejecución
1. **Lectura inicial**: si se conoce `filename`, consulta `read_design` para conocer sujeto, estilo efectivo, paleta y `structure` opcional sin crear archivos. Si el sprite ya existe en disco, llama a `get_sprite_info` para respetar sus dimensiones, modo de color, capas y celdas vinculadas.
2. **Lienzo y capa editable**:
   - Si el sprite existe, conserva su ancho y alto; elige la capa editable indicada en `layer` o crea una capa de imagen nueva con `add_layer` para no pisar arte ni guías existentes.
   - Si hay que partir de cero, usa `create_canvas` solo cuando tengas `filename`, `width` y `height` explícitos (si falta alguno, pregunta únicamente ese dato).
   - Si el gemelo incluye `structure`, apóyate en sus pivotes y ejes sin exigir huesos cuando la obra no los tenga.
3. **Alternativas técnicas y contraejemplos**:
   - *Masas y silueta* (`draw_rows`, `fill_area`, `draw_polygon`, `draw_rect`, `draw_ellipse`): útiles para legibilidad rápida en iconos o figuras; contraejemplo: no añadas un contorno exterior automático de 1 px, porque en baja resolución une piezas que deben leerse separadas y contradice paisajes planteados por planos sin línea.
   - *Recorridos y ejes* (`draw_line`, `draw_path`, `draw_pixels`): útiles para mecanismos, perspectiva o encaje estructural.
   - *Continuidad modular*: si el encargo es una baldosa o mosaico repetible, comprueba con `read_pixels` que los bordes opuestos (`x = 0` con `width - 1`, o `y = 0` con `height - 1`) conecten según la dirección de repetición pedida, sin simplificar patrones ornamentales intencionales.
4. **Verificación**: revisa la composición a escala de uso con `view_sprite` en memoria (sin `output_filename`) antes de cerrar.";
        build_prompt(
            "Construcción inicial en capa editable para cualquier tipo de pixel art.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "espinas",
        description = "Crea o incorpora una jerarquía opcional de huesos, pivotes y guía ocultable desde cero o sobre un dibujo existente."
    )]
    async fn espinas(&self, Parameters(args): Parameters<EspinasArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/espinas` · Estructura jerárquica y guía ocultable\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frame", args.frame.as_deref()),
            ])
        );
        let body = "\
## Protocolo de ejecución
1. **Lectura inicial**: consulta `read_design` y, si el sprite ya existe, `get_sprite_info` para inspeccionar dimensiones, capas, grupos y fotogramas antes de tocar el archivo.
2. **Desde cero o sobre arte existente**:
   - *Lienzo nuevo*: si se pidió iniciar el archivo, llama a `create_canvas` solo con `filename`, `width` y `height` confirmados; puedes registrar el esqueleto antes de dibujar las piezas.
   - *Sobre dibujo existente*: conserva intactos los píxeles del arte. Contraejemplo crítico: si el dibujo está en una sola capa, **nunca** lo recortes ni lo dividas en subcapas a menos que el usuario pida expresamente separar piezas; puedes dejar `layer` sin vincular en los huesos o vincular solo las capas ya separadas.
3. **Guía independiente y jerarquía en el gemelo**:
   - Crea o reutiliza una capa de imagen normal dentro de un grupo ocultable (por ejemplo con `add_group` y `add_layer`, evitando capas de referencia protegidas) y traza ejes y pivotes con `draw_line`, `draw_path` o `draw_pixels`.
   - Registra `structure` en el gemelo mediante `update_design` indicando `frame` de referencia (base 1), `guide`, `support` fijo si aplica y `bones` con nombres únicos, una sola raíz sin `parent`, padres existentes sin ciclos y coordenadas enteras `[x, y]` (se admiten pivotes con coordenadas coincidentes en piezas pequeñas diferenciados por nombre).
   - No impongas anatomía humanoide en mecanismos, criaturas distintas o efectos; una obra sin articulaciones puede prescindir de esqueleto.
4. **Verificación**: comprueba con `set_layer_props` (`visible: false`) o `view_sprite` en memoria que la guía puede ocultarse dejando el arte original intacto (las exportaciones excluyen la guía declarada en el gemelo automáticamente).";
        build_prompt(
            "Estructura opcional de huesos, pivotes y guía ocultable en el gemelo y el lienzo.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "acabado",
        description = "Termina o retoca únicamente la capa, región y fotogramas indicados, preservando el resto del trabajo."
    )]
    async fn acabado(&self, Parameters(args): Parameters<AcabadoArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/acabado` · Intervención selectiva por alcance\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frames", args.frames.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Protocolo de ejecución
1. **Inspección previa del alcance**: llama a `read_design` y `get_sprite_info` (y `audit_animation` con `report_cels: true` si hay varios fotogramas) para verificar modo de color, paleta, bloqueos y celdas vinculadas. Toma referencia previa con `read_pixels`, `color_stats` y `view_sprite` en memoria.
2. **Frontera estricta de edición**:
   - Acota toda llamada a la `layer`, `region` (`x,y,ancho,alto`) y `frame`/`end_frame` pedidos.
   - Si una celda está vinculada a fotogramas fuera de `frames`, o si un cambio en modo indexado o `quantize_palette`/`set_palette` exigiría `confirm_global: true` afectando colores compartidos fuera del encargo, **detente y consulta** antes de modificar.
3. **Selección de técnica y contraejemplos**:
   - *Retoque puntual de grupos, uniones, luz o materiales*: prefiere `draw_pixels`, `draw_rows`, `draw_line` o `replace_color` local cuando un filtro alteraría bordes vecinos.
   - *Filtros locales* (`outline`, `dither`, `adjust_color`, `apply_convolution`): aplícalos únicamente cuando concuerden con el encargo. Contraejemplos: el tramado Bayer (`dither`) o el suavizado (`blur-3x3`) pueden ensuciar siluetas diminutas o destruir grano, rugosidad y escalones deliberados; `outline` no debe añadirse si el proyecto o la pieza pide bordes sin línea. Un acabado también puede consistir en retirar detalle sobrante.
4. **Comprobación posterior**: revisa con `view_sprite` en memoria y `color_stats`/`read_pixels` que fuera del alcance no cambiaron píxeles, paleta compartida, duraciones, pivotes ni vínculos.";
        build_prompt(
            "Acabado y retoque local acotado a capa, región y rango de fotogramas.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "validar",
        description = "Revisa un dibujo o mosaico en modo de solo lectura, separando mediciones, reglas explícitas y observaciones visuales."
    )]
    async fn validar(&self, Parameters(args): Parameters<ValidarArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/validar` · Revisión estática de solo lectura\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frame", args.frame.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Protocolo de inspección (solo lectura)
1. **Recopilación de evidencia sin escritura**:
   - Consulta `read_design` (si no hay gemelo ni maestro, continúa sin crear archivos) y `get_sprite_info` (`include_bounds: true`).
   - Según el encargo, mide con `get_palette`, `color_stats`, `lint_sprite`, `read_pixels`, `get_tilemap` y `list_slices`, e inspecciona la imagen compuesta con `view_sprite` en memoria (nunca pases `output_filename`).
2. **Evaluación según el propósito y contraejemplos**:
   - *Mosaicos repetibles*: contrasta con `read_pixels` las filas o columnas de borde (`x = 0` frente a `width - 1`, `y = 0` frente a `height - 1`) en los ejes que deban repetir.
   - *Píxeles aislados y bordes*: usa `lint_sprite` como evidencia localizada por capa y coordenada, no como fallo automático. Contraejemplo: un píxel aislado puede ser un reflejo en el agua, brillo especular o textura intencional; solo márcalo como incumplimiento si contradice una regla expresa (como una región reservada transparente o masas planas sin ruido).
   - No exijas contorno, simetría, anatomía, sombreado ni suavizado si ni la solicitud ni el diseño los piden.
3. **Estructura obligatoria del informe**:
   - **Datos medidos**: dimensiones, modo, conteo de colores, hallazgos con capa y coordenada exacta `(x, y)`.
   - **Contraste con reglas explícitas**: qué cumple o contradice la solicitud, el gemelo o el maestro (citando la procedencia).
   - **Observaciones visuales e incertidumbre**: lecturas de silueta o contraste sujetas a interpretación artística, más sugerencias sin ejecutarlas.
   - **Aspectos no verificables**: datos o reglas ausentes (o límite visual del cliente si aplica).";
        build_prompt(
            "Auditoría estática de solo lectura con evidencia por capa y coordenada.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                READ_ONLY_CLOSURE,
            ],
        )
    }

    #[prompt(
        name = "poses",
        description = "Define fotogramas clave, apoyos y ritmo de una animación con o sin esqueleto, dejando libres los intermedios."
    )]
    async fn poses(&self, Parameters(args): Parameters<PosesArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/poses` · Estados clave y ritmo\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = "\
## Protocolo de ejecución
1. **Lectura inicial**: consulta `read_design` y `get_sprite_info` (y `audit_animation` con `report_cels: true` si ya existen varios fotogramas) para conocer estructura, etiquetas, duraciones actuales y celdas vinculadas.
2. **Construcción de claves según la naturaleza de la obra**:
   - *Con estructura de huesos en el gemelo*: usa `place_cel` con `bone_rotations` calculados respecto al fotograma de referencia (`structure.frame`) para propagar giros de padre a descendientes sin acumular deriva, manteniendo fijo el apoyo declarado en `support`. Si `add_frames` o `duplicate_frames` copiaron celdas del fotograma previo, comprueba que no sean trabajo ajeno antes de pasar `overwrite: true` en `place_cel`.
   - *Poses manuales o cambios de escorzo*: prepara los fotogramas necesarios con `add_frames`, `duplicate_frames` o `copy_frames` y redibuja la silueta en las capas editables correspondientes.
   - *Efectos y piezas sin huesos* (destellos, pulsos, mecanismos simples, cambios de luz): define las claves variando área, posición, opacidad o color sin exigir ni crear esqueleto.
3. **Ritmo, registro y contraejemplos**:
   - Ajusta tiempos con `set_frame_duration` y etiquetas con `set_tag` solo cuando el ritmo o el rango estén definidos en el encargo o el diseño; no impongas 100 ms ni 12/24 fps por defecto, ni fuerces elasticidad orgánica en movimientos mecánicos o abstractos.
   - Registra las claves, duraciones y restricciones acordadas en `animation` del gemelo mediante `update_design` cuando proceda.
   - Contraejemplo crítico: **no rellenes de oficio los fotogramas intermedios** en este paso ni modifiques claves o etiquetas ajenas al encargo.
4. **Verificación**: revisa las claves y tiempos con `get_sprite_info` y `view_sprite` en memoria (sin `output_filename`).";
        build_prompt(
            "Definición de fotogramas clave, apoyos y duraciones sin rellenar intermedios.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "transicion",
        description = "Completa los fotogramas intermedios entre claves existentes preservando extremos, ritmo y trabajo ajeno."
    )]
    async fn transicion(&self, Parameters(args): Parameters<TransicionArgs>) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/transicion` · Intermedios entre claves\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("layer", args.layer.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = "\
## Protocolo de ejecución
1. **Verificación previa de extremos y huecos**:
   - Consulta `read_design`, `get_sprite_info` y `audit_animation` (`report_cels: true`) sin exigir haber ejecutado antes `/espinas` ni `/poses` (las claves pueden haberse dibujado a mano).
   - Confirma cuáles son los fotogramas clave de origen y destino y qué huecos intermedios existen. Si falta alguno de los dos extremos, si las claves son consecutivas (sin huecos libres) o si en el rango intermedio hay celdas ocupadas con trabajo ajeno o vinculadas fuera del encargo, **detente antes de sobrescribir o insertar fotogramas** y pide confirmación precisa (usa `overwrite: true` en `place_cel` o `tween_cels` solo cuando las celdas intermedias sean copias provisionales autorizadas para este tramo).
2. **Elección del método de transición y contraejemplos**:
   - *Transformación de celda* (`tween_cels`, `offset_cels`, `oscillate_cels`): adecuada para desplazamientos rectilíneos, pulsos de opacidad o escalado simple conservando ambas claves intactas.
   - *Arcos articulados y acción secundaria*: usa `place_cel` con `bone_rotations` progresivos (permitiendo desfase o retardo en piezas hijas, como una pantalla que sigue al brazo) y retoca píxeles si la unión lo requiere. Contraejemplo: no interpoles un giro amplio alrededor de un pivote como traslación rígida con `tween_cels`, porque aplana el arco y desconecta la articulación.
   - *Redibujado por píxeles*: empléalo cuando cambien la silueta, las oclusiones, los barridos o el subpíxel por variación de color.
   - En un ciclo cerrado `1..N`, evita duplicar en `N` la pose idéntica de `1` salvo que el encargo pida una pausa expresa en el cierre.
3. **Comprobación posterior**: verifica con `compare_frames`, `get_sprite_info` y `view_sprite` en memoria (con `onion_before`/`onion_after` si ayuda, nunca `output_filename`) que los extremos y la exposición total en `ms` se conservaron intactos.";
        build_prompt(
            "Construcción de intermedios entre claves respetando extremos, arcos y exposición.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "validar-animacion",
        description = "Audita en modo de solo lectura el orden de reproducción, tiempos, apoyos, pausas y continuidad de una secuencia."
    )]
    async fn validar_animacion(
        &self,
        Parameters(args): Parameters<ValidarAnimacionArgs>,
    ) -> GetPromptResult {
        let ctx = format!(
            "# Comando `/validar-animacion` · Auditoría temporal y de continuidad (solo lectura)\n\n## Entradas recibidas\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = "\
## Protocolo de inspección (solo lectura)
1. **Orden real de reproducción y tiempos**:
   - Consulta `read_design` (si falta el gemelo, continúa sin crear archivos) y `get_sprite_info` para obtener fotogramas, `durations_ms`, etiquetas y sentido (`Forward`, `Reverse`, `PingPong`, `PingPongReverse`), además de `list_slices` si hay pivotes.
   - Resuelve la secuencia efectiva de pares consecutivos según el sentido de la etiqueta o el rango pedido. Evalúa el paso de cierre (`fin → inicio`, como `8 → 1`) **únicamente** si la etiqueta, el diseño o la solicitud indican que es un ciclo.
2. **Evidencia por celdas, pares y apoyos**:
   - Llama a `audit_animation` con `report_cels: true` para distinguir celdas vinculadas, ausencias y desplazamientos por capa, y usa `compare_frames` sobre los pares efectivamente reproducidos.
   - Revisa puntos concretos con `read_pixels` y `view_sprite` en memoria (`onion_before`/`onion_after` opcionales, prohibido `output_filename`).
3. **Criterios de diagnóstico y contraejemplos**:
   - *Pausa intencional frente a duplicado accidental*: `changed_pixels == 0` respaldado por una celda vinculada o una retención prevista en el diseño es una pausa válida; dos celdas independientes idénticas sin pausa acordada se señalan como posible duplicación indicando cuántos `ms` acumulan.
   - *Apoyos y pivotes*: una diferencia global entre fotogramas no demuestra por sí sola deslizamiento. Mide las coordenadas de la pieza de apoyo (`support`) y distingue una deriva involuntaria de 1 px en lienzo fijo frente a un desplazamiento coherente con movimiento de cámara o entorno.
   - *Volumen variable*: en un destello, humo o efecto abstracto, cambiar de área o desaparecer puede ser el objetivo del encargo, no un defecto.
4. **Estructura obligatoria del informe**:
   - **Rango, sentido y duración total (`ms`)** efectivamente evaluados.
   - **Hallazgos por par de fotogramas (`A → B`)**, capa y coordenadas con la evidencia medida.
   - **Contraste con reglas explícitas** (gemelo, maestro o solicitud) frente a **observaciones con incertidumbre** y datos ausentes, sin modificar archivos.";
        build_prompt(
            "Revisión de solo lectura de tiempos, sentido, apoyos, pausas y cierre de animación.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                body,
                READ_ONLY_CLOSURE,
            ],
        )
    }
}

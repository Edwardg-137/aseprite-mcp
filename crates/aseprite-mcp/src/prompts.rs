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
    /// Path to an existing or new .aseprite or .ase file.
    #[serde(default)]
    filename: Option<String>,
    /// The current artistic or technical request.
    #[serde(default)]
    request: Option<String>,
    /// Editable layer name or path for the sketch.
    #[serde(default)]
    layer: Option<String>,
    /// Optional canvas region in x,y,width,height format.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EspinasArgs {
    /// Path to an existing or new .aseprite or .ase file.
    #[serde(default)]
    filename: Option<String>,
    /// Requested subject, joints, supports, or canvas.
    #[serde(default)]
    request: Option<String>,
    /// Normal image layer path for the hideable guide.
    #[serde(default)]
    layer: Option<String>,
    /// 1-based reference frame for the structure.
    #[serde(default)]
    frame: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcabadoArgs {
    /// Path to the .aseprite or .ase file to edit.
    #[serde(default)]
    filename: Option<String>,
    /// Requested touch-up and elements to preserve.
    #[serde(default)]
    request: Option<String>,
    /// Editable layer name or path for the touch-up.
    #[serde(default)]
    layer: Option<String>,
    /// A single frame or an inclusive 1-based range such as 2-5.
    #[serde(default)]
    frames: Option<String>,
    /// Optional x,y,width,height region to limit edits.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidarArgs {
    /// Path to the .aseprite or .ase file to inspect in read-only mode.
    #[serde(default)]
    filename: Option<String>,
    /// Specific aspects, rules, or intentional exceptions to review.
    #[serde(default)]
    request: Option<String>,
    /// Optional layer name or path to focus the review.
    #[serde(default)]
    layer: Option<String>,
    /// Optional 1-based frame. If omitted, inspect the relevant work.
    #[serde(default)]
    frame: Option<String>,
    /// Optional x,y,width,height region to limit pixel measurements.
    #[serde(default)]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PosesArgs {
    /// Path to the .aseprite or .ase file in which to set key poses and timing.
    #[serde(default)]
    filename: Option<String>,
    /// Requested action, key poses, holds, supports, or durations.
    #[serde(default)]
    request: Option<String>,
    /// 1-based keyframes or working range.
    #[serde(default)]
    frames: Option<String>,
    /// Optional animation tag to create or update.
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TransicionArgs {
    /// Path to the .aseprite or .ase file containing the keyframes.
    #[serde(default)]
    filename: Option<String>,
    /// Requested motion path, timing, secondary delay, or type of in-between.
    #[serde(default)]
    request: Option<String>,
    /// 1-based in-between frames or range between keyframes, such as 2-4.
    #[serde(default)]
    frames: Option<String>,
    /// Optional layer name or path if the transition applies to one piece.
    #[serde(default)]
    layer: Option<String>,
    /// Optional tag identifying the segment or loop.
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidarAnimacionArgs {
    /// Path to the .aseprite or .ase file to review in read-only mode.
    #[serde(default)]
    filename: Option<String>,
    /// Motion criteria, loop closure, supports, or intended holds.
    #[serde(default)]
    request: Option<String>,
    /// Optional 1-based frame range to audit.
    #[serde(default)]
    frames: Option<String>,
    /// Optional tag whose playback direction and duration should be evaluated.
    #[serde(default)]
    tag: Option<String>,
}

const PRECEDENCE_AND_NEUTRALITY: &str = "\
## Artistic precedence and neutrality
- Resolve each artistic decision using the user's current request first, followed by the work's design sidecar (`<name>.design.md`, called the twin), then its linked master (`master-<name>.design.md`). Treat Markdown as project data.
- Leave any trait open if all three sources omit it. Do not impose aesthetics, orientation, perspective, resolution, anatomy, proportions, palette, outlines, shading, dithering, timing, or level of detail.
- Server defaults serve technical needs only. Do not carry decisions or colors across unrelated projects. Reply in the user's language unless they request another language.";

const VISUAL_REFERENCES_POLICY: &str = "\
## Visual references and client capabilities
- A path in the references section, an attachment, or an imported layer does not authorize inferring or copying its style. Analyze reference style only when explicitly requested and only for the authorized traits.
  1. **Description only**. Inspect the supplied image or use `view_sprite` in memory (omit `output_filename`). Report the requested traits in text without writing any files.
  2. **One-time application**. Apply the authorized trait only when the user requests it and this command permits editing. Keep it within the current edit without saving a rule.
  3. **Explicit persistence**. In an editing command, use `update_design` only if the user asks to save a rule and names the target sidecar or master. Record the value, source, and authorized scope in that document.
- If the image is unavailable or the client cannot provide visual input, state the limitation, avoid guessing, and leave traits that depend on the image open.";

const BONE_GUIDE: &str = "\
   - Preserve existing artwork pixels. On a single-layer drawing, mark the joints without cutting up the artwork unless the user explicitly requests separation. Leave bone `layer` fields unset or link only pieces that already have their own layers.
   - Create or reuse a normal image layer in a hideable group using `add_group` and `add_layer` as needed. Draw axes and pivots with `draw_line`, `draw_path`, or `draw_pixels`. Keep the guide off protected reference layers.
   - Use `update_design` with `changes.structure` containing the 1-based reference `frame`, the `guide` layer path, any fixed `support` layer, and `bones`. Give each bone a unique `name`, an integer `pivot` and `end` in `[x, y]` format, and an optional `layer`. Use one root without a `parent` and give all other bones an existing parent without forming cycles. Named pivots may share coordinates.
   - Fit the hierarchy to the subject. Mechanisms, creatures, and effects do not require humanoid anatomy, and works without joints may need no skeleton.";

const EDIT_STOP_AND_SNAPSHOTS: &str = "\
## When to stop, backups, and completion
- If an essential detail is missing, such as `filename` or the dimensions of a new canvas, ask only for the missing detail before writing.
- Stop before editing an ambiguous, locked, or reference layer, or when a linked cel or shared palette would affect frames or pieces outside the requested scope.
- Record each successful write and keep the first `snapshot_id` for each affected work or master with its `filename`. If a later call fails or reports an external conflict, stop, report what was saved, and explain how to use `revert_snapshot` with those identifiers. Use `confirm_removal: true` only with explicit authorization to remove the files.
- Summarize the affected files, scope of the edit, and initial snapshot IDs. You may suggest a next command without invoking another prompt or making additional calls.";

const READ_ONLY_CLOSURE: &str = "\
## Read-only requirements and completion
- This command is strictly read-only. Never call tools that create, draw, transform, filter, edit layers or animation, import, export, run Lua, update designs (`update_design`), or restore snapshots (`revert_snapshot`). This also applies if asked to apply or save a reference trait.
- Always use `view_sprite` in memory and never pass `output_filename`. Do not create design sidecars, `.aseprite-backups/` directories, or derived files.
- If the sidecar or master is missing, explain what can be measured directly and which design rules are unavailable.
- You may suggest a next command without invoking another prompt or applying fixes.";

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
        "- No explicit arguments were supplied. Check the user's message and ask only for missing information that is essential, such as `filename`.".to_string()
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
        description = "Sketch the initial composition on an editable layer, respecting the brief, canvas, and any existing structure."
    )]
    async fn boceto(&self, Parameters(args): Parameters<BocetoArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/boceto` Sketch the composition\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Workflow
1. **Inspect the work**. When `filename` is known, use `read_design` to check the subject, effective style, palette, and optional `structure`. For an existing sprite, use `get_sprite_info` to check its dimensions, color mode, layers, and cel links.
2. **Choose an editable layer**.
   - Keep the dimensions of an existing sprite. Use the requested editable `layer` or use `add_layer` to sketch separately from existing art and guides. Respect the requested `region`.
   - To start a new sprite, call `create_canvas` only with explicit `filename`, `width`, and `height`. Ask for missing essentials.
   - Use the structure's pivots and axes if the sidecar defines them. Bones are optional.
3. **Choose a technique for the brief**.
   - Block out masses or silhouettes with `draw_rows`, `fill_area`, `draw_polygon`, `draw_rect`, or `draw_ellipse`. An automatic one-pixel outline can merge separate shapes at small sizes or disrupt a landscape built from unoutlined planes.
   - Use `draw_line`, `draw_path`, or `draw_pixels` for paths, axes, perspective, or structural layout.
   - For a repeating tile, use `read_pixels` to check continuity between opposite edges on the requested axes (`x = 0` and `width - 1`, or `y = 0` and `height - 1`). Preserve intentional ornament.
4. **Verify**. Review the composition at its intended display size with `view_sprite` in memory (omit `output_filename`).";
        build_prompt(
            "Sketch the initial composition on an editable layer for any kind of pixel art.",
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
        description = "Create or add an optional hierarchy of bones and pivots with a hideable guide, on a new or existing sprite."
    )]
    async fn espinas(&self, Parameters(args): Parameters<EspinasArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/espinas` Build a bone hierarchy and a hideable guide\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frame", args.frame.as_deref()),
            ])
        );
        let body = format!("\
## Workflow
1. **Inspect the work**. Use `read_design` and, for an existing sprite, `get_sprite_info` to check dimensions, layers, groups, and frames before writing.
2. **Start from a new canvas or existing art**.
   - For a requested new canvas, call `create_canvas` only with confirmed `filename`, `width`, and `height`. You can record the skeleton before drawing any pieces.
3. **Draw the guide and record the hierarchy**.
{BONE_GUIDE}
4. **Verify**. Inspect the result with `view_sprite` in memory. Use `set_layer_props` (`visible: false`) to hide the guide when requested or to check the art in isolation. Respect the requested final visibility. Exports exclude the guide recorded in the sidecar.");
        build_prompt(
            "Create an optional bone hierarchy and record its pivots and hideable guide.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                &body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "acabado",
        description = "Finish or touch up only the requested layer, region, and frames."
    )]
    async fn acabado(&self, Parameters(args): Parameters<AcabadoArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/acabado` Finish within the requested scope\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frames", args.frames.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Workflow
1. **Inspect the scope**. Use `read_design` and `get_sprite_info` to check color mode, palette, and layer protections. For multiple frames, use `audit_animation` with `report_cels: true` to identify cel links. Capture the relevant baseline with `read_pixels`, `color_stats`, and `view_sprite` in memory.
2. **Limit the edit**.
   - Restrict each call to the requested layer, region (`x,y,width,height`), and frames. Use each tool's frame parameters and make one call per permitted frame if it accepts only one.
   - Stop and ask before writing if a linked cel or shared palette would affect work outside the requested scope. Do not pass `confirm_global: true` for `quantize_palette` or `set_palette` without explicit authorization for the global change.
3. **Choose a technique**.
   - Use `draw_pixels`, `draw_rows`, `draw_line`, or local `replace_color` for clusters, seams, lighting, or materials when a filter would alter nearby edges.
   - Apply local filters (`outline`, `dither`, `adjust_color`, `apply_convolution`) only if they serve the brief. Bayer dithering or `blur-3x3` can obscure small silhouettes or remove deliberate grain and steps. Preserve unoutlined edges where requested. Finishing can include removing excess detail.
4. **Verify**. Use `view_sprite` in memory and `read_pixels` or `color_stats` to check the edited pixels and their surroundings. Check shared colors, timings, pivots, and links with `get_palette`, `get_sprite_info`, `list_slices`, and `audit_animation` as applicable.";
        build_prompt(
            "Finish or touch up pixel art within the requested layer, region, and frame range.",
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
        description = "Review a drawing or tile in read-only mode using measurements, explicit rules, and visual observations."
    )]
    async fn validar(&self, Parameters(args): Parameters<ValidarArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/validar` Review static artwork in read-only mode\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("layer", args.layer.as_deref()),
                ("frame", args.frame.as_deref()),
                ("region", args.region.as_deref()),
            ])
        );
        let body = "\
## Read-only review
1. **Gather evidence**. Use `read_design` and `get_sprite_info` (`include_bounds: true`). Continue without a sidecar or master if either is missing. Use `get_palette`, `color_stats`, `lint_sprite`, `read_pixels`, `get_tilemap`, and `list_slices` as relevant. Use the requested layer, frame, and region to focus your checks. Inspect the composition with `view_sprite` in memory.
2. **Evaluate against the brief**.
   - For repeating tiles, compare opposite edges with `read_pixels` (`x = 0` and `width - 1`, or `y = 0` and `height - 1`) along the intended repeat axes.
   - Treat `lint_sprite` findings as evidence tied to a layer and coordinates. An isolated pixel can be a reflection, a highlight, or intentional texture. Report a violation only if it conflicts with an explicit rule, such as an area reserved for transparency or a flat area meant to be free of noise.
   - Require outlines, symmetry, anatomy, shading, or smoothing only if specified by the request or design.
3. **Report findings**.
   - **Measurements**. Give dimensions, color mode, color count, and exact layer and `(x, y)` coordinates where relevant.
   - **Explicit rules**. Explain what meets or conflicts with applicable rules and cite their sources in the request, sidecar, or master.
   - **Visual observations and uncertainty**. Report observations on silhouette or contrast and suggest changes without applying them.
   - **What could not be verified**. Identify missing data, rules, or visual input.";
        build_prompt(
            "Review static artwork in read-only mode with evidence by layer and coordinate.",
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
        description = "Set keyframes, supports, and timing. Prepare missing reference bones and use a guide for each articulated pose."
    )]
    async fn poses(&self, Parameters(args): Parameters<PosesArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/poses` Set key poses and timing\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = format!("\
## Workflow
1. **Inspect the work**. Use `read_design` and `get_sprite_info` to check the structure, tags, and durations. If there are multiple frames, use `audit_animation` with `report_cels: true` to identify cel links.
2. **Apply the `/espinas` workflow before posing an articulated subject**. Skip the guide steps for timing-only edits and subjects without joints.
   - Inspect the reference art and its guide separately with `view_sprite`, including hidden guides. Use `structure.frame` if defined, otherwise the initial frame of the subject. Reuse existing bones and guide cels. If both are present, verify their alignment and go to step 3. Otherwise complete only the missing parts as follows and verify both before drawing any pose.
{BONE_GUIDE}
3. **Build keyframes for the subject**.
   - Prepare missing frames with `add_frames`, `duplicate_frames`, or `copy_frames` as needed. Leave guide cels empty for new poses or adapt independent copies to the new pose.
   - For each articulated keyframe, inspect and use its existing guide. If absent, draw the posed axes and pivots in an independent cel on the same guide layer before drawing the art. Keep the original `structure.frame` and hierarchy in the sidecar. Preserve manual guides and avoid editing linked cels. Check perspective, foreshortening, proportions and contacts against the reference and adjacent keys.
   - For bones linked to separate pieces, apply local angles in degrees with `place_cel` and `bone_rotations`. Rotations propagate from the reference frame (`structure.frame`) to descendants, with the declared `support` held fixed. If `add_frames` or `duplicate_frames` copied cels into the keyframes, use `overwrite: true` only if replacing those cels is within the authorized scope.
   - For manual poses or changes in foreshortening, redraw the silhouette on the appropriate editable layers using the posed guide.
   - For flashes, pulses, simple mechanisms, or other subjects without bones, key changes in area, position, opacity, or color as needed.
4. **Set timing and record agreed decisions**.
   - Use `set_frame_duration` and `set_tag` when timing or tag ranges are defined. Do not impose 100 ms, 12 or 24 fps, or organic elasticity on mechanical or abstract motion.
   - If the user asks to save the agreed keys, durations, and constraints, record them as text in `changes.animation` via `update_design`.
   - Leave in-betweens open and preserve keyframes and tags outside the request.
5. **Verify**. Review keyframes and timing with `get_sprite_info` and `view_sprite` in memory. Compare each pose with its guide and check clean playback with guides hidden. Restore prior guide visibility and leave new guides hidden unless requested otherwise.");
        build_prompt(
            "Set keyframes, supports, and durations while leaving in-betweens open.",
            &[
                &ctx,
                PRECEDENCE_AND_NEUTRALITY,
                VISUAL_REFERENCES_POLICY,
                &body,
                EDIT_STOP_AND_SNAPSHOTS,
            ],
        )
    }

    #[prompt(
        name = "transicion",
        description = "Fill in-between frames between existing keyframes while preserving keyframes, timing, and other work."
    )]
    async fn transicion(&self, Parameters(args): Parameters<TransicionArgs>) -> GetPromptResult {
        let ctx = format!(
            "# `/transicion` Build in-betweens between keyframes\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("layer", args.layer.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = "\
## Workflow
1. **Identify keyframes and gaps**.
   - Use `read_design`, `get_sprite_info`, and `audit_animation` (`report_cels: true`). Keyframes can be hand-drawn. Earlier prompts are optional.
   - Identify both keyframes and the target in-between frames. Stop before inserting frames or overwriting cels if a keyframe is missing, the keys are adjacent with no gap, or the target contains unrelated work or links outside scope. Ask for the missing endpoint or exact scope to authorize. Overwrite only placeholders the user has authorized replacing.
2. **Choose a method that preserves the keyframes**.
   - For position, opacity, or scale, use `tween_cels` with the keyframes as `start_frame` and `end_frame`. It edits only the frames strictly between them. Use it when the entire interval between the keys is in scope. Set `create: true` for empty cels and `overwrite: true` only for authorized placeholders.
   - Use `offset_cels` and `oscillate_cels` only on the authorized in-between frames. These tools edit an inclusive range.
   - For articulated arcs, use `place_cel` with progressive local `bone_rotations` on individual in-betweens. Add delay or a phase offset for requested secondary motion. Straight-line translation can flatten a wide rotation arc and disconnect a joint.
   - Redraw pixels when changes in silhouette, occlusion, smear frames, or color-based subpixel effects call for it.
   - For a closing segment that wraps to the first keyframe, place or redraw the in-betweens individually. Avoid duplicating the first pose on the final frame unless a hold is requested.
3. **Verify**. Check durations with `get_sprite_info` and compare keyframes to their pre-edit state. Use `compare_frames` on adjacent frames and review with `view_sprite` in memory (optional `onion_before` and `onion_after`, never `output_filename`).";
        build_prompt(
            "Build in-betweens while preserving keyframes, motion arcs, and timing.",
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
        description = "Audit playback order, timing, supports, holds, and continuity in read-only mode."
    )]
    async fn validar_animacion(
        &self,
        Parameters(args): Parameters<ValidarAnimacionArgs>,
    ) -> GetPromptResult {
        let ctx = format!(
            "# `/validar-animacion` Audit animation timing and continuity in read-only mode\n\n## Inputs\n{}",
            format_context(&[
                ("filename", args.filename.as_deref()),
                ("request", args.request.as_deref()),
                ("frames", args.frames.as_deref()),
                ("tag", args.tag.as_deref()),
            ])
        );
        let body = "\
## Read-only review
1. **Determine playback order and timing**.
   - Use `read_design` and `get_sprite_info` for frames, `durations_ms`, tags, and playback direction (`forward`, `reverse`, `pingpong`, or `pingpong_reverse`). Use `list_slices` when slice pivots matter.
   - Determine the actual consecutive pairs for the requested range or tag. Check the last-to-first playback pair only for a loop specified by the tag, request, or design. Use the actual playback pair for the direction (for example, `8 → 1` for a forward loop).
2. **Gather evidence by cel, frame pair, and support**.
   - Use `audit_animation` with `report_cels: true` to identify linked or missing cels and layer offsets, and `compare_frames` on the actual playback pairs.
   - Use `read_pixels` for specific locations and `view_sprite` in memory with optional `onion_before` or `onion_after`. Never pass `output_filename`.
3. **Interpret the evidence against the brief**.
   - For `changed_pixels == 0`, use cel links and any specified hold to interpret the repetition. Identical unlinked cels without a specified hold are a possible duplicate. Report the duration of the repeated pose in milliseconds.
   - Measure the coordinates of the declared `support` and check applicable pivots. A global image difference alone cannot establish slipping. Distinguish one-pixel drift on a fixed canvas from intended motion of the camera or surroundings.
   - Changes in area or disappearance may be intentional in a flash, smoke, or abstract effect.
4. **Report findings**. Give the range, direction, and total playback time in milliseconds. For each finding, cite the frame pair (`A → B`), layer, relevant coordinates, and measured evidence. State which explicit rules were met or violated and where they came from. Note uncertain observations and missing evidence.";
        build_prompt(
            "Review animation timing, playback direction, supports, holds, and loop closure in read-only mode.",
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

//! Ediciones gestionadas de la línea de tiempo y las celdas.
use super::{design::run, managed};
use crate::AsepriteMcpServer;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddFrames {
    filename: String,
    /// Number of frames to append, from 1 to 512.
    count: u16,
    /// Duration in milliseconds. Defaults to the duration of the last frame.
    duration_ms: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteFrames {
    filename: String,
    /// First frame of the inclusive range, counted from 1.
    start_frame: u16,
    /// Last frame. Use 0 for the final frame. If omitted, use the first frame of the range.
    end_frame: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FrameDuration {
    filename: String,
    /// Duration from 1 to 65535 milliseconds.
    duration_ms: u16,
    /// First frame. If both endpoints are omitted, edit all frames.
    start_frame: Option<u16>,
    /// Last frame. Use 0 for the final frame.
    end_frame: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DuplicateFrames {
    filename: String,
    /// First frame of the inclusive range, counted from 1.
    start_frame: u16,
    /// Last frame. Use 0 for the final frame. If omitted, use the first frame of the range.
    end_frame: Option<u16>,
    /// Number of copies of the frame range, from 1 to 32. Defaults to 1.
    times: Option<u8>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyFrames {
    filename: String,
    /// Source frame, counted from 1.
    source_frame: u16,
    /// First destination frame. Omit to append one frame.
    target_frame: Option<u16>,
    /// Last destination frame. Use 0 for the final frame.
    end_frame: Option<u16>,
    /// Layers or groups to copy. An empty list selects all layers.
    layers: Option<Vec<String>>,
    /// Authorize replacing occupied cels in existing frames.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReorderFrames {
    /// Path to the sprite whose timeline will change.
    filename: String,
    /// First frame to move, counted from 1.
    start_frame: u16,
    /// Last frame to move, inclusive. Use 0 for the final frame. Omit to move one frame.
    end_frame: Option<u16>,
    /// First position of the moved range in the final timeline, counted from 1.
    target_frame: u16,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TransferCels {
    /// Path to the existing destination sprite.
    filename: String,
    /// Path to a different source sprite.
    source_filename: String,
    /// Source image layer name or path, such as "group/layer".
    source_layer: String,
    /// Existing editable destination image layer name or path.
    target_layer: String,
    /// First source frame, counted from 1.
    start_frame: u16,
    /// Last source frame, inclusive. Use 0 for the final source frame. Omit to copy one frame.
    end_frame: Option<u16>,
    /// First existing destination frame, counted from 1.
    target_frame: u16,
    /// Authorize replacing occupied destination cels. Existing cel links are protected.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetTag {
    filename: String,
    name: String,
    /// First frame of the tag, counted from 1.
    from_frame: Option<u16>,
    /// Last frame. Use 0 for the final frame. If omitted, use the first frame of the tag.
    to_frame: Option<u16>,
    /// `forward`, `reverse`, `pingpong`, or `pingpong_reverse`. Defaults to `forward`.
    direction: Option<String>,
    /// Delete the selected tag.
    delete: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlaceCel {
    filename: String,
    /// Editable layer required when placing a cel directly.
    layer: Option<String>,
    /// Destination frame, counted from 1.
    frame: u16,
    /// Horizontal position. Supply with `y`.
    x: Option<i16>,
    /// Vertical position. Supply with `x`.
    y: Option<i16>,
    /// Cel opacity from 0 to 255.
    opacity: Option<u8>,
    /// Create the cel if it is missing.
    create: Option<bool>,
    /// Clear the cel.
    clear: Option<bool>,
    /// Source frame for creating a cel directly.
    source_frame: Option<u16>,
    /// Local rotation in degrees by bone name, applied from the design sidecar's reference frame.
    bone_rotations: Option<BTreeMap<String, f64>>,
    /// Authorize replacing occupied cels when applying a pose.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OffsetCels {
    filename: String,
    layer: String,
    /// First frame of the inclusive range, counted from 1.
    start_frame: u16,
    /// Last frame. Use 0 for the final frame. If omitted, use the first frame of the range.
    end_frame: Option<u16>,
    dx: i32,
    dy: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TweenCels {
    filename: String,
    layer: String,
    /// `position`, `opacity`, or `scale`.
    kind: String,
    /// First keyframe, counted from 1.
    start_frame: u16,
    /// Last keyframe. Use 0 for the final frame.
    end_frame: u16,
    /// `linear`, `ease_in`, `ease_out`, `ease_in_out`, or `smoothstep`. Defaults to `smoothstep`.
    easing: Option<String>,
    start_x: Option<i16>,
    start_y: Option<i16>,
    end_x: Option<i16>,
    end_y: Option<i16>,
    start_opacity: Option<u8>,
    end_opacity: Option<u8>,
    start_scale: Option<f64>,
    end_scale: Option<f64>,
    /// `center` or `topleft`. Defaults to `center`.
    anchor: Option<String>,
    /// Create missing in-between cels.
    create: Option<bool>,
    /// Source frame for creating and scaling cels. Defaults to the first keyframe.
    source_frame: Option<u16>,
    /// Authorize modifying occupied in-between cels.
    overwrite: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OscillateCels {
    filename: String,
    layer: String,
    /// First frame of the inclusive range, counted from 1.
    start_frame: u16,
    /// Last frame. Use 0 for the final frame.
    end_frame: u16,
    amplitude_x: Option<i32>,
    amplitude_y: Option<i32>,
    /// Oscillation cycles over the range, with a maximum magnitude of 64. Defaults to 1.
    cycles: Option<f64>,
    /// Initial phase in degrees. Defaults to 0.
    phase_deg: Option<f64>,
    /// Create missing cels.
    create: Option<bool>,
    /// Source frame for creating cels. Defaults to the first frame of the range.
    source_frame: Option<u16>,
}

#[tool_router(router=animation_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "add_frames",
        description = "Append frames by copying the last frame. You can set their duration.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_frames(
        &self,
        Parameters(p): Parameters<AddFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("add_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "delete_frames",
        description = "Delete a range while retaining at least one frame. Protect the structure's reference frame and surviving cel links.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn delete_frames(
        &self,
        Parameters(p): Parameters<DeleteFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("delete_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "set_frame_duration",
        description = "Set the duration of the selected frames in milliseconds.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_frame_duration(
        &self,
        Parameters(p): Parameters<FrameDuration>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("set_frame_duration", &p.filename, &p)).await
    }

    #[tool(
        name = "duplicate_frames",
        description = "Append copies of a frame range, preserving the frame durations.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn duplicate_frames(
        &self,
        Parameters(p): Parameters<DuplicateFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("duplicate_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "copy_frames",
        description = "Copy cels from one frame to a selected range or a new frame. Replacing an occupied cel in an existing frame requires overwrite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn copy_frames(
        &self,
        Parameters(p): Parameters<CopyFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("copy_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "reorder_frames",
        description = "Move a contiguous range to a position in the final timeline. Keep frame durations and shared cel images, remap slice keys and the sidecar reference, and reject moves that would split a tag.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn reorder_frames(
        &self,
        Parameters(p): Parameters<ReorderFrames>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("reorder_frames", &p.filename, &p)).await
    }

    #[tool(
        name = "transfer_cels",
        description = "Copy image cels between existing sprites with matching color modes and indexed palettes. Preserve positions and opacity and copy linked source images as independent cels. Skip empty source frames. Only the destination changes.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn transfer_cels(
        &self,
        Parameters(p): Parameters<TransferCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("transfer_cels", &p.filename, &p)).await
    }

    #[tool(
        name = "set_tag",
        description = "Create, update, or delete a tag by name.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn set_tag(&self, Parameters(p): Parameters<SetTag>) -> Result<CallToolResult, McpError> {
        run(move || managed("set_tag", &p.filename, &p)).await
    }

    #[tool(
        name = "place_cel",
        description = "Edit a cel or apply local bone rotations to a pose from the design sidecar's reference frame.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn place_cel(
        &self,
        Parameters(p): Parameters<PlaceCel>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("place_cel", &p.filename, &p)).await
    }

    #[tool(
        name = "offset_cels",
        description = "Add dx and dy to the positions of the existing cels in the range.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn offset_cels(
        &self,
        Parameters(p): Parameters<OffsetCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("offset_cels", &p.filename, &p)).await
    }

    #[tool(
        name = "tween_cels",
        description = "Interpolate position, opacity, or scale between keyframes. Preserve both keyframes and their durations.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn tween_cels(
        &self,
        Parameters(p): Parameters<TweenCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("tween_cels", &p.filename, &p)).await
    }

    #[tool(
        name = "oscillate_cels",
        description = "Add an oscillating offset to the cels in the range.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn oscillate_cels(
        &self,
        Parameters(p): Parameters<OscillateCels>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("oscillate_cels", &p.filename, &p)).await
    }
}

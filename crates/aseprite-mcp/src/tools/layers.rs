use super::design::run;
use super::managed;
use crate::AsepriteMcpServer;
use rmcp::{
    ErrorData as McpError,
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddLayer {
    filename: String,
    layer_name: String,
    group: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddGroup {
    filename: String,
    group_name: String,
    parent_group: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteLayer {
    filename: String,
    layer: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameLayer {
    filename: String,
    layer: String,
    new_name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DuplicateLayer {
    filename: String,
    layer: String,
    new_name: Option<String>,
    group: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReorderLayer {
    filename: String,
    layer: String,
    position: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetLayerProps {
    filename: String,
    layer: String,
    visible: Option<bool>,
    opacity: Option<u8>,
    blend_mode: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MergeLayers {
    filename: String,
    action: String,
    layer: Option<String>,
}

#[tool_router(router=layers_router,vis="pub(crate)")]
impl AsepriteMcpServer {
    #[tool(
        name = "add_layer",
        description = "Create an editable image layer at the root or in group.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_layer(
        &self,
        Parameters(p): Parameters<AddLayer>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("add_layer", &p.filename, &p)).await
    }

    #[tool(
        name = "add_group",
        description = "Create a group at the root or in parent_group.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn add_group(
        &self,
        Parameters(p): Parameters<AddGroup>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("add_group", &p.filename, &p)).await
    }

    #[tool(
        name = "delete_layer",
        description = "Delete the specified layer or group and its contents.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn delete_layer(
        &self,
        Parameters(p): Parameters<DeleteLayer>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("delete_layer", &p.filename, &p)).await
    }

    #[tool(
        name = "rename_layer",
        description = "Rename a layer or group. Cancel the operation if its design references cannot be preserved.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn rename_layer(
        &self,
        Parameters(p): Parameters<RenameLayer>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("rename_layer", &p.filename, &p)).await
    }

    #[tool(
        name = "duplicate_layer",
        description = "Duplicate an image layer in its current group or in group.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn duplicate_layer(
        &self,
        Parameters(p): Parameters<DuplicateLayer>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("duplicate_layer", &p.filename, &p)).await
    }

    #[tool(
        name = "reorder_layer",
        description = "Reorder a layer or group within its current parent. Position 1 is the bottom of the stack.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn reorder_layer(
        &self,
        Parameters(p): Parameters<ReorderLayer>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("reorder_layer", &p.filename, &p)).await
    }

    #[tool(
        name = "set_layer_props",
        description = "Change a layer's visibility, opacity from 0 to 255, or blend mode.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn set_layer_props(
        &self,
        Parameters(p): Parameters<SetLayerProps>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("set_layer_props", &p.filename, &p)).await
    }

    #[tool(
        name = "merge_layers",
        description = "Use down to merge layer into the layer below, or flatten to flatten the entire visible sprite.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false
        )
    )]
    async fn merge_layers(
        &self,
        Parameters(p): Parameters<MergeLayers>,
    ) -> Result<CallToolResult, McpError> {
        run(move || managed("merge_layers", &p.filename, &p)).await
    }
}

#![deny(clippy::float_arithmetic)]

//! Legacy internal command draft. Upstream SolidCraft format and execution are
//! unverified; never publish this as an executable interchange script.

use crate::fixed::{ExactDimension3D, FixedPoint3D};
use crate::params::ExactParamStore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolidCraftCommand {
    pub command: String,
    pub params: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SolidCraftScript {
    pub schema: String,
    pub engine_compat: String,
    pub commands: Vec<SolidCraftCommand>,
}

impl SolidCraftScript {
    pub fn new() -> Self {
        Self {
            schema: "engos.unverified-command-draft.v1".to_string(),
            engine_compat: "NOT_VERIFIED; not an executable interchange script".to_string(),
            commands: Vec::new(),
        }
    }

    pub fn push(&mut self, command: &str, params: Value) {
        self.commands.push(SolidCraftCommand {
            command: command.to_string(),
            params,
        });
    }

    /// Internal draft only: stores parameters as proposed `parameters.add` commands (values as exact strings/mm).
    pub fn emit_parameters(&mut self, store: &ExactParamStore) {
        for (name, def) in &store.defs {
            let val_str = store
                .get(name)
                .map(|v| v.to_string())
                .unwrap_or_else(|| def.expression.clone());
            self.push(
                "parameters.add",
                json!({
                    "name": name,
                    "expression": def.expression,
                    "exact_value": val_str,
                    "unit": def.unit,
                    "comment": def.description
                }),
            );
        }
    }

    /// Legacy internal box-command draft, not verified or executed by SolidCraft.
    pub fn emit_box_entity(
        &mut self,
        entity_name: &str,
        origin: FixedPoint3D,
        dims: ExactDimension3D,
    ) {
        let sk_name = format!("sk_{entity_name}");
        self.push(
            "sketch.create",
            json!({
                "name": sk_name,
                "plane": "XY",
                "offset_mm": origin.z.to_decimal_mm().to_string()
            }),
        );
        self.push(
            "sketch.rectangle",
            json!({
                "sketch": sk_name,
                "x_mm": origin.x.to_decimal_mm().to_string(),
                "y_mm": origin.y.to_decimal_mm().to_string(),
                "width_mm": dims.length.to_decimal_mm().to_string(),
                "height_mm": dims.width.to_decimal_mm().to_string()
            }),
        );
        self.push(
            "solid.extrude",
            json!({
                "name": entity_name,
                "profile": sk_name,
                "distance_mm": dims.height.to_decimal_mm().to_string(),
                "operation": "new_body"
            }),
        );
    }
}

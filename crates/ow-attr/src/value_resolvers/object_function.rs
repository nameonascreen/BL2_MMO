//! `GearboxFramework.ObjectFunctionAttributeValueResolver` (BL2_MMO fork, AI-assisted, Claude Code; decision
//! 2026-12-05-71). Its one field is `FunctionCall`, a string in the installed package (a name is taken too). No record reads it. The rule is taken by analogy with
//! `ObjectFunctionFlagValueResolver`, which NATIVE_FLAG_EXPRESSION_EVALUATE.md section 4.1 reads: the script function
//! named `FunctionCall` is called on the context with no arguments, and its result is the value (a number as it is,
//! a bool as 1 or 0). The flag resolver's check rate and flag store have no counterpart here. **UNVERIFIED.**
//!
//! The call goes through [`AttrWorld::script_function_value`](crate::api::AttrWorld::script_function_value), which only
//! a world that runs script answers; any other world gives its `NotYet { LayerAbsent }`. A `FunctionCall` of None
//! gives 0, and so does an empty one.

use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::api::{AttrError, EvalCx, ValueResolver};
use crate::eval::required;
use crate::registry::AttributeSystem;

/// The class path.
pub(crate) const CLASS: &str = "GearboxFramework.ObjectFunctionAttributeValueResolver";

pub(crate) struct ObjectFunction;

impl ValueResolver for ObjectFunction {
    fn value(
        &self,
        _sys: &AttributeSystem,
        resolver: ObjRef,
        context: ObjRef,
        _previous: f32,
        cx: &mut EvalCx<'_>,
    ) -> Result<f32, AttrError> {
        let name = match required(cx, resolver, "FunctionCall")? {
            Value::Name(n) => cx.world.parts().space.names.text(n).to_string(),
            Value::Str(s) => s.to_string(),
            other => {
                return Err(AttrError::BadData {
                    reason: format!(
                        "ObjectFunctionAttributeValueResolver FunctionCall holds {}, not a string",
                        other.kind_name()
                    )
                    .into(),
                });
            }
        };
        if name.is_empty() || name.eq_ignore_ascii_case("None") {
            return Ok(0.0);
        }
        cx.world.script_function_value(context, &name)
    }
}

//! `WillowGame.AttributeSlotEffectAttributeValueResolver`: the context item's slot named `SlotName`, its grade
//! (`SlotProperty` 0, `ATTRSLOTEFFECTPROP_Grade`) or its `ComputedModifierValue` (1), through the item's
//! `IAttributeSlotEffectProvider` interface.
//!
//! BL2_MMO fork (AI-assisted, Claude Code): in `ParityMode::Off`, the rule of NATIVE_ATTR_RESOLVER_GAPS.md section 3
//! (high confidence; UNVERIFIED in the running game), its proposed Off contract (section 3.3):
//! - `SlotProperty` 2 or above, or a `None` `SlotName`, answers 0;
//! - a context that is not an `Engine.WillowInventory` answers 0;
//! - the definition is `DefinitionData.WeaponTypeDefinition` (weapons) or `DefinitionData.ItemDefinition` (items);
//!   none answers 0; an unloaded definition is refused (no load inside a read-only resolver);
//! - `max_slots` is the definition's `AttributeSlotMaxActivated` when in 1..=19, else 19; the first of the context's
//!   `AttributeSlots[0..max_slots]` whose `SlotName` equals the name exactly and whose `bActivated` is set answers its
//!   `EffectGrade` (as a float) or its stored `ComputedModifierValue`; none answers 0.
//!
//! `ParityMode::Reference` keeps the earlier refusal (`NotYet { NotRead }`): the C++ had no slot-effect resolver.

use ow_core::{NotYet, ParityMode};
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use super::manufacturer::definition_data_object;
use crate::api::{AttrError, EvalCx, ValueResolver};
use crate::context_resolvers::is_a;
use crate::eval::{byte, elements, field, flag, name, number, parity, property, required};
use crate::registry::AttributeSystem;

pub(crate) struct AttributeSlotEffect;

/// The most slots an item has (`AttributeSlots` is a fixed array of 19).
const MAX_SLOTS: i64 = 19;

impl ValueResolver for AttributeSlotEffect {
    fn value(
        &self,
        _sys: &AttributeSystem,
        resolver: ObjRef,
        context: ObjRef,
        _previous: f32,
        cx: &mut EvalCx<'_>,
    ) -> Result<f32, AttrError> {
        let slot = name("SlotName", &required(cx, resolver, "SlotName")?)?;
        let raw = byte("SlotProperty", &required(cx, resolver, "SlotProperty")?)?;
        if parity(cx) != ParityMode::Off {
            let what = match raw {
                0 => "grade",
                1 => "ComputedModifierValue",
                other => {
                    return Err(AttrError::BadData {
                        reason: format!(
                            "AttributeSlotEffectAttributeValueResolver SlotProperty {other} is outside the enum"
                        )
                        .into(),
                    });
                }
            };
            return Err(NotYet::not_read(
                format!(
                    "AttributeSlotEffectAttributeValueResolver: the slot {what} the item's IAttributeSlotEffectProvider answers"
                ),
                "NATIVE_ATTRIBUTES.md section 9",
            )
            .into());
        }
        if raw >= 2 || cx.world.parts().space.names.text(slot).eq_ignore_ascii_case("None") {
            return Ok(0.0);
        }
        const WHAT: &str = "AttributeSlotEffectAttributeValueResolver";
        let space = cx.world.parts().space;
        let definition = if is_a(space, context, "WillowGame.WillowWeapon")? {
            definition_data_object(cx, WHAT, &["WillowGame.WillowWeapon"], context, "WeaponTypeDefinition")?
        } else if is_a(space, context, "WillowGame.WillowItem")? {
            definition_data_object(cx, WHAT, &["WillowGame.WillowItem"], context, "ItemDefinition")?
        } else {
            // Not an inventory, or the bare Engine.WillowInventory / Engine.Weapon (no definition): 0.
            return Ok(0.0);
        };
        let Some(definition) = definition else { return Ok(0.0) };
        let parts = cx.world.parts();
        if let Some(defs) = parts.defs
            && defs.is_unloaded(parts.space, definition)
        {
            return Err(NotYet::not_read(
                format!("{WHAT}: the item's definition is not loaded (no load inside a read-only resolver)"),
                "NATIVE_ATTR_RESOLVER_GAPS.md section 3.3",
            )
            .into());
        }
        let max = match property(cx, definition, "AttributeSlotMaxActivated")? {
            Some(Value::Int(n)) if (1..=MAX_SLOTS).contains(&i64::from(n)) => n as usize,
            Some(Value::Int(_)) | None => MAX_SLOTS as usize,
            Some(other) => {
                return Err(AttrError::BadData {
                    reason: format!("AttributeSlotMaxActivated holds {}, not an int", other.kind_name()).into(),
                });
            }
        };
        // `AttributeSlots` is a static array of slot structs (19 elements), read element by element; a dynamic array
        // is read the same way, in case a class declares it so.
        if property(cx, context, "AttributeSlots")?.is_none() {
            return Ok(0.0);
        }
        let space = cx.world.parts().space;
        let class = space.heap.get(context)?.class;
        let Some(prop) = space.prop(class, "AttributeSlots") else { return Ok(0.0) };
        let dim = space.classes.decl(prop).map_or(1, |d| d.array_dim);
        let first = space.read(context, ow_object::ids::PropAddr::scalar(prop))?.clone();
        let list: Vec<Value> = match &first {
            Value::Array(_) => elements("AttributeSlots", &first)?.to_vec(),
            Value::Struct(_) => (0..u32::try_from(dim.max(1)).unwrap_or(1))
                .map(|i| space.read(context, ow_object::ids::PropAddr::element(prop, i)).map(Clone::clone))
                .collect::<Result<_, _>>()?,
            other => {
                return Err(AttrError::BadData {
                    reason: format!("AttributeSlots holds {}, not slot structs", other.kind_name()).into(),
                });
            }
        };
        for entry in list.iter().take(max) {
            let named = name("AttributeSlots.SlotName", field(space, entry, "SlotName")?)?;
            let on = flag("AttributeSlots.bActivated", field(space, entry, "bActivated")?)?;
            if named != slot || !on {
                continue;
            }
            return Ok(match raw {
                0 => match field(space, entry, "EffectGrade")? {
                    Value::Int(g) => *g as f32,
                    other => number("AttributeSlots.EffectGrade", other)?,
                },
                _ => number("AttributeSlots.ComputedModifierValue", field(space, entry, "ComputedModifierValue")?)?,
            });
        }
        Ok(0.0)
    }
}

//! Owner: lane ADDITIVE-OVERRIDE-HELPER (a refactor, no behaviour change). The pieces of
//! `WillowAnimNodeSequenceAdditiveBlend`'s override that `super::tree_ticks` (`UpdateAnimations`' per-node step,
//! #751) and `super::anim_node_init` (kind D's corrections, #752) both run, and the one residency test they and
//! `super::aim_offset` share. AI-assisted (Claude Code). **Every rule is UNVERIFIED in the running game**, as in the
//! notes behind its callers (NATIVE_UPDATEANIMATIONS_TREE_TICKS.md sections 3 to 5, NATIVE_ANIM_NODE_INIT.md D).
//!
//! Each caller keeps its own refusal texts, field checks, residency test and the order in which it reads its fields:
//! the lookup takes them as [`Reads`], and its search order as a flag the caller has read. [`resident`] is the strict
//! test `aim_offset` and `anim_node_init` use; `tree_ticks` keeps its own (review r1 of #758).

use ow_object::ids::{NameId, ObjRef};
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// Whether `o` is resident: neither a handle the store has not loaded (or whose load failed) nor a stand-in with fewer
/// slots than its class lays out. Reads only.
pub(crate) fn resident(vm: &Vm, o: ObjRef) -> Result<bool, VmError> {
    let x = vm.space.heap.get(o)?;
    let slotless = vm.space.classes.get_layout(x.class).is_some_and(|l| x.slots.len() < l.slot_count() as usize);
    Ok(!(vm.defs.is_unloaded(&vm.space, o) || vm.defs.is_failed(&vm.space, o) || slotless))
}

/// How a caller reads the lookup's fields, tests residency and refuses an object not resident, with its own texts.
pub(crate) struct Reads<'a> {
    /// Whether `o` is resident, by the caller's own test.
    pub resident: &'a dyn Fn(&Vm, ObjRef) -> Result<bool, VmError>,
    /// Array field `name` of `o`, its elements.
    pub array: &'a dyn Fn(&Vm, ObjRef, &str) -> Result<Vec<Value>, VmError>,
    /// Name field `name` of `o`.
    pub name: &'a dyn Fn(&Vm, ObjRef, &str) -> Result<NameId, VmError>,
    /// The refusal of `o`, not resident, in the `role` named ("the anim set", "the anim sequence").
    pub not_loaded: &'a dyn Fn(&Vm, ObjRef, &str) -> VmError,
}

fn object(v: &Value) -> Option<ObjRef> {
    match v {
        Value::Object(o) | Value::Interface(o) => *o,
        _ => None,
    }
}

/// The component's sequence lookup of the name text `target` over the anim sets `sets` (the component's `AnimSets`,
/// as the caller read them), read only (NATIVE_UPDATEANIMATIONS_TREE_TICKS.md section 4): last to first, first to
/// last when `in_order` (the node's `bReverseAnimSeqSearchOrder`); None entries skipped; each set resident, then its
/// `Sequences` in order, None skipped, each resident, matched by `SequenceName` text as names compare
/// (case-insensitively; the name None never matches). The set's native name map is replaced by this walk
/// (**UNVERIFIED**). The first match is the answer, with the set it was found in (BL2_MMO fork, decision
/// 2026-12-15-07: the set keys the link-up cache; in the game's packages it is the sequence's outer).
pub(crate) fn find_sequence(
    vm: &Vm,
    reads: &Reads<'_>,
    mut sets: Vec<Value>,
    in_order: bool,
    target: &str,
) -> Result<Option<(ObjRef, ObjRef)>, VmError> {
    if !in_order {
        sets.reverse();
    }
    for set in sets.iter().filter_map(object) {
        if !(reads.resident)(vm, set)? {
            return Err((reads.not_loaded)(vm, set, "the anim set"));
        }
        for sequence in (reads.array)(vm, set, "Sequences")?.iter().filter_map(object) {
            if !(reads.resident)(vm, sequence)? {
                return Err((reads.not_loaded)(vm, sequence, "the anim sequence"));
            }
            let name = (reads.name)(vm, sequence, "SequenceName")?;
            if name != NameId::NONE {
                let text = vm.space.names.get(name).ok_or_else(|| VmError::Script {
                    function: "FindAnimSequence".to_string(),
                    message: format!("SequenceName holds unknown NameId {name:?}"),
                })?;
                if text.eq_ignore_ascii_case(target) {
                    return Ok(Some((set, sequence)));
                }
            }
        }
    }
    Ok(None)
}

/// The override's writes on `node` after its base step (NATIVE_UPDATEANIMATIONS_TREE_TICKS.md section 3): with the
/// auto-name flag `auto`, `auto_name` interned (only here) and written to `AddAnimSeqName`; then the re-set:
/// `AddAnimSeqName` := that name (or the node's own), `AddAnimSeq` := None, `AddAnimLinkupIndex` := -1. Through the
/// caller's `write` and `read`, in that order.
pub(crate) fn write_override(
    vm: &mut Vm,
    node: ObjRef,
    auto: bool,
    auto_name: &str,
    read: &dyn Fn(&Vm, ObjRef, &str) -> Result<Value, VmError>,
    write: &dyn Fn(&mut Vm, ObjRef, &str, Value) -> Result<(), VmError>,
) -> Result<(), VmError> {
    let name = if auto {
        let n = Value::Name(vm.space.names.intern(auto_name));
        write(vm, node, "AddAnimSeqName", n.clone())?;
        n
    } else {
        read(vm, node, "AddAnimSeqName")?
    };
    write(vm, node, "AddAnimSeqName", name)?;
    write(vm, node, "AddAnimSeq", Value::Object(None))?;
    write(vm, node, "AddAnimLinkupIndex", Value::Int(-1))
}

/// BL2_MMO fork (decision 2026-12-15-07): an additive lookup's match: the anim set, the sequence found in it, and the
/// component's skeletal mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Found {
    pub set: ObjRef,
    pub seq: ObjRef,
    pub mesh: ObjRef,
}

/// BL2_MMO fork (decision 2026-12-15-07): the anim sets' mesh link-up indices, by set, each a list of the skeletal
/// meshes' full paths in the order they were first linked (NATIVE_TREE_TICKS_AND_AIM_OFFSET_GAPS.md section 2.4).
#[derive(Default)]
pub struct LinkupCaches {
    sets: std::collections::HashMap<ObjRef, Vec<String>>,
}

/// BL2_MMO fork (decision 2026-12-15-07): the link-up index of `mesh` in `set`'s cache (section 2.4): the index of
/// the entry already keyed by the mesh's full path name, else a new entry appended and its index. Only the index is
/// modelled: the per-bone track table the entry holds natively is not built (the host's renderer maps bones to tracks
/// itself), and neither are the set's translation-flag arrays. A process-wide cache in the VM, as the native one is
/// transient on the set.
pub(crate) fn linkup_index(vm: &mut Vm, set: ObjRef, mesh: ObjRef) -> Result<i32, VmError> {
    let path = vm.defs.handle_path(mesh).unwrap_or_else(|| format!("{mesh:?}"));
    let caches = match vm.service::<LinkupCaches>() {
        Some(c) => c,
        None => vm.add_service(LinkupCaches::default())?,
    };
    let mut caches = caches.borrow_mut();
    let list = caches.sets.entry(set).or_default();
    let index = match list.iter().position(|p| p.eq_ignore_ascii_case(&path)) {
        Some(i) => i,
        None => {
            list.push(path);
            list.len() - 1
        }
    };
    i32::try_from(index).map_err(|_| VmError::Script {
        function: "GetMeshLinkupIndex".to_string(),
        message: "more link-up entries than an int holds".to_string(),
    })
}

/// BL2_MMO fork (decision 2026-12-15-07): the "set additive animation" step for a found sequence `seq` (section 3,
/// last bullet): `AddAnimSeq` := `seq`, then `AddAnimLinkupIndex` := the link-up index of `mesh` in `set`, the anim
/// set the lookup found it in.
pub(crate) fn write_found(
    vm: &mut Vm,
    node: ObjRef,
    found: Found,
    write: &dyn Fn(&mut Vm, ObjRef, &str, Value) -> Result<(), VmError>,
) -> Result<(), VmError> {
    let Found { set, seq, mesh } = found;
    write(vm, node, "AddAnimSeq", Value::Object(Some(seq)))?;
    let index = linkup_index(vm, set, mesh)?;
    write(vm, node, "AddAnimLinkupIndex", Value::Int(index))
}

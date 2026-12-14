//! BL2_MMO fork (decision 2026-12-13-10): the static mesh stored-bounds layer, for `GetBoundingCylinder`'s actor
//! default on a `StaticMeshComponent` entry (NATIVE_COMPONENT_BOUNDS.md section 3). AI-assisted (Claude Code).
//!
//! The host installs a source that reads a mesh export's stored bounds from its own package (the native header's
//! first seven floats; the decision's census matched origin ± extent to LOD 0's vertex box in every installed static
//! mesh). Answers are cached by mesh identity. With no source installed the layer is absent, as before.

use std::cell::RefCell;

use ow_core::DetMap;
use ow_object::heap::Origin;
use ow_object::ids::ObjRef;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// (origin, box extent) of a mesh's stored bounds.
pub type StoredBounds = ([f32; 3], [f32; 3]);

/// Reads export `index` of `package`: `Ok(None)` when it is not a static mesh the source reads, `Err` on a parse failure.
pub type BoundsSource = Box<dyn Fn(&ow_package::package::Package, i32) -> Result<Option<StoredBounds>, String>>;

/// The layer's service.
pub struct StaticMeshBounds {
    source: BoundsSource,
    cache: RefCell<DetMap<ObjRef, Option<StoredBounds>>>,
}

impl StaticMeshBounds {
    /// Installs the layer in `vm` (a harness input; at most once per VM).
    pub fn install(vm: &mut Vm, source: BoundsSource) -> Result<(), VmError> {
        vm.add_service(StaticMeshBounds { source, cache: RefCell::new(DetMap::new()) }).map(|_| ())
    }
}

/// `mesh`'s stored bounds: `Ok(None)` with no layer, for an object that is not a package export, or when the source
/// does not read it. Reads only; a parse failure is `VmError::Script`.
pub fn stored_bounds(vm: &Vm, mesh: ObjRef) -> Result<Option<StoredBounds>, VmError> {
    let Some(cell) = vm.service::<StaticMeshBounds>() else { return Ok(None) };
    let layer = cell.try_borrow().map_err(|_| VmError::ServiceBorrowed("StaticMeshBounds"))?;
    if let Some(hit) = layer.cache.borrow().get(&mesh) {
        return Ok(*hit);
    }
    let (Origin::Export { package, index } | Origin::Resource { package, index }) = vm.space.heap.get(mesh)?.origin else {
        return Ok(None);
    };
    let answer = (layer.source)(vm.defs.packages().get(package), index).map_err(|e| VmError::Script {
        function: "StaticMeshComponent bounds".to_string(),
        message: format!("the stored bounds of a static mesh failed to parse: {e}"),
    })?;
    layer.cache.borrow_mut().insert(mesh, answer);
    Ok(answer)
}

/// The static mesh entry's box (NATIVE_COMPONENT_BOUNDS.md section 3): the stored box through the component's world
/// transform `(m, offset)` (origin through the matrix, each extent axis the absolute rows weighted by the mesh's
/// extent), then 1 added to each extent and the extents times `bounds_scale`. The note's "second box" merge (an
/// unnamed part of the mesh asset) is not made: UNVERIFIED.
pub fn static_box(bounds: StoredBounds, m: &[[f64; 3]; 3], offset: [f64; 3], bounds_scale: f32) -> ([f32; 3], [f32; 3]) {
    let (origin, extent) = super::skeletal_bounds::transform_box(m, offset, bounds.0.map(f64::from), bounds.1.map(f64::from));
    (origin, extent.map(|e| (e + 1.0) * bounds_scale))
}

#[cfg(test)]
mod tests {
    /// Invented numbers (AGENTS.md rule 9): an unturned unit transform moves the box and adds 1 then scales the
    /// extent; a quarter turn about Z swaps the X and Y extents.
    #[test]
    fn the_stored_box_is_moved_turned_padded_and_scaled() {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (o, e) = super::static_box(([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]), &id, [100.0, 0.0, 0.0], 2.0);
        assert_eq!(o, [101.0, 2.0, 3.0]);
        assert_eq!(e, [22.0, 42.0, 62.0]);
        let quarter = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let (_, e) = super::static_box(([0.0; 3], [10.0, 20.0, 30.0]), &quarter, [0.0; 3], 1.0);
        assert_eq!(e, [21.0, 11.0, 31.0]);
    }
}

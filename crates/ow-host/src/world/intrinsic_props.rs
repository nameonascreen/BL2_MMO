//! Owner: BL2_MMO fork. Host readers for properties that only an intrinsic class declares (`ow_vm::intrinsic`).
//! AI-assisted (Claude Code, BL2_MMO fork).
//!
//! - `Engine.StaticMesh.BodySetup`: the static mesh's `RB_BodySetup` reference as `ow_assets::mesh::read_mesh`
//!   reads it from the mesh's native data (the 832/46 static mesh layout the mesh reader and the collision census
//!   already rely on), resolved to the object. The structural check: the reference must name an `RB_BodySetup`
//!   export, else no answer. A mesh that is not a package export, or that the reader refuses, answers nothing and the
//!   read stops as before. Cached per mesh object. The interactive objects' `InitializeFromDefinition` reads it to
//!   choose between the mesh's collision and a cylinder.

use std::cell::RefCell;
use std::rc::Rc;

use ow_core::DetMap;
use ow_object::heap::Origin;
use ow_object::ids::ObjRef;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::props::NoArrayTypes;
use ow_vm::api::Vm;
use ow_vm::error::VmError;
use ow_vm::intrinsic::IntrinsicReads;

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    let cache: Rc<RefCell<DetMap<ObjRef, Option<Value>>>> = Rc::default();
    IntrinsicReads::register(
        vm,
        "Engine.StaticMesh.BodySetup",
        Rc::new(move |vm: &mut Vm, mesh: ObjRef| {
            if let Some(v) = cache.borrow().get(&mesh) {
                return Ok(v.clone());
            }
            let v = static_mesh_body_setup(vm, mesh)?;
            cache.borrow_mut().insert(mesh, v.clone());
            Ok(v)
        }),
    )
}

fn static_mesh_body_setup(vm: &mut Vm, mesh: ObjRef) -> Result<Option<Value>, VmError> {
    let (package, index) = match vm.space.heap.get(mesh)?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } if index > 0 => (package, index),
        _ => return Ok(None),
    };
    let decoded = ow_assets::mesh::read_mesh(
        vm.defs.packages().get(package),
        index,
        PropertyPrefix::Ordinary.bytes(),
        &NoArrayTypes,
    );
    let Ok(asset) = decoded else { return Ok(None) };
    if asset.body_setup == 0 {
        return Ok(Some(Value::Object(None)));
    }
    let pkg = vm.defs.packages().get(package);
    let class = pkg.object(asset.body_setup).ok().map(|e| e.class);
    let class_name = class.and_then(|c| pkg.path_of(c).ok()).unwrap_or_default();
    if !class_name.ends_with("RB_BodySetup") {
        return Ok(None);
    }
    let Ok(body) = vm.defs.handle_of_ref(&mut vm.space, package, asset.body_setup) else { return Ok(None) };
    Ok(Some(Value::Object(Some(body))))
}

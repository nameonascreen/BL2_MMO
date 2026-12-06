//! BL2_MMO fork (AI-assisted, Claude Code). Script reads of a property an intrinsic class declares only in native
//! code. Such a class (`Engine.StaticMesh`, for one) has no script declaration in the packages, so an import of its
//! property (`Engine.StaticMesh.BodySetup`) does not resolve to a typed declaration and the read stopped the function.
//!
//! In `ParityMode::Off` only, a host may register a reader for such a property by its full path
//! ([`IntrinsicReads::register`]); an instance-variable read whose reference does not resolve then asks the reader
//! for the object's value. A reader answers `None` for an object it cannot read, and the read stops as before. Writes
//! are not covered. Each reader names the record its answer comes from.

use std::rc::Rc;

use ow_core::DetMap;
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::api::Vm;
use crate::error::VmError;

/// A reader: the value of the property on `object`, `None` when it cannot answer.
pub type IntrinsicRead = Rc<dyn Fn(&mut Vm, ObjRef) -> Result<Option<Value>, VmError>>;

/// The registered readers, by the property's full path (`Engine.StaticMesh.BodySetup`), a VM service.
#[derive(Default)]
pub struct IntrinsicReads {
    readers: DetMap<String, IntrinsicRead>,
    /// Reads answered, by path (reported by the host).
    pub answered: DetMap<String, u64>,
}

impl IntrinsicReads {
    pub fn register(vm: &mut Vm, path: &str, read: IntrinsicRead) -> Result<(), VmError> {
        let service = match vm.service::<IntrinsicReads>() {
            Some(s) => s,
            None => vm.add_service(IntrinsicReads::default())?,
        };
        service.borrow_mut().readers.insert(path.to_string(), read);
        Ok(())
    }
}

/// The registered answer for the unresolved reference `path` on `object`, if a reader answers.
pub(crate) fn read(vm: &mut Vm, path: &str, object: ObjRef) -> Result<Option<Value>, VmError> {
    let Some(service) = vm.service::<IntrinsicReads>() else { return Ok(None) };
    let reader = service.borrow().readers.get(path).cloned();
    let Some(reader) = reader else { return Ok(None) };
    let v = reader(vm, object)?;
    if v.is_some() {
        *service.borrow_mut().answered.entry(path.to_string()).or_insert(0) += 1;
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use ow_attr::AttributeSystem;
    use ow_core::ParityMode;
    use ow_defs::DefStore;
    use ow_defs::identity::IdentityPolicy;
    use ow_object::heap::{ObjectSpace, Origin};
    use ow_object::value::Value;
    use ow_package::testkit::PackageBuilder;

    use super::*;

    /// A registered reader answers its path, is counted, and an unregistered path has no answer (invented names).
    #[test]
    fn a_registered_reader_answers_its_path_only() {
        let bytes = PackageBuilder::new_empty().build();
        let dir = std::env::temp_dir().join(format!("ow-vm-intrinsic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let defs = DefStore::from_synthetic(&dir, &[("Toy.upk", bytes.as_slice())], IdentityPolicy::FirstInScanOrder, ParityMode::Off)
            .unwrap();
        let mut space = ObjectSpace::new();
        let object = space.classes.define("Core.Object", None, vec![]).unwrap();
        let toy = space.alloc(object, "ToyMesh", None, Origin::Default { class: object }).unwrap();
        let mut vm = Vm::new(space, defs, Rc::new(AttributeSystem::new_empty()), ParityMode::Off);
        assert_eq!(read(&mut vm, "Toy.Intrinsic.Field", toy).unwrap(), None, "no service yet");
        IntrinsicReads::register(&mut vm, "Toy.Intrinsic.Field", Rc::new(|_, o| Ok(Some(Value::Object(Some(o))))))
            .unwrap();
        assert_eq!(read(&mut vm, "Toy.Intrinsic.Field", toy).unwrap(), Some(Value::Object(Some(toy))));
        assert_eq!(read(&mut vm, "Toy.Intrinsic.Other", toy).unwrap(), None);
        let service = vm.service::<IntrinsicReads>().unwrap();
        assert_eq!(service.borrow().answered.get("Toy.Intrinsic.Field"), Some(&1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

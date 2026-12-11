//! Tests of `GetInventorySpaceRequirement` (lane IMPL-GETINVENTORYSPACEREQUIREMENT; NATIVE_INVENTORY_EQUIP.md,
//! "Inventory space") on invented classes and objects (AGENTS.md rule 9). The class paths are the row's; the class
//! tree is invented so each case of the row, and each refusal, has one.

use std::rc::Rc;

use ow_attr::AttributeSystem;
use ow_core::{ObjectPath, ParityMode};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ObjRef, PropAddr, StructId};
use ow_object::layout::{PropKind, PropertyDecl};
use ow_object::value::Value;
use ow_vm::api::{FunctionDecl, StubPolicy, Vm};
use ow_vm::error::VmError;

use super::*;

struct W {
    vm: Vm,
    wdata: StructId,
    next: u32,
}

/// A world with `Engine.WillowInventory`, `WillowGame.WillowWeapon` (its `DefinitionData` holding a
/// `WeaponTypeDefinition`), the row's definition classes and one invented subclass, and both natives declared.
fn world(mode: ParityMode) -> W {
    let mut space = ObjectSpace::new();
    let object = space.classes.define("Core.Object", None, vec![]).unwrap();
    let obj = PropKind::Object { class: object };
    let field = PropertyDecl::new(space.names.intern("WeaponTypeDefinition"), obj.clone());
    let wdata = space.classes.define_struct("WillowGame.WillowWeaponTypes.WeaponDefinitionData", None, vec![field]).unwrap();
    let base = space.classes.define(INVENTORY_BASE, Some(object), vec![]).unwrap();
    let weapon_base = space.classes.define("Engine.Weapon", Some(base), vec![]).unwrap();
    let data = PropertyDecl::new(space.names.intern("DefinitionData"), PropKind::Struct(wdata));
    space.classes.define("WillowGame.WillowWeapon", Some(weapon_base), vec![data]).unwrap();
    let definition = space.classes.define("WillowGame.WillowInventoryDefinition", Some(object), vec![]).unwrap();
    for path in ["WillowGame.WeaponTypeDefinition", MISSION_ITEM_DEFINITION] {
        space.classes.define(path, Some(definition), vec![]).unwrap();
    }
    let item = space.classes.define("WillowGame.ItemDefinition", Some(definition), vec![]).unwrap();
    let equipable = space.classes.define("WillowGame.EquipableItemDefinition", Some(item), vec![]).unwrap();
    space.classes.define("WillowGame.ToyArtifactDefinition", Some(equipable), vec![]).unwrap();
    let flags = ["bPlayerUseItemOnPickup", "bAIUseItemOnPickup"]
        .map(|n| PropertyDecl::new(space.names.intern(n), PropKind::Bool))
        .to_vec();
    space.classes.define(USABLE_ITEM_DEFINITION, Some(item), flags).unwrap();
    let mut vm = Vm::new(space, DefStore::new_empty(), Rc::new(AttributeSystem::new_empty()), mode);
    vm.stub_policy = StubPolicy::refuse_all();
    for (path, key, kind) in [
        (GET_INVENTORY_DEFINITION, "WillowInventory.GetInventoryDefinition()", obj.clone()),
        (GET_INVENTORY_SPACE_REQUIREMENT, "WillowInventory.GetInventorySpaceRequirement()", PropKind::Int),
    ] {
        let mut f = FunctionDecl::native(ObjectPath::parse(path).unwrap(), key.to_string()).with_owner(base);
        f.result = Some(PropertyDecl::new(vm.space.names.intern("ReturnValue"), kind).with_flags(PropertyDecl::RETURN));
        vm.declare_function(f).unwrap();
    }
    register(&mut vm).unwrap();
    W { vm, wdata, next: 0 }
}

impl W {
    fn obj(&mut self, path: &str) -> ObjRef {
        let class = self.vm.space.classes.by_path(path).unwrap();
        self.next += 1;
        self.vm.space.alloc(class, &format!("O{}", self.next), None, Origin::Runtime).unwrap()
    }

    /// A weapon whose `DefinitionData.WeaponTypeDefinition` is a new object of class `definition` (None for no
    /// definition).
    fn weapon(&mut self, definition: Option<&str>) -> ObjRef {
        let d = definition.map(|p| self.obj(p));
        let g = self.obj("WillowGame.WillowWeapon");
        let class = self.vm.space.heap.get(g).unwrap().class;
        let p = self.vm.space.prop(class, "DefinitionData").unwrap();
        let v = Value::structure(self.wdata, vec![Value::Object(d)]);
        self.vm.space.write(g, PropAddr::scalar(p), v).unwrap();
        g
    }

    fn call(&mut self, this: ObjRef) -> Result<Value, VmError> {
        let f = self.vm.find_function(GET_INVENTORY_SPACE_REQUIREMENT)?;
        Ok(self.vm.call(f, Some(this), vec![])?.ret)
    }

    /// The answer, with the heap's writes and the RNG's draws unchanged.
    fn quiet(&mut self, this: ObjRef) -> Result<Value, VmError> {
        let (writes, draws) = (self.vm.space.heap.committed_writes(), self.vm.rng.draws());
        let r = self.call(this);
        assert_eq!((self.vm.space.heap.committed_writes(), self.vm.rng.draws()), (writes, draws), "reads only");
        r
    }
}

/// The row's two default classes answer 1, a mission item 0.
#[test]
fn the_read_definition_classes_answer_the_row() {
    let mut w = world(ParityMode::Off);
    for (definition, want) in [
        ("WillowGame.WeaponTypeDefinition", 1),
        ("WillowGame.EquipableItemDefinition", 1),
        (MISSION_ITEM_DEFINITION, 0),
    ] {
        let g = w.weapon(Some(definition));
        assert_eq!(w.quiet(g).unwrap(), Value::Int(want), "{definition}");
    }
}

/// NATIVE_INVENTORY_DEFINITION_GAPS.md section 4 (decision 2026-12-11-04): no definition 1, a subclass of a default
/// class 1, a usable item 0 when either use-on-pickup flag is set and 1 otherwise; a definition outside the inventory
/// definitions is bad data.
#[test]
fn the_gap_note_rows() {
    let mut w = world(ParityMode::Off);
    let g = w.weapon(None);
    assert_eq!(w.quiet(g).unwrap(), Value::Int(1));
    let g = w.weapon(Some("WillowGame.ToyArtifactDefinition"));
    assert_eq!(w.quiet(g).unwrap(), Value::Int(1));
    let g = w.weapon(Some(USABLE_ITEM_DEFINITION));
    assert_eq!(w.quiet(g).unwrap(), Value::Int(1));
    for flag in ["bPlayerUseItemOnPickup", "bAIUseItemOnPickup"] {
        let g = w.weapon(Some(USABLE_ITEM_DEFINITION));
        let Some(Value::Struct(data)) = w.vm.space.heap.get(g).ok().and_then(|_| {
            let class = w.vm.space.heap.get(g).unwrap().class;
            let p = w.vm.space.prop(class, "DefinitionData")?;
            w.vm.space.read(g, PropAddr::scalar(p)).ok().cloned()
        }) else {
            panic!("no definition data")
        };
        let Value::Object(Some(d)) = data.fields[0] else { panic!("no definition") };
        let class = w.vm.space.heap.get(d).unwrap().class;
        let p = w.vm.space.prop(class, flag).unwrap();
        w.vm.space.write(d, PropAddr::scalar(p), Value::Bool(true)).unwrap();
        assert_eq!(w.quiet(g).unwrap(), Value::Int(0), "{flag}");
    }
    let g = w.weapon(Some("Core.Object"));
    let e = w.quiet(g).unwrap_err();
    assert!(!matches!(e, VmError::NotYet(_)), "a data error, not a NotYet: {e}");
}

/// `GetCappedCurrencyAmount`'s rule (NATIVE_INVENTORY_DEFINITION_GAPS.md section 3) on invented amounts.
#[test]
fn currency_amounts_are_capped_by_type() {
    assert_eq!(capped_currency_amount(0, 123_456_789), CREDITS_CAP);
    assert_eq!(capped_currency_amount(1, 501), ERIDIUM_CAP);
    assert_eq!(capped_currency_amount(7, 1000), OTHER_CAP);
    assert_eq!(capped_currency_amount(2, -5), -5);
    assert_eq!(capped_currency_amount(13, 10), 0);
}

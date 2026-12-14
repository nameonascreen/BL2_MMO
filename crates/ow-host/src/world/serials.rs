//! BL2_MMO fork (decision 2026-12-14-07): a save's packed weapons resolved to their definitions, through the game's
//! asset libraries (package data), in our words from the executable's lookup (read locally with Ghidra):
//!
//! - **Widths:** `AssetLibraryManager.LibraryConfigs[type]` (`SublibraryBits`, `AssetBits`), read from the class
//!   default object; `ow_save::sav::serial` decodes a serial with them.
//! - **Sets:** set 0, the main game, is the libraries of the package `EditorAssetLibraries[0].LibrarySetPackage`
//!   (`GD_AssetLibraries`): the `PackageAssetLibrary` there whose `LibraryType` is the config's (the game builds its
//!   runtime sets natively; that it picks them by `LibraryType` is fitted, UNVERIFIED). Another set id is a DLC's
//!   `DownloadableAssetLibraryDefinition` whose `PackageDef.PackageId` is that id (fitted, UNVERIFIED; no save of the
//!   maintainer's uses one), `Libraries[type]`.
//! - **Lookup:** the library's `Sublibraries[sublibrary]` names a `PackageAssetSublibrary`; its
//!   `AssetPaths[asset]` gives the path components after the sublibrary's package (`None` components skipped). Both
//!   indices are bounds-checked, as the native does; out of range is None.

use std::collections::HashMap;

use ow_core::ObjectPath;
use ow_defs::store::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_save::sav::serial::{self, Decoded, LibIndex, Widths};

const MANAGER: &str = "WillowGame.AssetLibraryManager";

/// The asset libraries of an install, resolved as needed.
pub struct Libraries {
    pub widths: Widths,
    /// Each config's `LibraryType` class path.
    types: [String; 6],
    sets: HashMap<u8, [Option<ObjRef>; 6]>,
    pub notes: Vec<String>,
}

/// One saved weapon, resolved: what `crate::inventory::world_items::Item` and the weapon view read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedWeapon {
    pub quick_slot: u32,
    pub weapon_type: Option<String>,
    pub balance: Option<String>,
    pub manufacturer: Option<String>,
    pub grade: u32,
    pub game_stage: u32,
    /// The serial's unique id (`WeaponDefinitionData.UniqueId`).
    pub unique_id: u32,
    /// `(slot, part path)`, slots as `ow_save::sav::serial::PART_SLOTS` and `Prefix` / `Title`.
    pub parts: Vec<(String, String)>,
    /// Indices that did not resolve (`slot: reason`).
    pub missing: Vec<String>,
}

fn read(space: &ObjectSpace, o: ObjRef, name: &str, index: u32) -> Option<Value> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    space.read(o, PropAddr::element(p, index)).ok().cloned()
}

fn field_at<'v>(space: &ObjectSpace, v: &'v Value, name: &str, index: usize) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (entry, _) = layout.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()? + index)
}

fn text(space: &ObjectSpace, v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Name(n) => Some(space.names.text(*n).into_owned()),
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Int(i) => Some(i64::from(*i)),
        Value::Byte(b) => Some(i64::from(*b)),
        _ => None,
    }
}

fn object(v: Option<&Value>) -> Option<ObjRef> {
    match v? {
        Value::Object(o) => *o,
        _ => None,
    }
}

fn class_path(space: &ObjectSpace, v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Object(Some(o)) => Some(ow_attr::eval::object_path(space, *o)),
        Value::Class(Some(c)) => space.classes.get_layout(*c).map(|l| l.path().as_str().to_string()),
        _ => None,
    }
}

fn find_loaded(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Option<ObjRef> {
    let o = defs.find(space, &ObjectPath::parse(path).ok()?).ok().flatten()?;
    defs.ensure_loaded(space, o).ok()?;
    Some(o)
}

impl Libraries {
    /// Reads the widths and the main set's libraries.
    pub fn open(defs: &mut DefStore, space: &mut ObjectSpace) -> Result<Libraries, String> {
        let manager = defs.class_default(space, MANAGER).map_err(|e| format!("{MANAGER}: {e}"))?;
        let mut widths: Widths = [(0, 0); 6];
        let mut types: [String; 6] = Default::default();
        for (t, (w, ty)) in widths.iter_mut().zip(types.iter_mut()).enumerate() {
            let c = read(space, manager, "LibraryConfigs", t as u32).ok_or("AssetLibraryManager has no LibraryConfigs")?;
            let sub = int(field_at(space, &c, "SublibraryBits", 0)).ok_or("a LibraryConfig has no SublibraryBits")?;
            let asset = int(field_at(space, &c, "AssetBits", 0)).ok_or("a LibraryConfig has no AssetBits")?;
            if !(1..=31).contains(&sub) || !(0..=31).contains(&asset) || sub + asset > 32 {
                return Err(format!("LibraryConfigs[{t}]: {sub} + {asset} bits"));
            }
            *w = (sub as u32, asset as u32);
            *ty = class_path(space, field_at(space, &c, "LibraryType", 0)).unwrap_or_default();
        }
        let mut libs = Libraries { widths, types, sets: HashMap::new(), notes: Vec::new() };
        let package = match read(space, manager, "EditorAssetLibraries", 0) {
            Some(Value::Array(a)) => a.first().and_then(|s| text(space, field_at(space, s, "LibrarySetPackage", 0))),
            _ => None,
        }
        .ok_or("AssetLibraryManager names no main library set package")?;
        let paths = defs.exports_of_class_in(&package, "WillowGame.PackageAssetLibrary").map_err(|e| e.to_string())?;
        let mut main: [Option<ObjRef>; 6] = [None; 6];
        for p in paths {
            let Some(o) = defs.find(space, &p).ok().flatten() else { continue };
            if defs.ensure_loaded(space, o).is_err() {
                continue;
            }
            let ty = class_path(space, read(space, o, "LibraryType", 0).as_ref()).unwrap_or_default();
            match libs.types.iter().position(|t| t.eq_ignore_ascii_case(&ty)) {
                Some(t) if main[t].is_none() => main[t] = Some(o),
                Some(t) => libs.notes.push(format!("{p}: a second library of type {t}, not used")),
                None => libs.notes.push(format!("{p}: type {ty} is no config's")),
            }
        }
        libs.sets.insert(0, main);
        Ok(libs)
    }

    /// The libraries of set `id`: 0 the main game's, else a DLC's (module notes).
    fn set(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, id: u8) -> [Option<ObjRef>; 6] {
        if let Some(s) = self.sets.get(&id) {
            return *s;
        }
        let mut found = [None; 6];
        let class = "WillowGame.DownloadableAssetLibraryDefinition";
        let candidates: Vec<ObjRef> = defs
            .exports_of_class(class)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| find_loaded(defs, space, p.as_str()))
            .collect();
        for d in candidates {
            // The package definition is another object: loaded before its id is read.
            let def = object(read(space, d, "PackageDef", 0).as_ref());
            if let Some(p) = def {
                let _ = defs.ensure_loaded(space, p);
            }
            let pid = def.and_then(|p| int(read(space, p, "PackageId", 0).as_ref()));
            if pid == Some(i64::from(id)) {
                for (t, slot) in found.iter_mut().enumerate() {
                    *slot = object(read(space, d, "Libraries", t as u32).as_ref());
                    if let Some(l) = *slot {
                        let _ = defs.ensure_loaded(space, l);
                    }
                }
                break;
            }
        }
        if found.iter().all(Option::is_none) {
            self.notes.push(format!("set {id}: no DLC asset library names it"));
        }
        self.sets.insert(id, found);
        found
    }

    /// The object path an index names.
    pub fn resolve(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, ty: usize, i: LibIndex) -> Result<String, String> {
        let library = self.set(defs, space, i.set)[ty].ok_or_else(|| format!("set {} has no library of type {ty}", i.set))?;
        defs.ensure_loaded(space, library).map_err(|e| e.to_string())?;
        let subs = match read(space, library, "Sublibraries", 0) {
            Some(Value::Array(a)) => a,
            _ => return Err("the library has no Sublibraries".into()),
        };
        let sub_name = subs
            .get(i.sublibrary as usize)
            .and_then(|v| text(space, Some(v)))
            .ok_or_else(|| format!("sublibrary {} of {} is out of range", i.sublibrary, subs.len()))?;
        let sub = find_loaded(defs, space, &sub_name).ok_or_else(|| format!("{sub_name} is not in the packages"))?;
        let assets = match read(space, sub, "AssetPaths", 0) {
            Some(Value::Array(a)) => a,
            _ => return Err(format!("{sub_name} has no AssetPaths")),
        };
        let entry = assets.get(i.asset as usize).ok_or_else(|| format!("asset {} of {} in {sub_name} is out of range", i.asset, assets.len()))?;
        let package = sub_name.split('.').next().unwrap_or_default().to_string();
        let mut path = package;
        for k in 0..6 {
            match text(space, field_at(space, entry, "PathComponentNames", k)) {
                Some(n) if !n.eq_ignore_ascii_case("None") && !n.is_empty() => {
                    path.push('.');
                    path.push_str(&n);
                }
                _ => {}
            }
        }
        Ok(path)
    }

    /// BL2_MMO fork (decision 2026-12-14-12): a save's packed item, decoded and resolved as a weapon is, from the item
    /// libraries: `weapon_type` holds the item type and `parts` the `Alpha`..`Material` item parts, then `Prefix` /
    /// `Title`.
    pub fn item(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, item_serial: &[u8]) -> Result<SavedWeapon, String> {
        let w = match serial::decode(item_serial, &self.widths).map_err(|e| e.to_string())? {
            Decoded::Item(w) => w,
            Decoded::Weapon(_) => return Err("the serial is a weapon's".into()),
        };
        let mut out = SavedWeapon { grade: w.grade, game_stage: w.game_stage, unique_id: w.unique_id, ..Default::default() };
        let mut missing = Vec::new();
        let mut get = |ty: usize, what: &str, i: Option<LibIndex>, missing: &mut Vec<String>| -> Option<String> {
            match self.resolve(defs, space, ty, i?) {
                Ok(p) => Some(p),
                Err(e) => {
                    missing.push(format!("{what}: {e}"));
                    None
                }
            }
        };
        out.weapon_type = get(serial::ITEM_TYPES, "type", w.weapon_type, &mut missing);
        out.balance = get(serial::BALANCES, "balance", w.balance, &mut missing);
        out.manufacturer = get(serial::MANUFACTURERS, "manufacturer", w.manufacturer, &mut missing);
        let named = serial::ITEM_PART_SLOTS.iter().zip(w.parts).chain([(&"Prefix", w.prefix), (&"Title", w.title)]);
        for (slot, i) in named {
            if let Some(p) = get(serial::ITEM_PARTS, slot, i, &mut missing) {
                out.parts.push(((*slot).to_string(), p));
            }
        }
        out.missing = missing;
        Ok(out)
    }

    /// A save's packed weapon, decoded and resolved.
    pub fn weapon(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, p: &ow_save::model::Packed) -> Result<SavedWeapon, String> {
        let w = match serial::decode(&p.serial, &self.widths).map_err(|e| e.to_string())? {
            Decoded::Weapon(w) => w,
            Decoded::Item(_) => return Err("the serial is an item's".into()),
        };
        let mut out = SavedWeapon { quick_slot: p.quick_slot, grade: w.grade, game_stage: w.game_stage, unique_id: w.unique_id, ..Default::default() };
        let mut get = |ty: usize, what: &str, i: Option<LibIndex>, missing: &mut Vec<String>| -> Option<String> {
            match self.resolve(defs, space, ty, i?) {
                Ok(p) => Some(p),
                Err(e) => {
                    missing.push(format!("{what}: {e}"));
                    None
                }
            }
        };
        let mut missing = Vec::new();
        out.weapon_type = get(serial::WEAPON_TYPES, "type", w.weapon_type, &mut missing);
        out.balance = get(serial::BALANCES, "balance", w.balance, &mut missing);
        out.manufacturer = get(serial::MANUFACTURERS, "manufacturer", w.manufacturer, &mut missing);
        let named = serial::PART_SLOTS.iter().zip(w.parts).chain([(&"Prefix", w.prefix), (&"Title", w.title)]);
        for (slot, i) in named {
            if let Some(p) = get(serial::WEAPON_PARTS, slot, i, &mut missing) {
                out.parts.push(((*slot).to_string(), p));
            }
        }
        out.missing = missing;
        Ok(out)
    }
}

/// BL2_MMO fork (decision 2026-12-14-12): every item of the player's own saves resolves from the install's libraries
/// (needs `OW_GAME`, the install's `CookedPCConsole`, and `OW_SAVE_DIR`; prints each).
#[cfg(test)]
mod real_items {
    #[test]
    #[ignore = "needs the player's own saves (OW_SAVE_DIR) and the install (OW_GAME, its CookedPCConsole)"]
    fn the_players_items_resolve() {
        let cooked = std::path::PathBuf::from(std::env::var("OW_GAME").expect("OW_GAME"));
        let dir = std::env::var("OW_SAVE_DIR").expect("OW_SAVE_DIR");
        let store = ow_assets::movement::sanctuary::installed_store(&cooked).unwrap();
        let mut defs = ow_defs::store::DefStore::new(store, ow_defs::identity::IdentityPolicy::FirstInScanOrder, ow_core::ParityMode::Off);
        let mut space = ow_object::heap::ObjectSpace::new();
        let mut libs = super::Libraries::open(&mut defs, &mut space).unwrap();
        let (mut ok, mut all) = (0, 0);
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_none_or(|x| x != "sav") {
                continue;
            }
            let m = ow_save::proto::Message::parse(&ow_save::sav::read(&std::fs::read(&p).unwrap()).unwrap()).unwrap();
            for packed in ow_save::model::packed_items(&m) {
                all += 1;
                let i = libs.item(&mut defs, &mut space, &packed.serial).unwrap();
                eprintln!("{:?} {:?} quantity {} equipped {} stage {} parts {} missing {:?}", i.weapon_type, i.balance, packed.quantity, packed.equipped, i.game_stage, i.parts.len(), i.missing);
                if i.weapon_type.is_some() && i.balance.is_some() && i.missing.is_empty() {
                    ok += 1;
                }
            }
        }
        eprintln!("{ok} of {all} items resolved fully");
        assert!(all > 0);
    }
}

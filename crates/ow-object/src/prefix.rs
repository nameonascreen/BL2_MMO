//! Owner: lane W3-DECODE. Where an exported object's tagged properties start: the property prefix of
//! `instantiate_export` (architecture section 3.3), the three values the C++ `Runtime::instantiateExport` accepts
//! (`src/vm.cpp`).
//!
//! An export's payload does not start with its tags. Before them come a few bytes that depend on what kind of object
//! it is; the C++ VM and the tools pass the count in by hand: 4 for an ordinary object (one word: the net index), 8 for
//! a component, 26 for an actor placed in a level. The numbers are copied from the C++ and the tools that established
//! them (`docs/verification/SANCTUARY_MOVER_PROTOTYPE.md`, `SANCTUARY_TERRAIN_BSP_HANDOFF.md`); what the bytes mean,
//! and which prefix a given export needs, are observations of the installed packages, UNVERIFIED as a rule of the game
//! (ROADMAP Phase 0, "the observed 4-byte prefix is UNVERIFIED as a rule").

/// The bytes before an export's tags. The discriminant is the byte count. `#[non_exhaustive]` (granted to W3-DEFS):
/// distribution subobjects may need a 16-byte case (PHASELOCK_STOCK_DATA.md). [`PropertyPrefix::Template`] is that
/// case for a component inside a class default object (decision 2026-11-16-70); the C++ VM accepts only the other
/// three, so [`PropertyPrefix::from_bytes`] does not give it.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyPrefix {
    /// An ordinary object: 4 bytes.
    Ordinary = 4,
    /// An actor placed in a level: 26 bytes.
    PlacedActor = 26,
    /// A component: 8 bytes.
    Component = 8,
    /// A component inside a class default object (a template): 16 bytes, its own name as a name at 4 (decision
    /// 2026-11-16-70, a census of the installed packages; UNVERIFIED as a rule of the game). The definition store's
    /// only, `ParityMode::Off`: the C++ VM reads no such object.
    Template = 16,
}

impl PropertyPrefix {
    /// The byte count.
    pub fn bytes(self) -> usize {
        self as usize
    }

    /// The prefix of `bytes` bytes; `None` for any count the C++ refuses ("unsupported exported object request").
    pub fn from_bytes(bytes: usize) -> Option<PropertyPrefix> {
        match bytes {
            4 => Some(PropertyPrefix::Ordinary),
            8 => Some(PropertyPrefix::Component),
            26 => Some(PropertyPrefix::PlacedActor),
            _ => None,
        }
    }
}

/// BL2_MMO fork (decision 2026-12-13-05): the classes whose exports start with a native array of 16-bit values (a count,
/// then that many 2-byte entries: the dominant light's shadow map) before the object's own prefix. A census of the
/// installed packages: all 41 `DominantDirectionalLightComponent` exports (39 placed, whose tags then start 8 bytes
/// later and end exactly at the export's end; 2 class-default templates, an empty array then the 16-byte template)
/// and the one `DominantSpotLightComponent` (a class-default template, the same). `DominantPointLightComponent` has no
/// such array. A fit to the packages, UNVERIFIED as the game's native serializer.
pub const LEADING_U16_ARRAY_CLASSES: &[&str] = &["DominantDirectionalLightComponent", "DominantSpotLightComponent"];

/// The bytes before the prefix of export `entry` of `pkg`: 0 for most classes; for a class in
/// [`LEADING_U16_ARRAY_CLASSES`], 4 plus twice the leading count. `None` when that count is negative or the array
/// would not fit inside the export.
pub fn leading_bytes(pkg: &ow_package::package::Package, entry: &ow_package::tables::ObjectEntry) -> Option<usize> {
    if entry.class == 0 {
        return Some(0);
    }
    let class = pkg.object(entry.class).ok()?;
    if !LEADING_U16_ARRAY_CLASSES.iter().any(|c| class.name.eq_ignore_ascii_case(c)) {
        return Some(0);
    }
    let (start, size) = (usize::try_from(entry.offset).ok()?, usize::try_from(entry.size).ok()?);
    let word = pkg.data.get(start..start.checked_add(4)?)?;
    let count = usize::try_from(i32::from_le_bytes(word.try_into().ok()?)).ok()?;
    let lead = count.checked_mul(2)?.checked_add(4)?;
    (lead <= size).then_some(lead)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_bytes_gives_only_the_three_cxx_prefixes() {
        for prefix in [
            PropertyPrefix::Ordinary,
            PropertyPrefix::Component,
            PropertyPrefix::PlacedActor,
        ] {
            assert_eq!(PropertyPrefix::from_bytes(prefix.bytes()), Some(prefix));
        }
        assert_eq!(PropertyPrefix::Ordinary.bytes(), 4);
        assert_eq!(PropertyPrefix::Component.bytes(), 8);
        assert_eq!(PropertyPrefix::PlacedActor.bytes(), 26);
        // The template prefix is not one the C++ accepts.
        assert_eq!(PropertyPrefix::Template.bytes(), 16);
        assert_eq!(PropertyPrefix::from_bytes(16), None);
        for other in [0, 1, 3, 5, 12, 25, 27, usize::MAX] {
            assert_eq!(PropertyPrefix::from_bytes(other), None);
        }
    }

    /// BL2_MMO fork (decision 2026-12-13-05), on an invented package (AGENTS.md rule 9): a class in
    /// `LEADING_U16_ARRAY_CLASSES` leads with 4 + 2 x count bytes (counts 0 and 3); another class leads with none; a
    /// negative count, or an array longer than the export, gives `None`.
    #[test]
    fn leading_u16_arrays_are_counted_for_their_classes_only() {
        use ow_package::testkit::PackageBuilder;
        let mut p = PackageBuilder::new_empty();
        let pkg_ref = p.add_import("Core", "Package", 0, "Engine");
        let dominant = p.add_import("Core", "Class", pkg_ref, "DominantDirectionalLightComponent");
        let point = p.add_import("Core", "Class", pkg_ref, "DominantPointLightComponent");
        let word = |v: i32| v.to_le_bytes().to_vec();
        let three = [word(3), vec![1, 0, 2, 0, 3, 0], vec![0; 12]].concat();
        let a = p.add_export(dominant, "A", three);
        let b = p.add_export(dominant, "B", [word(0), vec![0; 20]].concat());
        let c = p.add_export(point, "C", [word(7), vec![0; 20]].concat());
        let d = p.add_export(dominant, "D", [word(-1), vec![0; 20]].concat());
        let e = p.add_export(dominant, "E", [word(100), vec![0; 8]].concat());
        let raw = p.build();
        let pkg = ow_package::package::Package::from_bytes(std::path::PathBuf::new(), "Invented".into(), &raw).unwrap();
        let lead = |r: i32| leading_bytes(&pkg, pkg.object(r).unwrap());
        assert_eq!(lead(a), Some(10));
        assert_eq!(lead(b), Some(4));
        assert_eq!(lead(c), Some(0));
        assert_eq!(lead(d), None);
        assert_eq!(lead(e), None);
    }
}

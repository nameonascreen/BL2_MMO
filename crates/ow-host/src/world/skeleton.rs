//! Owner: BL2_MMO fork. The host's [`SkeletonSource`] for `ow_world::world::skeletal`: a skeletal mesh's reference
//! skeleton, LOD counts and stored bounds read from the mesh's own package export with ow-assets' reader
//! (`ow_assets::skeletal_lods`, a fitted layout checked by structural oracles, UNVERIFIED), the package half of
//! `ow-cli`'s `PskExports` (the host has no UModel exports). AI-assisted (Claude Code, BL2_MMO fork).

use ow_world::world::skeletal::{BoneBind, MeshBounds, ReferenceSkeleton, SkeletonBone, SkeletonSource};

/// Where an export's tagged properties start in its payload (after the 4-byte net index), as `ow-cli` passes it.
const EXPORT_PROPERTY_OFFSET: usize = 4;

/// The package-only source.
pub struct PackageSkeletons;

fn read(package: &ow_package::package::Package, index: i32) -> Result<ow_assets::skeletal_lods::SkeletalLodModels, String> {
    let typer = ow_package::schema::SchemaTyper::new_empty();
    ow_assets::skeletal_lods::read_lod_models(package, index, EXPORT_PROPERTY_OFFSET, &typer).map_err(|e| e.to_string())
}

impl SkeletonSource for PackageSkeletons {
    fn skeleton(&self, _package: &str, _path: &str, _leaf: &str) -> Result<Option<ReferenceSkeleton>, String> {
        Ok(None)
    }

    fn skeleton_in(&self, package: &ow_package::package::Package, index: i32) -> Result<Option<ReferenceSkeleton>, String> {
        let r = read(package, index)?;
        Ok(Some(ReferenceSkeleton {
            bones: r
                .skeleton
                .iter()
                .map(|b| SkeletonBone {
                    name: b.name.clone(),
                    parent: b.parent,
                    bind: Some(BoneBind { rotation: b.rotation, translation: b.position }),
                })
                .collect(),
        }))
    }

    fn lod_count_in(&self, package: &ow_package::package::Package, index: i32) -> Result<Option<usize>, String> {
        read(package, index).map(|l| Some(l.prefix.lod_count))
    }

    fn lod_trailing_in(&self, package: &ow_package::package::Package, index: i32) -> Result<Option<Vec<usize>>, String> {
        read(package, index).map(|l| Some(l.models.iter().map(|m| m.trailing).collect()))
    }

    fn mesh_bounds_in(&self, package: &ow_package::package::Package, index: i32) -> Result<Option<MeshBounds>, String> {
        let r = read(package, index)?;
        let p = &r.prefix;
        Ok(Some(MeshBounds { origin: p.bounds_origin, extent: p.bounds_extent, bones: p.bones }))
    }
}

/// The aim-offset profiles reader over the node's own export (`ow_assets::aim_profiles`, a fitted layout checked by
/// structural oracles, UNVERIFIED): `ow-cli`'s `AssetProfiles`, as ow-world's `ProfileSource`.
pub struct AssetProfiles;

impl ow_world::world::aim_profiles::ProfileSource for AssetProfiles {
    fn profiles_in(
        &self,
        package: &ow_package::package::Package,
        index: i32,
        property_offset: usize,
    ) -> Result<ow_world::world::aim_profiles::SourceProfiles, String> {
        let read = ow_assets::aim_profiles::read_export(package, index, property_offset).map_err(|e| e.to_string())?;
        let profiles = read.profiles.map(|p| {
            p.into_iter()
                .map(|x| ow_world::world::aim_profiles::SourceProfile {
                    name: x.profile_name,
                    bones: x.components.into_iter().map(|c| c.bone_name).collect(),
                })
                .collect()
        });
        Ok((profiles, read.tags_end))
    }
}

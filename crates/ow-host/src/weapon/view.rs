//! Owner: lane V2-VIEWMODEL (BL2_MMO fork, visual parity plan). The first-person view model: Maya's arms and the held
//! weapon as the packages describe them, placed and projected by the weapon type's first-person fields, drawn into
//! the HDR scene target with a depth buffer of their own, and the muzzle socket's pose each frame for the combat
//! effects.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (`ow-package --def-dump`),
//! the records named below, and public UE3 behaviour (named, UNVERIFIED for BL2). No listing, decompiler output or
//! third-party code was used; no bl-sdk live read and no REA decode were available (neither is installed here).
//! Decision: `docs/decisions/2026-12/*-first-person-view-model*`. **Everything here is "the host drew this"**: no
//! real-game reference capture of this host's frames has been compared.
//!
//! **What is read** ([`ViewDefs::read`]):
//! - The arms: the body class's `FirstPersonHands` component (`BodyClassDefinition`; Maya's is [`BODY_CLASS`]), its
//!   `SkeletalMesh` (read with lane V2-PAWNS' package reader, LOD 0) and `Materials`; the mesh's `Sockets`. Posed by
//!   H7's hands tree with the AnimSets lane H6-SKIN used (`HANDS_SETS`), read from the packages by lane V2-ANIMSEQ's
//!   decoder (a `.psa` under the export roots wins).
//! - The weapon type (`WeaponTypeDefinition`): `PlayerViewOffset`, `FirstPersonMeshFOV`,
//!   `AttachmentData.FirstPersonAttachmentSocket` (the arms socket the gun hangs from), `MuzzleFlashSocket`,
//!   `BoneToHideOnMesh` / `AdditionalBoneToHideOnMesh`, and `GestaltMesh`, a `GestaltSkeletalMeshDefinition`: its
//!   `GestaltSkeletalMesh` (one mesh holding every part variant), `GestaltInfos[0].Parts` (each fragment's name,
//!   material slot, first index and triangle count in LOD 0's index buffer) and `GestaltSocketMappings` (a fragment's
//!   own socket name and its mangled name in the shared mesh).
//! - The weapon's parts: a weapon file's (`--weapon`, or `OW_CAPTURE_WEAPON` in captures), else the first weighted
//!   part of each enabled slot of a balance's `WeaponPartListCollection` (the capture's stand-in, [`VIEW_BALANCE`];
//!   the elemental slot is left out so the stand-in fires a normal element, as the capture's combat table assumes).
//!   That is not a roll: it is a fixed, labelled test weapon. Each part draws its `GestaltModeSkeletalMeshName` plus
//!   the non-`None` `AdditionalGestaltModeSkeletalMeshNames`, and a part named `*_None` draws nothing
//!   (WEAPON_VISUALS.md section 2: the rule met six real guns' fragment lists and triangle totals). The material part's
//!   `Material` replaces the mesh's slot 0 material (a host reading, UNVERIFIED; the record saw the game's weapon
//!   draw one material instance).
//!
//! **Placement** (WEAPON_VISUALS.md section 10, read live on five weapons in an earlier session): the arms mesh
//! origin is the eye plus the type's `PlayerViewOffset` along the view's forward, right and up axes, the mesh turned
//! with the view, and in the idle clip the `Camera` bone sits [`IDLE_CAMERA_OFFSET`] from that origin. The host
//! anchors the pose's `Camera` bone at the eye plus `PlayerViewOffset` plus that offset ([`arms_placement`]): the live
//! rule exactly when the pose is the idle, and the retired host's rule (it pinned the bone and added the offset; bone
//! positions then matched the live ones to about 0.1 cm). It keeps the arms in view when the idle clip is not decoded
//! and the tree falls back to the reference pose (lane V2-ANIMPERTRACK: the hands' per-track compressed clips now
//! decode, so the idle drives the pose). That the arms take the view's rotation unchanged is UNVERIFIED (the live read was
//! of the origin). The hands component's own template translation and rotation are read and reported, not added (the
//! live origin already is the component's world position). The gun's mesh hangs from the arms socket the type names
//! ([`socket_world`]: the socket's relative location, rotation and scale on its bone, then the bone's pose, then the
//! arms' placement; UE3's socket rule, public, UNVERIFIED for BL2). The gun is drawn in its bind pose (its own
//! AnimTree and fire or reload clips are not driven), with the type's hidden bones collapsed to zero scale, as UE3's
//! `HideBone` does (public, UNVERIFIED).
//!
//! **Projection**: the type's `FirstPersonMeshFOV` as a horizontal angle at the frame's aspect (the reading under which
//! six guns matched real frames, WEAPON_VISUALS.md section 10; the engine's rule is not read), near plane
//! [`VIEW_NEAR`] uu, no far plane, reverse-Z. The view model clears and uses its own depth buffer, so a wall in front
//! of the eye never cuts it: the effect of UE3's foreground depth priority group (BL2's script attaches its
//! first-person hand effects with that group, NATIVE_PHASELOCK_PRESENTATION.md). A type with no FOV draws at
//! [`FALLBACK_FOV`], labelled.
//!
//! **Sway and bob**: the type names `ViewModelRotationAmt`, `ViewModelTranslationAmt`, `ViewModelLeadPivotName`,
//! `ViewModelRotationOriginOffset` and `BobDamping`, but how the native code turns them into motion is not read. The
//! view model is left still and the names are reported ([`ViewDefs::sway`]).
//!
//! **Lighting**: the skin shader's sun, sky and the camera's run-time light list (lane V3-DYNLIGHTS). No dynamic
//! shadow map: the host's map is fitted to world casters around the eye, and the view model's true world position is
//! inside the player's own capsule while it is drawn with another projection, so a lookup there would shadow it by
//! the pawn's own casters at the wrong place; UE3 games normally keep the foreground group out of world shadows. The
//! sun is therefore unshadowed on the view model indoors, a documented gap (the pawn's light environment, which the
//! game uses for the arms through `ArmsDynamicLightEnvironment`, is not wired here).
//!
//! **Order in the frame**: the view model draws into the HDR scene target after the world (its ink, translucency and
//! particles) and before the post-process entries that run after the scene. The packages put the Uber entry (bloom,
//! the colour grade, tone mapping) and FXAA at `SceneDPG` `SDPG_PostProcess`, which public UE3 runs after the
//! foreground group, so they apply to the view model; the edge detection (`SDPG_WorldPreAlphaPostProcess`) runs before
//! translucency on the world only, so the view model has no ink here (the real game shows ink on guns, WEAPON_VISUALS
//! section 8: an open gap). The world's particles (the muzzle flash, the tracer) draw before the view model, so the gun
//! covers the part of a flash sprite that overlaps it.
//!
//! **The muzzle** ([`ViewModel::frame`]): the barrel fragment's mapping of the type's `MuzzleFlashSocket` to its mangled
//! socket in the shared mesh, that socket's pose on the gun. The flash and tracer are world particles drawn with the
//! world's projection, so the point given to the combat effects is the muzzle moved, at its own view depth, to where
//! the world projection shows the foreground muzzle on screen ([`screen_matched`]; a host rule).

use std::path::PathBuf;
use std::time::Duration;

use ow_assets::skeletal::SkeletalMesh;
use ow_core::units::Rotator;
use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::anim::arms::{Arms, whole_steps};
use crate::anim::gpu::{SectionLook, SkinnedMesh, bind_normals};
use crate::anim::pawns::look::{self, Outcome, SectionChoice, TextureCache};
use crate::anim::pose::{Pose, Skeleton};
use crate::anim::skin::skin_matrices;
use crate::frame::{Affine, Mat4, Placement, ToEngine, rotator_axes};
use crate::render::{DEPTH_FORMAT, Lighting};
use crate::scene::{Scene, read, struct_field};

/// Maya's body class: its `FirstPersonHands` is the arms component.
pub const BODY_CLASS: &str = "GD_Siren_Streaming.BodyClass_Siren";
/// The capture's stand-in weapon: a balance whose part list gives the parts (module notes). Its type is the Maliwan
/// pistol type the capture's combat table reads.
pub const VIEW_BALANCE: &str = "GD_Weap_Pistol.A_Weapons.Pistol_Maliwan";
/// The view model's near plane, uu (a host choice, as H6-SKIN's arms used).
pub const VIEW_NEAR: f32 = 1.0;
/// The horizontal FOV when the type gives none, degrees (the record's value for most types; labelled when used).
pub const FALLBACK_FOV: f32 = 45.0;
/// A debugging switch: this environment variable, a horizontal angle in degrees, replaces the view model's FOV, so a
/// pose that hangs outside the game's narrow foreground view (the reference pose, when the idle clip is not
/// decoded) can be seen. Not the game's look; the census labels it.
pub const FOV_OVERRIDE: &str = "OW_VIEWMODEL_FOV";
/// The slots the stand-in parts are taken from, in the balance's field names (elemental left out: module notes).
const STAND_IN_SLOTS: [(&str, &str); 8] = [
    ("Body", "BodyPartData"),
    ("Grip", "GripPartData"),
    ("Barrel", "BarrelPartData"),
    ("Sight", "SightPartData"),
    ("Stock", "StockPartData"),
    ("Accessory1", "Accessory1PartData"),
    ("Accessory2", "Accessory2PartData"),
    ("Material", "MaterialPartData"),
];
/// The type's fields that name sway and bob (read, reported, not applied).
const SWAY_FIELDS: [&str; 5] =
    ["ViewModelRotationAmt", "ViewModelTranslationAmt", "ViewModelLeadPivotName", "ViewModelRotationOriginOffset", "BobDamping"];

// ------------------------------------------------------------------------------------------------- what is read

/// One `SkeletalMeshSocket`, as read (omitted fields are the defaults: location 0, rotation 0, scale 1).
#[derive(Debug, Clone, PartialEq)]
pub struct SocketDef {
    pub name: String,
    pub bone: String,
    pub location: [f32; 3],
    pub rotation: Rotator,
    pub scale: [f32; 3],
}

impl SocketDef {
    /// The socket's transform relative to its bone: scale, rotation, then location (UE3's socket matrix).
    pub fn affine(&self) -> Option<Affine> {
        Placement::new(self.location, self.rotation, 1.0, self.scale).affine()
    }
}

/// One gestalt fragment: its name, material slot, and its range in LOD 0's index buffer.
#[derive(Debug, Clone, PartialEq)]
pub struct FragmentDef {
    pub name: String,
    pub material: usize,
    pub first_index: u32,
    pub triangles: u32,
}

/// One part of the weapon: its slot, path, the fragments it draws, and a material part's material.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartDef {
    pub slot: String,
    pub path: String,
    pub fragments: Vec<String>,
    pub material: Option<String>,
    /// Lane V1-WEAPMAT hook: the part's `MaterialVectorParameterValues` (name, linear RGBA).
    pub vectors: Vec<(String, [f32; 4])>,
    /// BL2_MMO fork (decision 2026-12-12-09): the part's `bIsGestaltMode`, when it reads ([`drawn_fragments`]).
    pub gestalt_mode: Option<bool>,
}

/// The arms component.
#[derive(Debug, Clone, Default)]
pub struct HandsDef {
    pub component: String,
    pub mesh: Option<ObjRef>,
    pub mesh_path: String,
    pub materials: Vec<Option<ObjRef>>,
    /// The template's `Translation` and `Rotation`, reported (module notes).
    pub translation: [f32; 3],
    pub rotation: Rotator,
}

/// What the view model reads from the packages for one character and weapon.
#[derive(Debug, Clone, Default)]
pub struct ViewDefs {
    pub weapon_type: Option<String>,
    pub view_offset: [f32; 3],
    pub mesh_fov: Option<f32>,
    pub attach_socket: Option<String>,
    pub muzzle_socket: Option<String>,
    pub hidden_bones: Vec<String>,
    /// The sway and bob fields the type sets, with their values as text (sway not applied; `BobDamping` is, below).
    pub sway: Vec<(String, String)>,
    /// BL2_MMO fork: the type's `BobDamping`, for the arms' `WeaponBob`.
    pub bob_damping: Option<f32>,
    pub parts: Vec<PartDef>,
    /// Where the parts came from (a weapon file, a balance's first entries, none).
    pub parts_from: String,
    pub gestalt: Option<String>,
    pub gestalt_mesh: Option<ObjRef>,
    pub gestalt_mesh_path: String,
    /// BL2_MMO fork (decision 2026-12-12-10): the mesh is an item's `NonCompositeSkeletalMesh`, drawn whole (every
    /// section), not a gestalt mesh's chosen fragments.
    pub whole_mesh: bool,
    pub fragments: Vec<FragmentDef>,
    /// (fragment, original socket name, mangled socket name).
    pub socket_map: Vec<(String, String, String)>,
    pub hands: HandsDef,
    /// BL2_MMO fork: the first-person weapon hold the type's `BodyWeaponHoldName` picks from the body class's
    /// `FirstPersonWeaponHoldDefs` (through `WeaponActionParentClass` when the class lists none): its name, its
    /// `AnimSetList`, and the special move its fire action (`Action` 1) names, from the hold or else the class's
    /// `DefaultFirstPersonWeaponHoldDef`. Which of a hold's conditional fire moves the game picks is not read (the
    /// first one is taken, UNVERIFIED).
    pub hold: Option<HoldDef>,
    /// BL2_MMO fork: the type's `RecoilAnimScaleCurve` (in value, out value) points and `ZoomedRecoilAnimScale`.
    pub recoil_curve: Vec<(f32, f32)>,
    pub zoomed_recoil_scale: Option<f32>,
    /// BL2_MMO fork: the manufacturer the gates were evaluated with (`ViewSources::manufacturer`).
    pub manufacturer: Option<String>,
    /// BL2_MMO fork: the gun mesh's own clips: the type's `WeaponAnimSet` and the first ungated `AnimationName` of
    /// its `WeaponIdleAnimations`, `WeaponFireAnimations` and `WeaponReloadAnimations` (gated entries are not
    /// evaluated, UNVERIFIED). The type's `WeaponAnimTree` is not run: the clips are sampled directly.
    pub gun_anim_set: Option<String>,
    pub gun_idle: Option<String>,
    pub gun_fire: Option<String>,
    pub gun_reload: Option<String>,
    /// BL2_MMO fork: the type's `AnimNodeSlotName`, the arms tree slot its weapon animations play in.
    pub arms_slot: Option<String>,
    /// What did not read, with why.
    pub notes: Vec<String>,
}

/// BL2_MMO fork: one first-person weapon hold (see [`ViewDefs::hold`]).
#[derive(Debug, Clone, Default)]
pub struct HoldDef {
    pub name: String,
    pub path: String,
    pub anim_sets: Vec<String>,
    pub fire: Option<FireMove>,
    /// The reload action's (`Action` 3) first ungated special move, from the hold or the default hold.
    pub reload: Option<FireMove>,
    /// Lane R5-MELEE-GRENADE hook: the melee's and the throw's first ungated moves (`BWA_Melee`,
    /// `BWA_ThrowGrenade`, codes read by name: `crate::melee::action_codes`), from the hold or the default hold.
    pub melee: Option<FireMove>,
    pub throw: Option<FireMove>,
}

/// BL2_MMO fork: a `SpecialMove_FirstPerson` the hold plays on fire.
#[derive(Debug, Clone, Default)]
pub struct FireMove {
    pub path: String,
    pub clip: String,
    pub node: String,
    pub play_rate: f32,
    pub blend_in: f32,
    pub blend_out: f32,
}

/// What [`ViewDefs::read`] is asked for.
#[derive(Debug, Clone, Default)]
pub struct ViewSources {
    pub body_class: String,
    pub weapon_type: Option<String>,
    /// (slot, part path), as a weapon file names them.
    pub parts: Vec<(String, String)>,
    /// A balance to take the type (when none is given) and stand-in parts (when none are given) from.
    pub balance: Option<String>,
    /// BL2_MMO fork: the weapon's manufacturer (a weapon file's `manufacturer`), else the balance's first.
    pub manufacturer: Option<String>,
}

struct Reader<'a> {
    defs: &'a mut DefStore,
    space: &'a mut ObjectSpace,
    notes: Vec<String>,
}

/// BL2_MMO fork: what a hold's gate expressions are evaluated against (see `Reader::gate`).
#[derive(Debug, Clone, Default)]
struct GateContext {
    /// The manufacturer definition's object name (`Jakobs`, `Maliwan`, ...).
    manufacturer: Option<String>,
    /// The weapon type, for its `AnimThresholdValues` and `ReloadTime`.
    weapon_type: Option<ObjRef>,
}

impl Reader<'_> {
    fn find(&mut self, path: &str) -> Option<ObjRef> {
        let p = ObjectPath::parse(path).ok()?;
        match self.defs.find(self.space, &p) {
            Ok(Some(o)) => self.loaded(o),
            Ok(None) => {
                self.notes.push(format!("{path}: not found"));
                None
            }
            Err(e) => {
                self.notes.push(format!("{path}: {e}"));
                None
            }
        }
    }
    fn loaded(&mut self, o: ObjRef) -> Option<ObjRef> {
        match self.defs.ensure_loaded(self.space, o) {
            Ok(()) => Some(o),
            Err(e) => {
                self.notes.push(format!("an object did not load: {e}"));
                None
            }
        }
    }
    fn path(&self, o: ObjRef) -> String {
        if let Some(p) = self.defs.handle_path(o) {
            return p;
        }
        match self.space.heap.get(o).ok().map(|h| h.origin) {
            Some(ow_object::heap::Origin::Export { package, index } | ow_object::heap::Origin::Resource { package, index }) => {
                ow_defs::identity::full_path(self.defs.packages().get(package), index).unwrap_or_else(|_| format!("{o:?}"))
            }
            _ => format!("{o:?}"),
        }
    }
    fn value(&self, o: ObjRef, name: &str) -> Option<Value> {
        read(self.space, o, name).ok().flatten().cloned()
    }
    fn object(&self, o: ObjRef, name: &str) -> Option<ObjRef> {
        match self.value(o, name)? {
            Value::Object(Some(r)) => Some(r),
            _ => None,
        }
    }
    fn name_text(&self, v: &Value) -> Option<String> {
        match v {
            Value::Name(n) => Some(self.space.names.text(*n).into_owned()).filter(|t| t != "None"),
            _ => None,
        }
    }
    fn name(&self, o: ObjRef, name: &str) -> Option<String> {
        self.name_text(&self.value(o, name)?)
    }
    fn field(&self, v: &Value, name: &str) -> Option<Value> {
        struct_field(self.space, v, name).cloned()
    }
    fn f32_of(v: Option<Value>) -> Option<f32> {
        match v? {
            Value::Float(f) => Some(f),
            Value::Int(i) => Some(i as f32),
            Value::Byte(b) => Some(f32::from(b)),
            _ => None,
        }
    }
    fn vector(&self, v: Option<&Value>, default: [f32; 3]) -> [f32; 3] {
        match v {
            Some(v) => ["X", "Y", "Z"].map(|k| Self::f32_of(self.field(v, k)).unwrap_or(0.0)),
            None => default,
        }
    }
    fn rotator(&self, v: Option<&Value>) -> Rotator {
        let int = |k: &str| match v.and_then(|v| self.field(v, k)) {
            Some(Value::Int(i)) => i,
            _ => 0,
        };
        Rotator::new(int("Pitch"), int("Yaw"), int("Roll"))
    }
    fn array(&self, o: ObjRef, name: &str) -> Vec<Value> {
        match self.value(o, name) {
            Some(Value::Array(a)) => a.to_vec(),
            _ => Vec::new(),
        }
    }
    /// Every element of static-array property `name` of `o`.
    fn static_array(&self, o: ObjRef, name: &str) -> Vec<Value> {
        let Some(class) = self.space.heap.get(o).ok().map(|h| h.class) else { return Vec::new() };
        let Some(p) = self.space.prop(class, name) else { return Vec::new() };
        let dim = self.space.classes.decl(p).map_or(1, |d| d.array_dim.max(1));
        (0..dim as u32)
            .filter_map(|i| self.space.read(o, ow_object::ids::PropAddr::element(p, i)).ok().cloned())
            .collect()
    }
    /// BL2_MMO fork: the body class (or its `WeaponActionParentClass`) and its first-person holds.
    fn hold_class(&mut self, body: ObjRef) -> Option<ObjRef> {
        let mut c = body;
        for _ in 0..4 {
            if !self.array(c, "FirstPersonWeaponHoldDefs").is_empty() {
                return Some(c);
            }
            c = self.object(c, "WeaponActionParentClass").and_then(|p| self.loaded(p))?;
        }
        None
    }
    /// BL2_MMO fork: the hold called `name` (see [`ViewDefs::hold`]).
    fn hold(&mut self, body: ObjRef, name: &str, ctx: &GateContext) -> Option<HoldDef> {
        let class = self.hold_class(body)?;
        let holds: Vec<ObjRef> = self
            .array(class, "FirstPersonWeaponHoldDefs")
            .iter()
            .filter_map(|v| match v {
                Value::Object(Some(o)) => Some(*o),
                _ => None,
            })
            .collect();
        let default = self.object(class, "DefaultFirstPersonWeaponHoldDef").and_then(|d| self.loaded(d));
        for h in holds {
            let Some(h) = self.loaded(h) else { continue };
            if self.name(h, "HoldName").as_deref() != Some(name) {
                continue;
            }
            let anim_sets = self
                .array(h, "AnimSetList")
                .iter()
                .filter_map(|v| match v {
                    Value::Object(Some(o)) => Some(self.path(*o)),
                    _ => None,
                })
                .collect();
            let fire = self.action_move(h, 1, ctx).or_else(|| default.and_then(|d| self.action_move(d, 1, ctx)));
            let reload = self.action_move(h, 3, ctx).or_else(|| default.and_then(|d| self.action_move(d, 3, ctx)));
            // Lane R5-MELEE-GRENADE hook: the melee and throw moves.
            let (mut melee, mut throw) = (None, None);
            match crate::melee::action_codes(self.defs) {
                Ok((m, t)) => {
                    melee = self.action_move(h, m, ctx).or_else(|| default.and_then(|d| self.action_move(d, m, ctx)));
                    throw = self.action_move(h, t, ctx).or_else(|| default.and_then(|d| self.action_move(d, t, ctx)));
                }
                Err(e) => self.notes.push(format!("the melee and throw action codes did not read: {e}")),
            }
            return Some(HoldDef { name: name.to_string(), path: self.path(h), anim_sets, fire, reload, melee, throw });
        }
        None
    }
    /// BL2_MMO fork: the first ungated special move of the hold's action `code` (1 fire, 3 reload, as the holds'
    /// entries read) in its postures.
    fn action_move(&mut self, hold: ObjRef, code: u8, ctx: &GateContext) -> Option<FireMove> {
        let postures = self.array(hold, "WeaponActions");
        for posture in &postures {
            let Some(Value::Array(actions)) = self.field(posture, "Actions") else { continue };
            for a in actions.iter() {
                let is_it = match self.field(a, "Action") {
                    Some(Value::Byte(b)) => b == code,
                    Some(Value::Int(i)) => i == i32::from(code),
                    _ => false,
                };
                if !is_it || !self.gate_value(a, ctx) {
                    continue;
                }
                let Some(Value::Array(anims)) = self.field(a, "Animations") else { continue };
                // The first entry whose `Expression` passes (or that has none), in order (`Reader::gate`); a hold with
                // none passing falls back to the default hold's.
                let anims: Vec<Value> = anims.to_vec();
                let passing: Vec<Value> = anims.into_iter().filter(|e| self.gate_value(e, ctx)).collect();
                for anim in &passing {
                    let Some(Value::Object(Some(m))) = self.field(anim, "SpecialMove") else { continue };
                    let Some(m) = self.loaded(m) else { continue };
                    let Some(clip) = self.name(m, "AnimName") else { continue };
                    return Some(FireMove {
                        path: self.path(m),
                        clip,
                        node: self.name(m, "AnimNodeName").unwrap_or_default(),
                        play_rate: Reader::f32_of(self.value(m, "PlayRate")).unwrap_or(1.0),
                        blend_in: Reader::f32_of(self.value(m, "BlendInTime")).unwrap_or(0.0),
                        blend_out: Reader::f32_of(self.value(m, "BlendOutTime")).unwrap_or(0.0),
                    });
                }
            }
        }
        None
    }
    /// BL2_MMO fork: whether the `Expression` field of struct value `v` passes (no expression passes).
    fn gate_value(&mut self, v: &Value, ctx: &GateContext) -> bool {
        match self.field(v, "Expression") {
            None | Some(Value::Object(None)) => true,
            Some(Value::Object(Some(e))) => self.gate(e, ctx, 0).unwrap_or(false),
            _ => false,
        }
    }
    /// BL2_MMO fork: a gate expression's truth, read from the packages: an `ExpressionTree` is its `RootChild`; a
    /// `CompoundExpressionEvaluator` joins `Expression1` and `Expression2` by `Operator`
    /// (`ECExpressionOperatorType`: 0 `CEOP_Or`, 1 `CEOP_And`, as the skill notes read the enum); an `AttributeExpressionEvaluator` compares `AttributeOperand1` with
    /// `AttributeOperand2` or `ConstantOperand2` by `ComparisonOperator` (ow-attr's enum). `None` when an attribute
    /// cannot be valued here (the entry then does not pass). UNVERIFIED in the running game.
    fn gate(&mut self, e: ObjRef, ctx: &GateContext, depth: usize) -> Option<bool> {
        if depth > 8 {
            return None;
        }
        let e = self.loaded(e)?;
        let class = self.space.heap.get(e).ok().map(|h| h.class)?;
        let cname = self.space.classes.get_layout(class).map(|l| l.path().as_str().to_string()).unwrap_or_default();
        if cname.ends_with("ExpressionTree") {
            let c = self.object(e, "RootChild")?;
            return self.gate(c, ctx, depth + 1);
        }
        if cname.ends_with("CompoundExpressionEvaluator") {
            let a = self.object(e, "Expression1").and_then(|o| self.gate(o, ctx, depth + 1));
            let b = self.object(e, "Expression2").and_then(|o| self.gate(o, ctx, depth + 1));
            let op = match self.value(e, "Operator") {
                Some(Value::Byte(b)) => b,
                _ => 0,
            };
            return match op {
                0 => Some(a.unwrap_or(false) || b.unwrap_or(false)),
                1 => Some(a? && b?),
                _ => None,
            };
        }
        if cname.ends_with("AttributeExpressionEvaluator") {
            let x = self.value(e, "Expression")?;
            let attr1 = match self.field(&x, "AttributeOperand1") {
                Some(Value::Object(Some(o))) => o,
                _ => return None,
            };
            let lhs = self.attribute_value(attr1, ctx)?;
            let constant = Reader::f32_of(self.field(&x, "ConstantOperand2")).unwrap_or(0.0);
            let usage = matches!(self.field(&x, "Operand2Usage"), Some(Value::Byte(1)));
            let rhs = match self.field(&x, "AttributeOperand2") {
                Some(Value::Object(Some(o))) => {
                    let v = self.attribute_value(o, ctx)?;
                    if usage { v * constant } else { v }
                }
                _ => constant,
            };
            let cmp = match self.field(&x, "ComparisonOperator") {
                Some(Value::Byte(b)) => ow_attr::api::Comparison::from_raw(i64::from(b))?,
                _ => return None,
            };
            use ow_attr::api::Comparison as C;
            return Some(match cmp {
                C::EqualTo => lhs == rhs,
                C::NotEqualTo => lhs != rhs,
                C::LessThan => lhs < rhs,
                C::LessThanOrEqual => lhs <= rhs,
                C::GreaterThan => lhs > rhs,
                C::GreaterThanOrEqual => lhs >= rhs,
            });
        }
        None
    }
    /// BL2_MMO fork: the value of attribute `a` for the held weapon, where it can be read here: a
    /// `ManufacturerAttributeValueResolver` gives its matching entry's `ValueIfMatched` base constant when an
    /// `AssociatedManufacturerName` is the manufacturer's object name (else 0, UNVERIFIED); the type's
    /// `AnimThresholdValues` give their base constants by attribute; `WeaponReloadSpeed` is the type's base
    /// `ReloadTime` (the parts' modifiers are not applied, UNVERIFIED). Anything else is `None`.
    fn attribute_value(&mut self, a: ObjRef, ctx: &GateContext) -> Option<f32> {
        let a = self.loaded(a)?;
        let path = self.path(a);
        for v in self.array(a, "ValueResolverChain") {
            let Value::Object(Some(r)) = v else { continue };
            let Some(r) = self.loaded(r) else { continue };
            let class = self.space.heap.get(r).ok().map(|h| h.class)?;
            let cname = self.space.classes.get_layout(class).map(|l| l.path().as_str().to_string()).unwrap_or_default();
            if cname.ends_with("ManufacturerAttributeValueResolver") {
                let m = ctx.manufacturer.as_deref()?;
                for entry in self.array(r, "Manufacturers") {
                    let name = self.field(&entry, "AssociatedManufacturerName").and_then(|v| self.name_text(&v));
                    if name.as_deref() == Some(m) {
                        return self
                            .field(&entry, "ValueIfMatched")
                            .and_then(|b| Reader::f32_of(self.field(&b, "BaseValueConstant")))
                            .or(Some(1.0));
                    }
                }
                return Some(0.0);
            }
        }
        let t = ctx.weapon_type?;
        for entry in self.array(t, "AnimThresholdValues") {
            if let Some(Value::Object(Some(o))) = self.field(&entry, "Attribute")
                && self.path(o) == path
            {
                return self.field(&entry, "BaseValue").and_then(|b| Reader::f32_of(self.field(&b, "BaseValueConstant")));
            }
        }
        if path.ends_with(".WeaponReloadSpeed") {
            return Reader::f32_of(self.value(t, "ReloadTime"));
        }
        None
    }
    fn as_text(&self, v: &Value) -> String {
        match v {
            Value::Float(f) => format!("{f}"),
            Value::Int(i) => format!("{i}"),
            Value::Byte(b) => format!("{b}"),
            Value::Name(_) => self.name_text(v).unwrap_or_else(|| "None".into()),
            Value::Struct(_) => {
                let x = self.vector(Some(v), [0.0; 3]);
                format!("({}, {}, {})", x[0], x[1], x[2])
            }
            other => format!("{other:?}"),
        }
    }

    /// The `Sockets` of mesh `mesh`, each socket object loaded and read.
    fn sockets(&mut self, mesh: ObjRef) -> Vec<SocketDef> {
        let mut out = Vec::new();
        for s in self.array(mesh, "Sockets") {
            let Value::Object(Some(s)) = s else { continue };
            let Some(s) = self.loaded(s) else { continue };
            let (Some(name), Some(bone)) = (self.name(s, "SocketName"), self.name(s, "BoneName")) else { continue };
            out.push(SocketDef {
                name,
                bone,
                location: self.vector(self.value(s, "RelativeLocation").as_ref(), [0.0; 3]),
                rotation: self.rotator(self.value(s, "RelativeRotation").as_ref()),
                scale: self.vector(self.value(s, "RelativeScale").as_ref(), [1.0; 3]),
            });
        }
        out
    }

    fn part(&mut self, slot: &str, path: &str) -> PartDef {
        let mut part = PartDef { slot: slot.into(), path: path.into(), ..PartDef::default() };
        let Some(o) = self.find(path) else { return part };
        part.material = self.object(o, "Material").map(|m| self.path(m));
        // Lane V1-WEAPMAT hook: the part's vector parameters, for the weapon material (`crate::weapon::material`).
        for v in self.array(o, "MaterialVectorParameterValues") {
            let name = self.field(&v, "ParameterName").and_then(|n| self.name_text(&n));
            let value = self.field(&v, "ParameterValue").map(|c| {
                ["R", "G", "B", "A"].map(|k| Self::f32_of(self.field(&c, k)).unwrap_or(0.0))
            });
            if let (Some(n), Some(c)) = (name, value) {
                part.vectors.push((n, c));
            }
        }
        part.gestalt_mode = match self.value(o, "bIsGestaltMode") {
            Some(Value::Bool(b)) => Some(b),
            _ => None,
        };
        part.fragments.extend(self.name(o, "GestaltModeSkeletalMeshName"));
        // A fixed array: every element (WEAPON_VISUALS.md section 2: the old helper kept only the last).
        for v in self.static_array(o, "AdditionalGestaltModeSkeletalMeshNames") {
            part.fragments.extend(self.name_text(&v));
        }
        part
    }
}

impl ViewDefs {
    /// Reads what `sources` names through `defs` and `space` (module notes). Never fails: what does not read is a note.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, sources: &ViewSources) -> ViewDefs {
        let mut r = Reader { defs, space, notes: Vec::new() };
        let mut out = ViewDefs::default();
        // The arms component.
        if let Some(body) = r.find(&sources.body_class) {
            match r.object(body, "FirstPersonHands").and_then(|c| r.loaded(c)) {
                Some(c) => {
                    out.hands.component = r.path(c);
                    out.hands.mesh = r.object(c, "SkeletalMesh").and_then(|m| r.loaded(m));
                    out.hands.mesh_path = out.hands.mesh.map(|m| r.path(m)).unwrap_or_default();
                    out.hands.materials = r
                        .array(c, "Materials")
                        .iter()
                        .map(|v| match v {
                            Value::Object(o) => *o,
                            _ => None,
                        })
                        .collect();
                    out.hands.translation = r.vector(r.value(c, "Translation").as_ref(), [0.0; 3]);
                    out.hands.rotation = r.rotator(r.value(c, "Rotation").as_ref());
                }
                None => r.notes.push(format!("{}: no FirstPersonHands component", sources.body_class)),
            }
        }
        // The balance: the type and the stand-in parts.
        let mut parts = sources.parts.clone();
        out.parts_from = if parts.is_empty() { "none".into() } else { "the weapon file".into() };
        let mut weapon_type = sources.weapon_type.clone();
        if let Some(b) = sources.balance.as_deref().and_then(|b| r.find(b)) {
            if weapon_type.is_none() {
                weapon_type = r.object(b, "InventoryDefinition").map(|t| r.path(t));
            }
            if parts.is_empty()
                && let Some(list) = r.object(b, "WeaponPartListCollection").and_then(|l| r.loaded(l))
            {
                for (slot, field) in STAND_IN_SLOTS {
                    let Some(data) = r.value(list, field) else { continue };
                    if !matches!(r.field(&data, "bEnabled"), Some(Value::Bool(true))) {
                        continue;
                    }
                    let first = match r.field(&data, "WeightedParts") {
                        Some(Value::Array(a)) => a.first().and_then(|e| match r.field(e, "Part") {
                            Some(Value::Object(Some(p))) => Some(r.path(p)),
                            _ => None,
                        }),
                        _ => None,
                    };
                    parts.extend(first.map(|p| (slot.to_string(), p)));
                }
                out.parts_from = format!("the first entry of each enabled slot of {} (a stand-in, not a roll)", r.path(b));
            }
        }
        out.weapon_type = weapon_type.clone();
        for (slot, path) in &parts {
            let p = r.part(slot, path);
            out.parts.push(p);
        }
        // The weapon type.
        if let Some(t) = weapon_type.as_deref().and_then(|t| r.find(t)) {
            out.view_offset = r.vector(r.value(t, "PlayerViewOffset").as_ref(), [0.0; 3]);
            out.mesh_fov = Reader::f32_of(r.value(t, "FirstPersonMeshFOV")).filter(|f| *f > 0.0 && *f < 180.0);
            out.attach_socket =
                r.value(t, "AttachmentData").and_then(|a| r.field(&a, "FirstPersonAttachmentSocket")).and_then(|v| r.name_text(&v));
            out.muzzle_socket = r.name(t, "MuzzleFlashSocket");
            out.hidden_bones.extend(r.name(t, "BoneToHideOnMesh"));
            out.hidden_bones.extend(r.name(t, "AdditionalBoneToHideOnMesh"));
            out.bob_damping = Reader::f32_of(r.value(t, "BobDamping")).filter(|d| d.is_finite());
            for f in SWAY_FIELDS {
                if let Some(v) = r.value(t, f) {
                    let text = r.as_text(&v);
                    out.sway.push((f.to_string(), text));
                }
            }
            if let Some(g) = r.object(t, "GestaltMesh").and_then(|g| r.loaded(g)) {
                out.gestalt = Some(r.path(g));
                out.gestalt_mesh = r.object(g, "GestaltSkeletalMesh").and_then(|m| r.loaded(m));
                out.gestalt_mesh_path = out.gestalt_mesh.map(|m| r.path(m)).unwrap_or_default();
                if let Some(info) = r.array(g, "GestaltInfos").first()
                    && let Some(Value::Array(list)) = r.field(info, "Parts")
                {
                    for p in list.iter() {
                        let Some(name) = r.field(p, "SkeletalMeshFragmentName").and_then(|v| r.name_text(&v)) else { continue };
                        let int = |k: &str| match r.field(p, k) {
                            Some(Value::Int(i)) => i,
                            _ => -1,
                        };
                        let (m, first, n) = (int("MaterialIndex"), int("FirstIndex"), int("NumPrimitives"));
                        if m < 0 || first < 0 || n < 0 {
                            r.notes.push(format!("fragment {name}: a negative or unread range"));
                            continue;
                        }
                        out.fragments.push(FragmentDef { name, material: m as usize, first_index: first as u32, triangles: n as u32 });
                    }
                }
                for m in r.array(g, "GestaltSocketMappings") {
                    let text = |k: &str| r.field(&m, k).and_then(|v| r.name_text(&v));
                    if let (Some(f), Some(o), Some(g)) =
                        (text("SkeletalMeshFragmentName"), text("OriginalSocketName"), text("MangledSocketName"))
                    {
                        out.socket_map.push((f, o, g));
                    }
                }
            } else if let Some(m) = r.object(t, "NonCompositeSkeletalMesh").and_then(|m| r.loaded(m)) {
                // BL2_MMO fork (decision 2026-12-12-10): an item definition (a class mod) whose mesh is one skeletal
                // mesh, drawn whole.
                out.gestalt_mesh = Some(m);
                out.gestalt_mesh_path = r.path(m);
                out.whole_mesh = true;
            } else {
                r.notes.push("the weapon type names no GestaltMesh (a non-gestalt weapon is not drawn)".into());
            }
        } else {
            r.notes.push("no weapon type: the arms are drawn without a gun".into());
        }
        // BL2_MMO fork: the weapon hold, its arms sets and fire move, and the type's recoil scale (fields' notes).
        if let Some(t) = out.weapon_type.clone().as_deref().and_then(|t| r.find(t)) {
            let points = r.value(t, "RecoilAnimScaleCurve").and_then(|c| r.field(&c, "Points"));
            if let Some(Value::Array(points)) = points {
                for p in points.iter() {
                    if let (Some(i), Some(o)) = (Reader::f32_of(r.field(p, "InVal")), Reader::f32_of(r.field(p, "OutVal"))) {
                        out.recoil_curve.push((i, o));
                    }
                }
            }
            out.zoomed_recoil_scale = Reader::f32_of(r.value(t, "ZoomedRecoilAnimScale"));
            out.gun_anim_set = r.object(t, "WeaponAnimSet").map(|o| r.path(o));
            let first_ungated = |r: &Reader, name: &str| {
                r.array(t, name).iter().find_map(|e| {
                    let gated = !matches!(r.field(e, "Expression"), None | Some(Value::Object(None)));
                    if gated { None } else { r.field(e, "AnimationName").and_then(|v| r.name_text(&v)) }
                })
            };
            out.gun_idle = first_ungated(&r, "WeaponIdleAnimations");
            out.gun_fire = first_ungated(&r, "WeaponFireAnimations");
            out.gun_reload = first_ungated(&r, "WeaponReloadAnimations");
            out.arms_slot = r.name(t, "AnimNodeSlotName");
            let manufacturer = sources
                .manufacturer
                .clone()
                .or_else(|| {
                    let b = r.find(sources.balance.as_deref()?)?;
                    r.array(b, "Manufacturers").first().and_then(|m| match r.field(m, "Manufacturer") {
                        Some(Value::Object(Some(o))) => Some(r.path(o)),
                        _ => None,
                    })
                })
                .map(|p| p.rsplit('.').next().unwrap_or(&p).to_string());
            out.manufacturer = manufacturer.clone();
            let ctx = GateContext { manufacturer, weapon_type: Some(t) };
            if let (Some(hold_name), Some(body)) = (r.name(t, "BodyWeaponHoldName"), r.find(&sources.body_class)) {
                out.hold = r.hold(body, &hold_name, &ctx);
                if out.hold.is_none() {
                    r.notes.push(format!("no first-person weapon hold named {hold_name}"));
                }
            }
        }
        out.notes = r.notes;
        out
    }
}

// --------------------------------------------------------------------------------------------- pure rules (tests)

/// BL2_MMO fork (decision 2026-12-14-07): the sockets of skeletal mesh `mesh`.
pub fn mesh_sockets(defs: &mut DefStore, space: &mut ObjectSpace, mesh: ObjRef) -> Vec<SocketDef> {
    Reader { defs, space, notes: Vec::new() }.sockets(mesh)
}

/// BL2_MMO fork (decision 2026-12-14-07): a weapon drawn on a body, as `PlayerStandIn.InitWeaponMesh` does: the
/// gestalt mesh with the material part's override, the fragments its parts draw (every section for a whole mesh),
/// and where it goes: the weapon type's `AttachmentData.ThirdPersonAttachmentSocket` on the body's mesh, scaled by
/// its `ThirdPersonMeshScale`. `WillowWeapon.BuildCompositeMesh` and `BuildWeaponMaterial` are native and not read:
/// the composite is taken as the first-person view's fragments (UNVERIFIED), and the paint as the parts' material
/// drawn by the pawn shader.
pub struct ThirdPerson {
    pub mesh: ObjRef,
    pub mesh_path: String,
    pub overrides: Vec<Option<ObjRef>>,
    pub sections: Option<Vec<(usize, u32, u32)>>,
    pub socket: Option<String>,
    pub scale: f32,
    pub notes: Vec<String>,
}

impl ViewDefs {
    /// The third-person weapon of these definitions ([`ThirdPerson`]).
    pub fn third_person(&self, defs: &mut DefStore, space: &mut ObjectSpace) -> Result<ThirdPerson, String> {
        let mesh = self.gestalt_mesh.ok_or_else(|| format!("no gun mesh ({})", self.notes.join("; ")))?;
        let mut r = Reader { defs, space, notes: Vec::new() };
        let overrides = vec![self.parts.iter().find_map(|p| p.material.clone()).and_then(|m| r.find(&m))];
        let sections = (!self.whole_mesh).then(|| {
            let (frags, _) = drawn_fragments(&self.parts, &self.fragments);
            frags.iter().map(|f| (f.material, f.first_index, f.triangles.saturating_mul(3))).collect()
        });
        let ty = self.weapon_type.as_deref().and_then(|t| r.find(t));
        let socket = ty.and_then(|t| r.value(t, "AttachmentData")).and_then(|a| r.field(&a, "ThirdPersonAttachmentSocket")).and_then(|n| r.name_text(&n));
        let scale = ty.and_then(|t| Reader::f32_of(r.value(t, "ThirdPersonMeshScale"))).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
        Ok(ThirdPerson { mesh, mesh_path: self.gestalt_mesh_path.clone(), overrides, sections, socket, scale, notes: r.notes })
    }
}

/// The fragments the parts draw, in the parts' order, and the names the table does not hold (module notes: a part
/// named `*_None` draws nothing).
pub fn drawn_fragments<'a>(parts: &[PartDef], table: &'a [FragmentDef]) -> (Vec<&'a FragmentDef>, Vec<String>) {
    let (mut drawn, mut missing) = (Vec::new(), Vec::new());
    for p in parts {
        // BL2_MMO fork (decision 2026-12-12-09): a part draws its fragments when its `bIsGestaltMode` is set, whatever
        // its name (a shield's `Accessory0_None` sets it and names the Tediore body; `Body1_Tediore` clears it). On the
        // guns read, the `*_None` parts clear it and the drawn parts set it, so both rules agree there. The name rule
        // stays for a part whose flag does not read. UNVERIFIED (the compositing native is not read).
        let draws = p.gestalt_mode.unwrap_or(!p.path.ends_with("_None"));
        if !draws {
            continue;
        }
        for name in &p.fragments {
            match table.iter().find(|f| &f.name == name) {
                Some(f) if !drawn.iter().any(|d: &&FragmentDef| d.name == f.name) => drawn.push(f),
                Some(_) => {}
                None => missing.push(name.clone()),
            }
        }
    }
    (drawn, missing)
}

/// The mangled socket a drawn fragment maps `original` to: the first drawn fragment (in draw order) with a mapping,
/// and how many drawn fragments map it.
pub fn mapped_socket(drawn: &[&FragmentDef], map: &[(String, String, String)], original: &str) -> (Option<String>, usize) {
    let hits: Vec<&String> = drawn
        .iter()
        .filter_map(|f| map.iter().find(|(frag, o, _)| *frag == f.name && o == original).map(|(_, _, m)| m))
        .collect();
    (hits.first().map(|m| (*m).clone()), hits.len())
}

/// BL2_MMO fork: the additive clip laid over the hands after a shot (the pistol set's own; module notes, UNVERIFIED).
pub const RECOIL_CLIP: &str = "ADD_Fire_Recoil";

/// BL2_MMO fork: the weapon type's `RecoilAnimScaleCurve` at `x`, linear between points and held past the ends (its
/// points' `InterpMode` 0, linear, as read); 1 with no curve. What the game feeds in as `x` is not read: the host uses
/// 0, the first shot's value (UNVERIFIED).
pub fn recoil_scale(curve: &[(f32, f32)], x: f32) -> f32 {
    match curve {
        [] => 1.0,
        [only] => only.1,
        _ => {
            if x <= curve[0].0 {
                return curve[0].1;
            }
            for w in curve.windows(2) {
                let ((x0, y0), (x1, y1)) = (w[0], w[1]);
                if x <= x1 {
                    let t = if x1 > x0 { (x - x0) / (x1 - x0) } else { 1.0 };
                    return y0 + (y1 - y0) * t;
                }
            }
            curve[curve.len() - 1].1
        }
    }
}

/// BL2_MMO fork: an eye speed above this (uu per second) is a teleport or travel, not walking, and moves nothing.
pub const MAX_STAND_IN_SPEED: f64 = 3000.0;

/// The arms' `Camera` bone position in the idle clip, mesh space, uu: read live in an earlier session
/// (WEAPON_VISUALS.md section 10), the offset the retired host added to `PlayerViewOffset` (module notes).
pub const IDLE_CAMERA_OFFSET: [f32; 3] = [9.42, -2.15, -0.36];

/// The arms mesh's world placement, turned with the view: its origin where the pose's `Camera` bone (`camera`, mesh
/// space) lands at the eye plus `offset + IDLE_CAMERA_OFFSET` along the view's forward, right and up axes. In the idle
/// pose (`camera` = [`IDLE_CAMERA_OFFSET`]) the origin is the eye plus `offset`, the live rule (module notes).
pub fn arms_placement(eye: [f32; 3], rotation: Rotator, offset: [f32; 3], camera: [f32; 3]) -> Option<Affine> {
    let axes = rotator_axes(rotation);
    let o: [f64; 3] = [0, 1, 2].map(|k| f64::from(offset[k]) + f64::from(IDLE_CAMERA_OFFSET[k]) - f64::from(camera[k]));
    let origin: [f32; 3] = [0, 1, 2].map(|i| (f64::from(eye[i]) + (0..3).map(|k| axes[k][i] * o[k]).sum::<f64>()) as f32);
    Placement::new(origin, rotation, 1.0, [1.0; 3]).affine()
}


/// A socket's world transform: its relative transform, then its bone's model pose, then the mesh's placement.
pub fn socket_world(socket: &SocketDef, bone_model: &Affine, placement: &Affine) -> Option<Affine> {
    let a = socket.affine()?.then(bone_model).then(placement);
    a.is_finite().then_some(a)
}

/// The vertical angle of a horizontal field of view `h_deg` at `aspect` (width over height), degrees.
pub fn vertical_fov(h_deg: f32, aspect: f32) -> Option<f32> {
    let h = f64::from(h_deg).to_radians();
    let v = 2.0 * ow_core::num::atan_f64(ow_core::num::tan_f64(h / 2.0) / f64::from(aspect));
    let v = v.to_degrees() as f32;
    (v.is_finite() && v > 0.0 && v < 180.0).then_some(v)
}

/// `p` (world, seen through the foreground projection of vertical angle `fg_vfov`) moved at its own view depth to
/// where the world projection of vertical angle `world_vfov` shows it on screen (the same aspect for both).
pub fn screen_matched(p: [f32; 3], eye: [f32; 3], rotation: Rotator, world_vfov: f32, fg_vfov: f32) -> [f32; 3] {
    let [f, r, u] = rotator_axes(rotation);
    let d: [f64; 3] = [0, 1, 2].map(|i| f64::from(p[i]) - f64::from(eye[i]));
    let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let tan = |deg: f32| ow_core::num::tan_f64(f64::from(deg).to_radians() / 2.0);
    let k = tan(world_vfov) / tan(fg_vfov);
    let (x, y, z) = (dot(f), dot(r) * k, dot(u) * k);
    [0, 1, 2].map(|i| (f64::from(eye[i]) + f[i] * x + r[i] * y + u[i] * z) as f32)
}

/// Collapses each bone of `hidden` and its descendants to zero scale about its own position (UE3's `HideBone`,
/// public, UNVERIFIED for BL2). `parents` gives each bone's parent; `model` is the model pose.
pub fn hide_bones(model: &mut [Affine], parents: &[Option<usize>], hidden: &[usize]) {
    let hidden_or_below = |mut b: usize| loop {
        if hidden.contains(&b) {
            return Some(b);
        }
        match parents.get(b).copied().flatten() {
            Some(p) => b = p,
            None => return None,
        }
    };
    let anchors: Vec<Option<[f64; 3]>> =
        (0..model.len()).map(|b| hidden_or_below(b).and_then(|h| model.get(h).map(|m| m.translation))).collect();
    for (m, anchor) in model.iter_mut().zip(anchors) {
        if let Some(t) = anchor {
            *m = Affine { rows: [[0.0; 3]; 3], translation: t };
        }
    }
}

// ----------------------------------------------------------------------------------------------------- loading

/// A skinned piece of the view model, before upload.
pub struct Piece {
    pub label: &'static str,
    pub mesh: SkeletalMesh,
    pub normals: Vec<[f32; 3]>,
    pub sections: Vec<SectionChoice>,
    pub sockets: Vec<SocketDef>,
    /// Lane V1-CHARMAT hook: each vertex's packed tangent (`crate::anim::materials::tangents_of`; empty: none) and
    /// the fit's check.
    pub tangents: Vec<[f32; 4]>,
    pub tangent_check: crate::anim::materials::TangentCheck,
    /// Lane V1-CHARMAT hook: each section's material path (for the census).
    pub section_materials: Vec<Option<String>>,
}

/// The muzzle's pose for the combat effects: the screen-matched point and the socket's own X axis there (world),
/// and the true (foreground) world point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MuzzlePose {
    pub at: [f32; 3],
    pub axis: [f32; 3],
    pub true_at: [f32; 3],
}

/// One frame's placements.
#[derive(Debug, Clone, Copy)]
pub struct ViewFrame {
    pub arms: Affine,
    pub gun: Option<Affine>,
    pub muzzle: Option<MuzzlePose>,
    pub view_proj: Mat4,
    pub vertical_fov: f32,
}

/// The view model: the arms, the gun, their looks and GPU meshes, and the pose clock.
pub struct ViewModel {
    pub defs: ViewDefs,
    pub arms: Arms,
    pub arms_piece: Piece,
    pub gun: Option<Piece>,
    gun_skeleton: Option<Skeleton>,
    /// BL2_MMO fork: the gun mesh's clips (`ViewDefs::gun_anim_set`), and when the last reload started.
    gun_clips: Option<crate::anim::tree::ClipLibrary>,
    reload_at: Option<Duration>,
    reload_seconds: Option<f64>, // Lane R3-AMMO: the reload's duration (`ArmsCues::reload_seconds`)
    gun_hidden: Vec<usize>,
    /// BL2_MMO fork (diagnosis): the right hand's bones at the last frame, for the census.
    diag_bones: Vec<String>,
    /// BL2_MMO fork: the eye and the clock at the last posed frame (the hands tree's speed and direction come from
    /// how far the eye moved: a host stand-in for the pawn's velocity), and when the last shot fired on the clock
    /// (the recoil's start).
    last_eye: Option<([f32; 3], Duration)>,
    shot_at: Option<Duration>,
    /// BL2_MMO fork: a capture's forced hands inputs (speed uu/s, direction radians) in place of the eye's motion.
    pub forced_inputs: Option<(f32, f32)>,
    /// BL2_MMO fork: the hands tree's posture (0 standing, 1 crouched, 2 sprinting: `AnimNodeBlendByPosture`'s
    /// children) and whether the player is in the air (`WillowAnimNode_Falling` idle), set by play.
    pub posture: usize,
    pub airborne: bool,
    /// The reload count of the last cues seen.
    reloads_seen: u64,
    /// Lane R5-PHASELOCK hook: the action skill casts already played.
    casts_seen: u64,
    /// Lane R5-MELEE-GRENADE hook: the melees and throws of the last cues seen.
    melees_seen: u64,
    throws_seen: u64,
    /// BL2_MMO fork: shots that started a recoil, and frames posed with a speed above zero, for the census.
    recoils: usize,
    moving_frames: usize,
    /// The drawn fragments' names and the mangled muzzle socket, for the census.
    pub drawn: Vec<String>,
    pub missing_fragments: Vec<String>,
    pub muzzle_mapped: (Option<String>, usize),
    textures: TextureCache,
    gpu: Option<(SkinnedMesh, Option<SkinnedMesh>)>,
    depth: Option<(wgpu::TextureView, u32, u32)>,
    palette: Vec<Mat4>,
    gun_palette: Vec<Mat4>,
    pose: Option<Pose>,
    view: Option<crate::sim::ViewPose>,
    sim_time: Duration,
    drawn_at: Duration,
    carry: f64,
    /// Frames drawn, and frames whose muzzle was found.
    pub frames: usize,
    pub muzzle_frames: usize,
    pub last: Option<ViewFrame>,
    /// At the last frame, in the view's axes (forward, right, up) from the eye: the arms' Camera bone, the gun's
    /// origin and the true muzzle (evidence for the census).
    pub view_points: [Option<[f32; 3]>; 3],
    /// [`FOV_OVERRIDE`]'s value when set and valid.
    pub fov_override: Option<f32>,
    /// Lane V1-CHARMAT hook: the character material census of the arms and the gun (`crate::anim::materials`).
    pub charmat: Vec<String>,
    /// Lane V1-WEAPMAT hook: the gun's weapon material (`crate::weapon::material`) and its GPU look.
    pub gun_paint: Option<crate::weapon::material::GunPaint>,
    gun_look: Option<crate::weapon::material::GunLook>,
}

/// The section list of `mesh`'s own sections with `materials` (paths).
fn mesh_sections(mesh: &SkeletalMesh, materials: &[Option<String>]) -> Vec<(Option<String>, u32, u32)> {
    mesh.sections
        .iter()
        .map(|s| {
            let first = u32::try_from(s.first_index).unwrap_or(u32::MAX);
            let count = u32::try_from(s.triangle_count.saturating_mul(3)).unwrap_or(0);
            (materials.get(s.material).cloned().flatten(), first, count)
        })
        .collect()
}

impl ViewModel {
    /// Loads the meshes, clips and looks `defs` names through `defs_store` and `space`, reading the materials into
    /// `scene` (an empty scene of the caller's: its library is read here) and decoding their textures. `roots` are
    /// export folders whose `.psa` override the package clips (may be empty).
    pub fn load(
        defs_store: &mut DefStore,
        space: &mut ObjectSpace,
        scene: &mut Scene,
        defs: ViewDefs,
        roots: &[PathBuf],
    ) -> Result<ViewModel, String> {
        Self::load_with(defs_store, space, scene, defs, roots, false)
    }

    /// BL2_MMO fork (decision 2026-12-11-18): [`Self::load`] for a still picture of the gun alone (an inventory
    /// thumbnail): no animation sets are read for the arms or the gun, which is most of a view model's load. The
    /// model is only for `encode_gun_alone`; it is not posed or played.
    pub fn load_gun_only(defs_store: &mut DefStore, space: &mut ObjectSpace, scene: &mut Scene, defs: ViewDefs) -> Result<ViewModel, String> {
        Self::load_with(defs_store, space, scene, defs, &[], true)
    }

    fn load_with(
        defs_store: &mut DefStore,
        space: &mut ObjectSpace,
        scene: &mut Scene,
        defs: ViewDefs,
        roots: &[PathBuf],
        gun_only: bool,
    ) -> Result<ViewModel, String> {
        use crate::anim::pawns::mesh::read_package_mesh;
        let hands = defs.hands.mesh.ok_or("the arms component names no mesh")?;
        let arms_read = read_package_mesh(defs_store, space, hands, &defs.hands.materials)
            .map_err(|e| format!("the arms mesh {}: {e}", defs.hands.mesh_path))?;
        let (clips, census) = if gun_only {
            (crate::anim::tree::ClipLibrary::new(), Default::default())
        } else {
            crate::anim::package_clips::package_library(
            defs_store,
            space,
            &arms_read.mesh,
            // BL2_MMO fork: the weapon hold's `AnimSetList` in place of the pistol's set (fields' notes on `hold`).
            &{
                let base = crate::anim::tree::report::HANDS_SETS;
                let mut sets: Vec<&str> = base[..base.len() - 1].to_vec();
                match defs.hold.as_ref().filter(|h| !h.anim_sets.is_empty()) {
                    Some(h) => sets.extend(h.anim_sets.iter().map(String::as_str)),
                    None => sets.push(base[base.len() - 1]),
                }
                sets
            },
            roots,
        )?
        };
        let mut notes = Vec::new();
        notes.push(format!("arms clips: {}", census.line()));
        let arms_sockets = {
            let mut r = Reader { defs: defs_store, space, notes: Vec::new() };
            let s = r.sockets(hands);
            notes.extend(r.notes);
            s
        };
        let arms_packed = arms_read.packed.clone(); // Lane V1-CHARMAT hook
        let arms_materials: Vec<Option<String>> =
            arms_read.materials.iter().map(|m| m.and_then(|o| scene.add_material(defs_store, space, o).ok())).collect();
        let arms = crate::anim::arms::from_parts(defs_store, space, arms_read.mesh.clone(), clips)?;
        // The gun.
        let mut gun = None;
        let (mut drawn, mut missing, mut muzzle_mapped, mut gun_skeleton, mut gun_hidden) =
            (Vec::new(), Vec::new(), (None, 0), None, Vec::new());
        let mut gun_clips: Option<crate::anim::tree::ClipLibrary> = None;
        // Lane V1-WEAPMAT hook: the drawn fragments' material slots and the weapon material's parent.
        let (mut fragment_slots, mut paint_parent): (Vec<usize>, Option<String>) = (Vec::new(), None);
        if let Some(mesh_ref) = defs.gestalt_mesh {
            let material_part = defs.parts.iter().find_map(|p| p.material.clone());
            let material_override = material_part
                .as_deref()
                .and_then(|m| ObjectPath::parse(m).ok())
                .and_then(|p| defs_store.find(space, &p).ok().flatten());
            match read_package_mesh(defs_store, space, mesh_ref, &[material_override]) {
                Ok(read) => {
                    // BL2_MMO fork (decision 2026-12-12-10): a whole mesh draws every section as a fragment.
                    let whole: Vec<FragmentDef> = if defs.whole_mesh {
                        read.mesh
                            .sections
                            .iter()
                            .enumerate()
                            .map(|(i, sec)| FragmentDef {
                                name: format!("section {i}"),
                                material: sec.material,
                                first_index: sec.first_index as u32,
                                triangles: sec.triangle_count as u32,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let (frags, miss) = if defs.whole_mesh { (whole.iter().collect(), Vec::new()) } else { drawn_fragments(&defs.parts, &defs.fragments) };
                    missing = miss;
                    drawn = frags.iter().map(|f| f.name.clone()).collect();
                    if let Some(name) = &defs.muzzle_socket {
                        muzzle_mapped = mapped_socket(&frags, &defs.socket_map, name);
                    }
                    let materials: Vec<Option<String>> =
                        read.materials.iter().map(|m| m.and_then(|o| scene.add_material(defs_store, space, o).ok())).collect();
                    fragment_slots = frags.iter().map(|f| f.material).collect(); // Lane V1-WEAPMAT hook
                    paint_parent = materials.first().cloned().flatten(); // Lane V1-WEAPMAT hook: slot 0's
                    let sections: Vec<(Option<String>, u32, u32)> = frags
                        .iter()
                        .map(|f| (materials.get(f.material).cloned().flatten(), f.first_index, f.triangles.saturating_mul(3)))
                        .collect();
                    let sockets = {
                        let mut r = Reader { defs: defs_store, space, notes: Vec::new() };
                        let s = r.sockets(mesh_ref);
                        notes.extend(r.notes);
                        s
                    };
                    if std::env::var_os("OW_GESTALT_TRACE").is_some() {
                        for (i, b) in read.mesh.bones.iter().enumerate() {
                            eprintln!("gestalt bone {i} {} parent {:?} bind {:?}", b.name, b.parent, b.bind);
                        }
                        eprintln!("gestalt sockets {sockets:?}");
                        eprintln!("gestalt drawn {drawn:?}");
                        eprintln!(
                            "gestalt materials {:?} unresolved {:?}",
                            read.materials.iter().map(|m| m.map(|o| ow_attr::eval::object_path(space, o))).collect::<Vec<_>>(),
                            read.unresolved
                        );
                    }
                    let skeleton = Skeleton::new(&read.mesh).map_err(|e| e.to_string())?;
                    gun_hidden = defs.hidden_bones.iter().filter_map(|b| read.mesh.bone_index(b)).collect();
                    let normals = bind_normals(&read.mesh);
                    let (tangents, tangent_check) = crate::anim::materials::tangents_of(&read.packed, &normals); // Lane V1-CHARMAT hook
                    gun_skeleton = Some(skeleton);
                    // BL2_MMO fork: the gun mesh's own clips (`ViewDefs::gun_anim_set`).
                    if let Some(set) = defs.gun_anim_set.as_deref().filter(|_| !gun_only) {
                        match crate::anim::package_clips::package_library(defs_store, space, &read.mesh, &[set], roots) {
                            Ok((lib, census)) => {
                                notes.push(format!("gun clips ({set}): {}", census.line()));
                                gun_clips = Some(lib);
                            }
                            Err(e) => notes.push(format!("gun clips ({set}): {e}")),
                        }
                    }
                    // Sections are chosen below with the arms', once the library is read.
                    gun = Some((Piece { label: "gun", mesh: read.mesh, normals, sections: Vec::new(), sockets, tangents, tangent_check, section_materials: Vec::new() }, sections));
                    notes.extend(read.unresolved.into_iter().map(|u| format!("gun {u}")));
                }
                Err(e) => notes.push(format!("the gun mesh {}: {e}", defs.gestalt_mesh_path)),
            }
        }
        let library = crate::material::MaterialLibrary::read(defs_store, space, scene);
        // Lane V1-WEAPMAT hook: the weapon material's chain, parameters and part parameters.
        let paint_def = paint_parent.as_deref().map(|m| {
            let parts: Vec<(String, String, Vec<(String, [f32; 4])>)> =
                defs.parts.iter().map(|p| (p.slot.clone(), p.path.clone(), p.vectors.clone())).collect();
            crate::weapon::material::PaintDef::read(defs_store, space, scene, &library, m, &parts)
        });
        let mut textures = TextureCache::default();
        let flat = crate::anim::gpu::SKIN_COLOR;
        let defs_ref: &DefStore = defs_store;
        let scene: &Scene = scene;
        let mut decode = |p: &str| crate::material::decode_texture(defs_ref, scene, &library, p);
        let arms_list = mesh_sections(&arms.mesh, &arms_materials);
        let arms_sections = look::choose(&arms_list, scene, &library, flat, &mut textures, &mut decode);
        // BL2_MMO fork (decision 2026-12-12-11): a drawn part's `p_EmissiveColor` (a relic body's) tints the gun
        // piece's untextured sections. Mat_ItemArtifact names no texture and leaves its colour to two vector parameters
        // set from the parts; a flat tint of that colour approximates its emissive look (UNVERIFIED shading).
        let emissive = defs.parts.iter().find_map(|p| {
            p.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case("p_EmissiveColor")).map(|(_, c)| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)])
        });
        let gun = gun.map(|(mut piece, list)| {
            piece.sections = look::choose(&list, scene, &library, [0.5; 3], &mut textures, &mut decode);
            if let Some(c) = emissive {
                for sec in piece.sections.iter_mut().filter(|s| s.texture.is_none()) {
                    sec.tint = c;
                }
            }
            piece.section_materials = list.iter().map(|(m, _, _)| m.clone()).collect(); // Lane V1-CHARMAT hook
            piece
        });
        // Lane V1-WEAPMAT hook: the paint's textures and uniform.
        let gun_paint = match (paint_def, &gun) {
            (Some(def), Some(piece)) => Some(crate::weapon::material::GunPaint::build(
                def,
                &fragment_slots,
                &drawn,
                scene,
                &library,
                defs.weapon_type.as_deref().unwrap_or(""),
                piece.mesh.uv1.clone(),
                &mut textures,
                &mut decode,
            )),
            _ => None,
        };
        let mut defs = defs;
        defs.notes.extend(notes);
        // Lane V1-CHARMAT hook: the character material census of the arms and the gun.
        let charmat = {
            let mut entries: Vec<crate::anim::materials::CensusSection<'_>> = Vec::new();
            let arms_paths: Vec<Option<String>> = arms_list.iter().map(|(m, _, _)| m.clone()).collect();
            for (m, c) in arms_paths.iter().zip(&arms_sections) {
                entries.push(crate::anim::materials::CensusSection { owner: "arms", material: m.as_deref(), look: c });
            }
            if let Some(g) = &gun {
                for (m, c) in g.section_materials.iter().zip(&g.sections) {
                    entries.push(crate::anim::materials::CensusSection { owner: "gun", material: m.as_deref(), look: c });
                }
            }
            crate::anim::materials::census_lines(&entries, &library)
        };
        // Lane V1-CHARMAT hook: the arms' packed tangents, when the arms keep the package mesh's vertex order (counts
        // equal); else none.
        let (arms_tangents, arms_check) = if arms_packed.len() == arms.mesh.vertices.len() {
            crate::anim::materials::tangents_of(&arms_packed, &arms.normals)
        } else {
            (Vec::new(), Default::default())
        };
        let arms_piece = Piece {
            tangents: arms_tangents,
            tangent_check: arms_check,
            section_materials: arms_list.iter().map(|(m, _, _)| m.clone()).collect(), // Lane V1-CHARMAT hook
            label: "arms",
            mesh: arms.mesh.clone(),
            normals: arms.normals.clone(),
            sections: arms_sections,
            sockets: arms_sockets,
        };
        Ok(ViewModel {
            defs,
            arms,
            arms_piece,
            gun,
            gun_skeleton,
            gun_clips,
            reload_at: None,
            reload_seconds: None, // Lane R3-AMMO
            gun_hidden,
            diag_bones: Vec::new(),
            last_eye: None,
            shot_at: None,
            forced_inputs: None,
            posture: 0,
            airborne: false,
            reloads_seen: 0,
            casts_seen: 0, // Lane R5-PHASELOCK
            melees_seen: 0, // Lane R5-MELEE-GRENADE hook
            throws_seen: 0,
            recoils: 0,
            moving_frames: 0,
            drawn,
            missing_fragments: missing,
            muzzle_mapped,
            textures,
            gpu: None,
            depth: None,
            palette: Vec::new(),
            gun_palette: Vec::new(),
            pose: None,
            view: None,
            sim_time: Duration::ZERO,
            drawn_at: Duration::ZERO,
            carry: 0.0,
            frames: 0,
            muzzle_frames: 0,
            last: None,
            view_points: [None; 3],
            charmat, // Lane V1-CHARMAT hook
            fov_override: std::env::var(FOV_OVERRIDE).ok().and_then(|v| v.parse::<f32>().ok()).filter(|f| *f > 0.0 && *f < 179.0),
            gun_paint, // Lane V1-WEAPMAT hook
            gun_look: None,
        })
    }

    /// Uploads the textures and both meshes for drawing into `format` targets (the scene's HDR format).
    pub fn attach(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<(), String> {
        let max = device.limits().max_texture_dimension_2d;
        let views: Vec<Option<wgpu::TextureView>> = self
            .textures
            .decoded
            .iter()
            .enumerate()
            .map(|(index, t)| {
                let chain = crate::render::mip_chain(t, max);
                if chain.is_empty() {
                    return None;
                }
                let levels: Vec<(u32, u32, &[u8])> =
                    chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                // Lane V1-CHARMAT hook: normal maps upload linear.
                let srgb = crate::colour::space_of(t).is_srgb() && !self.textures.force_linear.contains(&index);
                Some(crate::render::upload_rgba(device, queue, &levels, srgb).create_view(&Default::default()))
            })
            .collect();
        // Lane V1-WEAPMAT hook: sections the gun's paint draws are left out of the generic look.
        let painted: Vec<usize> = self.gun_paint.as_ref().filter(|p| p.drawn()).map(|p| p.sections.clone()).unwrap_or_default();
        let upload = |piece: &Piece, flat: [f32; 3], skip: &[usize]| -> Result<SkinnedMesh, String> {
            let mut gpu = SkinnedMesh::new(device, format, &piece.mesh, &piece.normals)?;
            if !piece.tangents.is_empty() {
                gpu.set_tangents(queue, &piece.tangents)?; // Lane V1-CHARMAT hook
            }
            gpu.set_color([1.0; 3]);
            let looks: Vec<SectionLook<'_>> = piece
                .sections
                .iter()
                .enumerate()
                .filter(|(i, _)| !skip.contains(i))
                .map(|(_, c)| c)
                .filter(|c| c.outcome != Outcome::Blended && c.index_count > 0)
                .map(|c| SectionLook {
                    first_index: c.first_index,
                    index_count: c.index_count,
                    texture: c.texture.and_then(|i| views.get(i)).and_then(Option::as_ref),
                    tint: match c.texture {
                        Some(i) if !views.get(i).is_some_and(Option::is_some) => flat,
                        _ => c.tint,
                    },
                    clip: c.clip,
                    specular: c.specular,
                    specular_texture: c.specular_texture.and_then(|i| views.get(i)).and_then(Option::as_ref),
                    unlit: c.unlit, // decision 2026-12-13-03
                    character: Some(crate::anim::materials::char_look(&c.character, &views)), // Lane V1-CHARMAT hook
                })
                .collect();
            if looks.is_empty() && !skip.is_empty() {
                gpu.set_sections(device, &[])?; // Lane V1-WEAPMAT hook: every section painted
            } else if looks.is_empty() {
                gpu.set_color(flat);
            } else {
                gpu.set_sections(device, &looks)?;
            }
            Ok(gpu)
        };
        let arms = upload(&self.arms_piece, crate::anim::gpu::SKIN_COLOR, &[])?;
        let gun = match &self.gun {
            Some(g) => Some(upload(g, [0.5; 3], &painted)?),
            None => None,
        };
        // Lane V1-WEAPMAT hook: the gun's paint pipeline over the painted sections.
        if let (Some(paint), Some(g), Some(gpu)) = (&self.gun_paint, &self.gun, &gun)
            && paint.drawn()
        {
            let tex = |i: usize| paint.textures[i].and_then(|k| views.get(k)).and_then(Option::as_ref);
            let ranges = paint
                .sections
                .iter()
                .filter_map(|&i| g.sections.get(i))
                .filter(|c| c.index_count > 0)
                .map(|c| (c.first_index, c.index_count))
                .collect();
            self.gun_look = Some(crate::weapon::material::GunLook::new(
                device,
                queue,
                format,
                gpu,
                g.mesh.vertices.len(),
                paint,
                [tex(0), tex(1), tex(2), tex(3), tex(4), tex(5)],
                ranges,
            )?);
        }
        self.gpu = Some((arms, gun));
        self.textures.decoded.clear();
        Ok(())
    }

    /// The pose clock back to 0 (a capture view starts there).
    pub fn reset_clock(&mut self) {
        self.sim_time = Duration::ZERO;
        self.drawn_at = Duration::ZERO;
        self.carry = 0.0;
        self.pose = None;
        self.arms.reset();
        // BL2_MMO fork: a new clock starts with no reload, shot or pending move from the last.
        self.reload_at = None;
        self.shot_at = None;
        self.arms.pending.clear();
    }

    /// BL2_MMO fork: a capture's shot at `at` on the pose clock (the recoil starts there).
    pub fn force_shot_at(&mut self, at: Duration) {
        self.shot_at = Some(at);
        self.recoils += 1;
    }

    /// BL2_MMO fork: the play mode's arms cues: posture and air from its state, one reload move per new reload.
    pub fn cues(&mut self, c: crate::sim::ArmsCues) {
        self.posture = if c.crouched { 1 } else if c.sprinting { 2 } else { 0 };
        self.airborne = c.airborne;
        self.reload_seconds = c.reload_seconds.map(|d| d.as_secs_f64()).filter(|d| *d > 0.0); // Lane R3-AMMO
        // Lane R5-MELEE-GRENADE hook: one melee or throw move per new count.
        if c.melees > self.melees_seen {
            self.melees_seen = c.melees;
            if self.melee().is_none() {
                eprintln!("ow-host: melee asked for, but the weapon hold names no melee move");
            }
        }
        if c.throws > self.throws_seen {
            self.throws_seen = c.throws;
            if self.throw_grenade().is_none() {
                eprintln!("ow-host: throw asked for, but the weapon hold names no throw move");
            }
        }
        if c.reloads > self.reloads_seen {
            self.reloads_seen = c.reloads;
            if self.reload().is_none() {
                eprintln!("ow-host: reload asked for, but the weapon hold names no reload move");
            }
        }
        // Lane R5-PHASELOCK hook: one cast move per new action skill cast.
        if c.action_skill_casts > self.casts_seen {
            self.casts_seen = c.action_skill_casts;
            if self.cast_move(c.action_skill_hit).is_none() {
                eprintln!("ow-host: an action skill cast, but its first-person move was not read or its clip is not in the arms sets");
            }
        }
    }

    /// Lane R5-PHASELOCK hook: plays the action skill's first-person special move (`crate::action_skill`: the hit or
    /// miss move's `FirstPersonSM`, its clip, node, rate and blends read from the packages) on the hands tree. Returns
    /// the clip, or `None` when the move was not read or the arms sets do not hold its clip.
    pub fn cast_move(&mut self, hit: bool) -> Option<String> {
        let m = crate::action_skill::first_person_move(hit)?;
        self.arms.clips.find(&m.clip)?;
        let mut play = crate::anim::tree::Play::once(m.clip.clone(), m.blend_in, m.blend_out);
        play.rate = m.rate.max(1e-3);
        self.arms.pending.push((m.node.clone(), play));
        Some(m.clip)
    }

    /// BL2_MMO fork: plays the weapon hold's reload special move on its node (the hold's first ungated reload
    /// entry; which conditional one the game picks for a manufacturer is not evaluated, UNVERIFIED). Returns the
    /// move's clip, or `None` when the hold names none.
    pub fn reload(&mut self) -> Option<String> {
        self.reload_at = Some(self.sim_time);
        // The hold's reload move when it has an ungated one; else the weapon type's reload animation in the arms
        // slot the type names (`AnimNodeSlotName`), when the arms sets hold a clip of that name (the hold's gated
        // moves name the same manufacturer clips). Blend times 0.2 s are host choices (UNVERIFIED).
        let Some(m) = self.defs.hold.as_ref().and_then(|h| h.reload.clone()) else {
            let clip = self.defs.gun_reload.clone()?;
            self.arms.clips.find(&clip)?;
            let slot = self.defs.arms_slot.clone().unwrap_or_else(|| "CustomAnimSlot".to_string());
            let mut play = crate::anim::tree::Play::once(clip.clone(), 0.2, 0.2);
            if let Some(rate) = self.reload_rate(&clip) {
                play.rate = rate; // Lane R3-AMMO
            }
            self.arms.pending.push((slot, play));
            return Some(clip);
        };
        let play = crate::anim::tree::Play::once(m.clip.clone(), m.blend_in, m.blend_out);
        let mut play = play;
        play.rate = self.reload_rate(&m.clip).unwrap_or(m.play_rate.max(1e-3)); // Lane R3-AMMO: timed to the reload
        self.arms.pending.push((m.node.clone(), play));
        Some(m.clip)
    }

    /// Lane R5-MELEE-GRENADE hook: plays the hold's melee move on its node at its `PlayRate` (the play length the
    /// shared action lasts, `crate::melee`); `None` when the hold names none. The weapon type lists no weapon-mesh
    /// melee animation, so the gun keeps its idle.
    pub fn melee(&mut self) -> Option<String> {
        let m = self.defs.hold.as_ref().and_then(|h| h.melee.clone())?;
        self.play_action_move(&m)
    }

    /// Lane R5-MELEE-GRENADE hook: plays the hold's throw move (as [`Self::melee`]).
    pub fn throw_grenade(&mut self) -> Option<String> {
        let m = self.defs.hold.as_ref().and_then(|h| h.throw.clone())?;
        self.play_action_move(&m)
    }

    fn play_action_move(&mut self, m: &FireMove) -> Option<String> {
        self.arms.clips.find(&m.clip)?;
        let mut play = crate::anim::tree::Play::once(m.clip.clone(), m.blend_in, m.blend_out);
        play.rate = m.play_rate.max(1e-3);
        self.arms.pending.push((m.node.clone(), play));
        Some(m.clip.clone())
    }

    /// Lane R5-MELEE-GRENADE hook: the melees and throws already seen (a view model made the drawn one).
    pub fn actions_seen(&mut self, melees: u64, throws: u64) {
        self.melees_seen = melees;
        self.throws_seen = throws;
    }

    /// Lane R3-AMMO: the rate that makes the arms clip `clip` last the reload (`PlayReloadAnim` passes `ReloadTime`
    /// as the duration; the rate as length over duration is public UE3's, UNVERIFIED); `None` without both.
    fn reload_rate(&self, clip: &str) -> Option<f32> {
        let (len, d) = (self.arms.clips.clip_seconds(clip)?, self.reload_seconds?);
        (len > 0.0).then(|| (len / d) as f32)
    }

    /// BL2_MMO fork: plays the hold set's `Draw` (or `Holster`) clip on the hands tree's `WeaponAction` node, as
    /// on a weapon switch (blend times are host choices, UNVERIFIED).
    pub fn draw(&mut self, holster: bool) {
        let clip = if holster { "Holster" } else { "Draw" };
        self.arms.pending.push(("WeaponAction".to_string(), crate::anim::tree::Play::once(clip, 0.0, 0.1)));
    }

    /// Lane R4-LOADOUT hook: [`Self::draw`] stretched to `seconds` (the put-down or equip time the script passes to
    /// `PlayFirstPersonBodyAnimation` as the duration; the rate as clip length over duration is public UE3's,
    /// UNVERIFIED); the clip's own rate without it.
    pub fn draw_timed(&mut self, holster: bool, seconds: Option<f64>) {
        self.draw(holster);
        let clip = if holster { "Holster" } else { "Draw" };
        if let (Some(len), Some(d)) = (self.arms.clips.clip_seconds(clip), seconds.filter(|d| *d > 0.0))
            && len > 0.0
            && let Some((_, play)) = self.arms.pending.last_mut()
        {
            play.rate = (len / d) as f32;
        }
    }

    /// Lane R4-LOADOUT hook: this view model becomes the drawn one at `sim_time` (a weapon switch): its clock goes on
    /// from there with no catch-up, no move, reload or shot left from before, and `reloads` as the reloads already
    /// seen.
    pub fn resume_at(&mut self, sim_time: Duration, reloads: u64) {
        self.sim_time = sim_time;
        self.drawn_at = sim_time;
        self.carry = 0.0;
        self.last_eye = None;
        self.reload_at = None;
        self.shot_at = None;
        self.arms.pending.clear();
        self.reloads_seen = reloads;
    }

    /// BL2_MMO fork: a shot fired on this frame's steps starts the recoil (`age_steps` steps before `sim_time`).
    pub fn shot(&mut self, shot: Option<crate::sim::ShotView>) {
        if let Some(s) = shot
            && s.this_frame
        {
            let back = Duration::from_secs_f64(s.age_steps as f64 * crate::play::step_seconds());
            self.shot_at = Some(self.sim_time.saturating_sub(back));
            self.recoils += 1;
        }
    }

    /// The view and the simulation's clock (a fly-camera view is followed too, as the arms layer does).
    pub fn snapshot(&mut self, view: Option<crate::sim::ViewPose>, sim_time: Duration) {
        if view.is_some() {
            self.view = view;
        }
        self.sim_time = sim_time;
    }

    /// The horizontal FOV used: [`FOV_OVERRIDE`] when set (a debugging view), else the type's, else [`FALLBACK_FOV`].
    pub fn horizontal_fov(&self) -> f32 {
        self.fov_override.or(self.defs.mesh_fov).unwrap_or(FALLBACK_FOV)
    }

    /// Advances the pose to the clock and works out this frame's placements and muzzle for a `size` frame whose world
    /// projection has vertical angle `world_vfov`.
    pub fn frame(&mut self, size: (u32, u32), world_vfov: f32) -> Result<ViewFrame, String> {
        let view = self.view.ok_or("the view model has no view yet")?;
        let delta = self.sim_time.saturating_sub(self.drawn_at).as_secs_f64();
        self.drawn_at = self.sim_time;
        let steps = whole_steps(&mut self.carry, delta, crate::play::step_seconds());
        // BL2_MMO fork: the hands tree's speed and direction from the eye's horizontal motion since the last posed
        // frame (`MoveAnim` blends by speed, `RunSet` by direction; a host stand-in for the pawn's velocity, which
        // UE3's speed blend reads), and the pistol set's additive recoil from the last shot (the tree's
        // `WillowAnimNode_WeaponRecoil` rule is not read; RECOIL_CLIP stands in for it). Both UNVERIFIED.
        let mut inputs = crate::anim::tree::Inputs::default();
        if let Some((eye0, t0)) = self.last_eye
            && !view.fly
        {
            let dt = self.sim_time.saturating_sub(t0).as_secs_f64();
            if dt > 1e-4 {
                let v = [0, 1].map(|i| (f64::from(view.eye[i]) - f64::from(eye0[i])) / dt);
                let speed = (v[0] * v[0] + v[1] * v[1]).sqrt();
                if speed.is_finite() && speed < MAX_STAND_IN_SPEED {
                    let [f, r, _] = rotator_axes(view.rotation);
                    let fwd = v[0] * f[0] + v[1] * f[1];
                    let right = v[0] * r[0] + v[1] * r[1];
                    inputs.speed = speed as f32;
                    inputs.direction = ow_core::num::atan2_f64(right, fwd) as f32;
                }
            }
        }
        inputs.select.insert("posture".into(), self.posture.min(2));
        inputs.select.insert("falling".into(), if self.airborne { 2 } else { 0 });
        if let Some((speed, direction)) = self.forced_inputs {
            inputs.speed = speed;
            inputs.direction = direction;
        }
        if steps > 0 || self.last_eye.is_none() {
            self.last_eye = Some((view.eye, self.sim_time));
        }
        self.moving_frames += usize::from(inputs.speed > 1.0);
        // The hold's fire special move (its clip, play rate and blend times) at the weapon type's recoil scale.
        let fire = self.defs.hold.as_ref().and_then(|h| h.fire.clone());
        let recoil_clip = fire.as_ref().map_or(RECOIL_CLIP.to_string(), |f| f.clip.clone());
        let scale = f64::from(recoil_scale(&self.defs.recoil_curve, 0.0));
        let recoil = self.shot_at.and_then(|at| {
            let rate = f64::from(fire.as_ref().map_or(1.0, |f| f.play_rate)).max(1e-3);
            let t = self.sim_time.saturating_sub(at).as_secs_f64() * rate;
            let len = self.arms.clips.clip_seconds(&recoil_clip)?;
            let (bin, bout) = fire.as_ref().map_or((0.0, 0.0), |f| (f64::from(f.blend_in), f64::from(f.blend_out)));
            let envelope = (if bin > 0.0 { (t / bin).min(1.0) } else { 1.0 })
                * (if bout > 0.0 { ((len - t) / bout).clamp(0.0, 1.0) } else { 1.0 });
            (t <= len).then_some((recoil_clip.as_str(), t, scale * envelope))
        });
        let pose = match (&self.pose, steps) {
            (Some(p), 0) => p.clone(),
            _ => self.arms.advance_steps_with(steps, crate::play::step_seconds(), inputs, recoil)?,
        };
        // The recorded live rule (module notes): the Camera bone's position only. The BL2_MMO fork tried turning the
        // arms by the bone's rotation too (`arms_placement_framed`); that is not what the live read measured and it
        // moved the gun left of the real frames, so it is not used.
        let camera = pose.model.get(self.arms.camera_bone).map_or(IDLE_CAMERA_OFFSET, |c| c.translation.map(|v| v as f32));
        // BL2_MMO fork: the arms sit at the eye without `WalkBob`, plus `WeaponBob(BobDamping)`
        // (`NATIVE_PLAYER_MOVEMENT.md` section 16). Where the game adds it is the public UE3 weapon placement's
        // (pawn eye plus weapon bob), UNVERIFIED for BL2. `BobDamping` is the weapon type's, else 1.
        let wb = view.bob.weapon_bob(self.defs.bob_damping.unwrap_or(1.0));
        let arms_eye = [0, 1, 2].map(|i| view.eye[i] - view.bob.walk[i] + wb[i]);
        let arms_place = arms_placement(arms_eye, view.rotation, self.defs.view_offset, camera)
        .ok_or("the arms' placement is not finite")?;
        if size.0 == 0 || size.1 == 0 {
            return Err("a zero frame size".into());
        }
        let aspect = size.0 as f32 / size.1 as f32;
        let vfov = vertical_fov(self.horizontal_fov(), aspect).ok_or("the view model's FOV is refused")?;
        let projection = crate::frame::perspective_reverse_z_infinite(vfov, aspect, VIEW_NEAR).ok_or("the projection is refused")?;
        let view_proj = projection.mul(&crate::frame::view_matrix(view.eye, view.rotation).ok_or("the view is refused")?);
        // The gun on the arms socket the type names, and the muzzle on the gun.
        let attach = self.defs.attach_socket.as_deref().and_then(|n| self.arms_piece.sockets.iter().find(|s| s.name == n));
        let gun_place = match (&self.gun, attach) {
            (Some(_), Some(s)) => self
                .arms
                .mesh
                .bone_index(&s.bone)
                .and_then(|b| pose.model.get(b))
                .and_then(|bone| socket_world(s, bone, &arms_place)),
            _ => None,
        };
        let mut muzzle = None;
        if let (Some(gun), Some(skeleton), Some(place)) = (&self.gun, &self.gun_skeleton, gun_place) {
            // BL2_MMO fork: the gun's own clip: fire while its clip runs after a shot, else reload while its clip
            // runs after a reload, else the idle looping on the clock; the bind pose without clips.
            let mut model = {
                let now = self.sim_time;
                let pick = |at: Option<Duration>, name: &Option<String>| -> Option<(String, f64)> {
                    let (at, name) = (at?, name.as_ref()?);
                    let t = now.saturating_sub(at).as_secs_f64();
                    let len = self.gun_clips.as_ref()?.clip_seconds(name)?;
                    (t <= len).then(|| (name.clone(), t))
                };
                // Lane R3-AMMO: the gun's reload clip stretched to the reload's duration, when known.
                let reload_pick = || -> Option<(String, f64)> {
                    let (at, name) = (self.reload_at?, self.defs.gun_reload.as_ref()?);
                    let t = now.saturating_sub(at).as_secs_f64();
                    let len = self.gun_clips.as_ref()?.clip_seconds(name)?;
                    match self.reload_seconds {
                        Some(d) => (t <= d).then(|| (name.clone(), t * len / d)),
                        None => (t <= len).then(|| (name.clone(), t)),
                    }
                };
                let chosen = pick(self.shot_at, &self.defs.gun_fire)
                    .or_else(reload_pick)
                    .map(|(n, t)| (n, t, crate::anim::pose::Wrap::Clamp))
                    .or_else(|| self.defs.gun_idle.clone().map(|n| (n, now.as_secs_f64(), crate::anim::pose::Wrap::Loop)));
                chosen
                    .and_then(|(name, t, wrap)| {
                        let (_, info) = self.gun_clips.as_ref()?.find(&name)?;
                        skeleton.sample(&info.clip, t, wrap).ok()
                    })
                    .unwrap_or_else(|| skeleton.bind_pose())
            };
            hide_bones(&mut model.model, &skeleton.parents, &self.gun_hidden);
            let socket = self.muzzle_mapped.0.as_deref().and_then(|m| gun.sockets.iter().find(|s| s.name == m));
            if let Some(s) = socket
                && let Some(bone) = gun.mesh.bone_index(&s.bone).and_then(|b| model.model.get(b))
                && let Some(w) = socket_world(s, bone, &place)
            {
                let t = w.translation.map(|c| c as f32);
                let axis = w.direction([1.0, 0.0, 0.0]).map(|c| c as f32);
                let tip: [f32; 3] = [0, 1, 2].map(|i| t[i] + axis[i]);
                let at = screen_matched(t, view.eye, view.rotation, world_vfov, vfov);
                let at_tip = screen_matched(tip, view.eye, view.rotation, world_vfov, vfov);
                let d = [0, 1, 2].map(|i| at_tip[i] - at[i]);
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let axis = if l > 1e-6 { d.map(|c| c / l) } else { axis };
                muzzle = Some(MuzzlePose { at, axis, true_at: t });
            }
            self.gun_palette.clear();
            self.gun_palette.extend(skin_matrices(skeleton, &model).iter().map(Affine::to_engine));
        }
        let in_view = |w: [f64; 3]| -> [f32; 3] {
            let [f, r, u] = rotator_axes(view.rotation);
            let d: [f64; 3] = [0, 1, 2].map(|i| w[i] - f64::from(view.eye[i]));
            [f, r, u].map(|a| (a[0] * d[0] + a[1] * d[1] + a[2] * d[2]) as f32)
        };
        // BL2_MMO fork (diagnosis): the right hand's bones at this frame, view axes from the eye.
        self.diag_bones = self
            .arms
            .skeleton
            .names
            .iter()
            .enumerate()
            .filter(|(_, n)| n.starts_with("R_") || n.starts_with("L_") || n.contains("Weapon") || n.contains("Hand") || n.contains("Spine") || n.contains("Clav"))
            .filter_map(|(i, n)| {
                let p = in_view(arms_place.point(pose.model.get(i)?.translation));
                Some(format!("{n} ({:.1}, {:.1}, {:.1})", p[0], p[1], p[2]))
            })
            .collect();
        self.view_points = [
            pose.model.get(self.arms.camera_bone).map(|c| in_view(arms_place.point(c.translation))),
            gun_place.map(|g| in_view(g.translation)),
            muzzle.map(|m| in_view(m.true_at.map(f64::from))),
        ];
        self.arms.palette_into(&pose, &mut self.palette);
        self.pose = Some(pose);
        let f = ViewFrame { arms: arms_place, gun: gun_place, muzzle, view_proj, vertical_fov: vfov };
        self.frames += 1;
        self.muzzle_frames += usize::from(muzzle.is_some());
        self.last = Some(f);
        Ok(f)
    }

    /// Lane V5-DOF hook: the view model's depth for `size` and its near plane, which the post chain's depth of field
    /// reads after [`ViewModel::encode`] has drawn this frame (`crate::post::chain::PostChain::foreground`).
    pub fn post_depth(&mut self, device: &wgpu::Device, size: (u32, u32)) -> (wgpu::TextureView, f32) {
        (self.depth_view(device, size), VIEW_NEAR)
    }

    fn depth_view(&mut self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
        if let Some((v, w, h)) = &self.depth
            && (*w, *h) == size
        {
            return v.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("view model depth"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // Lane V5-DOF hook: kept and readable, so the depth of field sees the gun at its own depth.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.depth = Some((view.clone(), size.0, size.1));
        view
    }

    /// Skins both pieces with `frame`'s placements and draws them over `target` (the HDR scene image) with a cleared
    /// depth buffer of their own, lit by `lighting` (module notes).
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        frame: &ViewFrame,
        lighting: &Lighting,
    ) -> Result<(), String> {
        let depth = self.depth_view(device, size);
        let (arms, gun) = self.gpu.as_ref().ok_or("the view model is not attached")?;
        arms.skin(queue, encoder, &self.palette, &frame.arms.to_engine())?;
        arms.set_view(queue, &frame.view_proj, lighting);
        let gun = match (gun, frame.gun) {
            (Some(g), Some(place)) => {
                g.skin(queue, encoder, &self.gun_palette, &place.to_engine())?;
                g.set_view(queue, &frame.view_proj, lighting);
                Some(g)
            }
            _ => None,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("view model"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                // Lane V5-DOF hook: stored for the depth of field (`ViewModel::post_depth`).
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        arms.draw_in(&mut pass);
        if let Some(g) = gun {
            g.draw_in(&mut pass);
            // Lane V1-WEAPMAT hook: the painted sections.
            if let Some(look) = &self.gun_look {
                look.draw_in(&mut pass, g);
            }
        }
        Ok(())
    }

    /// Lane R8-UPINV hook (crate::inventory::thumbs): the bind-pose bounds (min, max, uu, the gun's own frame) of the
    /// vertices its drawn fragments use (the gestalt mesh holds every part's fragments; only the drawn ones count);
    /// `None` without a gun or a drawn triangle.
    pub fn gun_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let g = self.gun.as_ref()?;
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for c in g.sections.iter().filter(|c| c.index_count > 0) {
            let (a, n) = (c.first_index as usize, c.index_count as usize);
            for &i in g.mesh.indices.get(a..a.saturating_add(n)).unwrap_or(&[]) {
                let Some(v) = g.mesh.vertices.get(i as usize) else { continue };
                for k in 0..3 {
                    lo[k] = lo[k].min(v.position[k]);
                    hi[k] = hi[k].max(v.position[k]);
                }
            }
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    }

    /// Lane R8-UPINV hook (crate::inventory::thumbs): the gun alone, in its bind pose at the identity placement (its
    /// hidden bones hidden), drawn into `target` (the scene's HDR format) and `depth` with `view_proj`, in an encoder
    /// the caller submits on its own (the gun's uniforms are rewritten here). False without an attached gun.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_gun_alone(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        view_proj: &Mat4,
        lighting: &Lighting,
    ) -> Result<bool, String> {
        let (Some((_, Some(gpu))), Some(skeleton)) = (self.gpu.as_ref(), self.gun_skeleton.as_ref()) else { return Ok(false) };
        let mut model = skeleton.bind_pose();
        hide_bones(&mut model.model, &skeleton.parents, &self.gun_hidden);
        let palette: Vec<Mat4> = skin_matrices(skeleton, &model).iter().map(Affine::to_engine).collect();
        gpu.skin(queue, encoder, &palette, &Mat4::IDENTITY)?;
        gpu.set_view(queue, view_proj, lighting);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("inventory thumbnail gun"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        gpu.draw_in(&mut pass);
        if let Some(look) = &self.gun_look {
            look.draw_in(&mut pass, gpu);
        }
        Ok(true)
    }

    /// R11-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code): the gun alone in its bind pose placed at `place` in the
    /// world (a dropped pickup, `crate::inventory::pickups`), skinned and given the scene's view; draw it with
    /// [`ViewModel::draw_gun_in`] inside the scene's world-object pass. False without a gun. Host presentation,
    /// UNVERIFIED against the game's own pickup mesh (which is the item's gestalt mesh too, not read here).
    pub fn prepare_gun_in_world(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        place: &Mat4,
        view_proj: &Mat4,
        lighting: &Lighting,
    ) -> Result<bool, String> {
        let (Some((_, Some(gpu))), Some(skeleton)) = (self.gpu.as_ref(), self.gun_skeleton.as_ref()) else { return Ok(false) };
        let mut model = skeleton.bind_pose();
        hide_bones(&mut model.model, &skeleton.parents, &self.gun_hidden);
        let palette: Vec<Mat4> = skin_matrices(skeleton, &model).iter().map(Affine::to_engine).collect();
        gpu.skin(queue, encoder, &palette, place)?;
        gpu.set_view(queue, view_proj, lighting);
        Ok(true)
    }

    /// R11-INVENTORY: draws the gun [`ViewModel::prepare_gun_in_world`] prepared into `pass`.
    pub fn draw_gun_in(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, Some(gpu))) = self.gpu.as_ref() else { return };
        gpu.draw_in(pass);
        if let Some(look) = &self.gun_look {
            look.draw_in(pass, gpu);
        }
    }

    /// The census: what was read, drawn and skipped, one line each.
    pub fn census_lines(&self) -> Vec<String> {
        let attach = self.defs.attach_socket.as_deref().and_then(|n| self.arms_piece.sockets.iter().find(|s| s.name == n));
        let mut out_fork = vec![
            format!(
                "view model arms clips with weight at the last frame (BL2_MMO fork diagnosis): {}",
                self.arms.weighted_clips().join("; ")
            ),
            format!(
                "view model right hand bones at the last frame, view axes from the eye (BL2_MMO fork diagnosis): {}",
                self.diag_bones.join(", ")
            ),
            format!(
                "view model hands inputs (BL2_MMO fork stand-ins, UNVERIFIED): {} frames posed moving (speed from the eye's \
                 motion), {} recoils started ({RECOIL_CLIP}, {})",
                self.moving_frames,
                self.recoils,
                self.arms.clips.clip_seconds(RECOIL_CLIP).map_or_else(|| "not in any set".to_string(), |s| format!("{s:.2} s"))
            ),
            format!(
                "view model arms sets and clips (BL2_MMO fork diagnosis): {}",
                self.arms.clips.clip_names().iter().map(|(s, c)| format!("{s}: [{}]", c.join(" "))).collect::<Vec<_>>().join("; ")
            ),
            format!(
                "view model hands tree slots, special moves and blends (BL2_MMO fork diagnosis): {}",
                self.arms
                    .tree
                    .nodes
                    .values()
                    .filter(|n| !matches!(n.kind, crate::anim::tree::Kind::Sequence(_)))
                    .map(|n| format!("{} {} [{}]", n.class, n.name, n.path.rsplit('.').next().unwrap_or("")))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            format!("view model hands tree structure (BL2_MMO fork diagnosis): {}", {
                let t = &self.arms.tree;
                fn walk(t: &crate::anim::tree::TreeDef, id: crate::anim::tree::NodeId, depth: usize, out: &mut String) {
                    let Some(n) = t.nodes.get(&id) else { return };
                    if depth > 14 {
                        return;
                    }
                    let short = n.class.rsplit('.').next().unwrap_or("");
                    let extra = match &n.kind {
                        crate::anim::tree::Kind::Sequence(p) => format!(" clip={:?} add={:?}", p.clip, p.add_clip),
                        k if k.is_not_yet() => " NOTYET".to_string(),
                        _ => String::new(),
                    };
                    out.push_str(&format!(" | {}{} '{}'{}", ".".repeat(depth), short, n.name, extra));
                    for c in &n.children {
                        out.push_str(&format!(" | {}<{}{}>", ".".repeat(depth + 1), c.name, if c.additive { " additive" } else { "" }));
                        if let Some(id) = c.node {
                            walk(t, id, depth + 2, out);
                        }
                    }
                }
                let mut out = String::new();
                walk(t, t.root, 0, &mut out);
                out
            }),
            format!(
                "view model gun clips (BL2_MMO fork): set {:?}, idle {:?}, fire {:?}, reload {:?}; clips found: {}",
                self.defs.gun_anim_set,
                self.defs.gun_idle,
                self.defs.gun_fire,
                self.defs.gun_reload,
                [&self.defs.gun_idle, &self.defs.gun_fire, &self.defs.gun_reload]
                    .iter()
                    .filter_map(|n| n.as_ref())
                    .map(|n| format!("{n} {}", self.gun_clips.as_ref().and_then(|c| c.clip_seconds(n)).map_or("missing".into(), |s| format!("{s:.2} s"))))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            format!(
                "view model weapon hold (BL2_MMO fork; gates read with manufacturer {:?}): {}; recoil curve {:?} (scale {} at the first shot, UNVERIFIED input), zoomed scale {:?}",
                self.defs.manufacturer,
                self.defs.hold.as_ref().map_or_else(
                    || "none read (the pistol set and ADD_Fire_Recoil stand in)".to_string(),
                    |h| format!(
                        "{} ({}), arms sets {:?}, fire move {}",
                        h.name,
                        h.path,
                        h.anim_sets,
                        h.fire.as_ref().map_or_else(
                            || "none".to_string(),
                            |f| format!("{} clip {} on {} rate {} blend in {} out {}", f.path, f.clip, f.node, f.play_rate, f.blend_in, f.blend_out)
                        )
                    )
                ),
                self.defs.recoil_curve,
                recoil_scale(&self.defs.recoil_curve, 0.0),
                self.defs.zoomed_recoil_scale
            ),
            format!("view model recoil clip deltas (BL2_MMO fork diagnosis): {}", {
                let clip = self.defs.hold.as_ref().and_then(|h| h.fire.as_ref()).map_or(RECOIL_CLIP.to_string(), |f| f.clip.clone());
                match self.arms.clips.find(&clip) {
                    None => "not found".to_string(),
                    Some((_, info)) => {
                        let ang = |q: [f32; 4]| 2.0 * q[3].abs().min(1.0).acos().to_degrees();
                        let mut rows: Vec<(f32, f32, String)> = info
                            .clip
                            .tracks
                            .iter()
                            .enumerate()
                            .filter_map(|(b, t)| {
                                let t = t.as_ref()?;
                                let first = ang(t.first()?.rotation);
                                let max = t.iter().map(|k| ang(k.rotation)).fold(0.0, f32::max);
                                Some((max, first, self.arms.mesh.bones[b].name.clone()))
                            })
                            .collect();
                        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
                        rows.iter().take(10).map(|(m, f, n)| format!("{n} max {m:.1} first {f:.1}")).collect::<Vec<_>>().join(", ")
                    }
                }
            }),
            format!(
                "view model hands tree skeletal controls (not applied; BL2_MMO fork diagnosis): {}",
                self.arms
                    .tree
                    .skel_controls
                    .iter()
                    .map(|c| format!("{} on {} [{}]", c.class, c.bone, c.path.rsplit('.').next().unwrap_or("")))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            format!(
                "view model Camera bone axes in mesh space at the last frame (BL2_MMO fork diagnosis): {}",
                self.pose.as_ref().and_then(|p| p.model.get(self.arms.camera_bone)).map_or_else(
                    || "none".to_string(),
                    |c| {
                        let f = c.direction([1.0, 0.0, 0.0]);
                        let u = c.direction([0.0, 0.0, 1.0]);
                        format!("X ({:.3}, {:.3}, {:.3}), Z ({:.3}, {:.3}, {:.3})", f[0], f[1], f[2], u[0], u[1], u[2])
                    }
                )
            ),
            format!(
                "view model attach socket relative transform (BL2_MMO fork diagnosis): {}",
                attach.map_or_else(
                    || "none".to_string(),
                    |s| format!("bone {} location {:?} rotation {:?} scale {:?}", s.bone, s.location, s.rotation, s.scale)
                )
            ),
        ];
        out_fork.extend(self.census_lines_inner());
        out_fork
    }

    fn census_lines_inner(&self) -> Vec<String> {
        let d = &self.defs;
        let tri = |p: &Piece| p.sections.iter().map(|s| s.index_count as usize / 3).sum::<usize>();
        let looks = |p: &Piece| {
            let mut m: std::collections::BTreeMap<String, usize> = Default::default();
            for s in &p.sections {
                *m.entry(s.outcome.label()).or_default() += 1;
            }
            format!("{m:?}")
        };
        let mut lines = vec![format!(
            "view model pieces: arms ({}, {} bones, {} sections {}, {} triangles){}",
            d.hands.mesh_path,
            self.arms.skeleton.bone_count(),
            self.arms_piece.sections.len(),
            looks(&self.arms_piece),
            tri(&self.arms_piece),
            match &self.gun {
                Some(g) => format!(
                    "; gun ({}, {} of {} fragments drawn: {}; {} triangles of {}; sections {})",
                    d.gestalt_mesh_path,
                    self.drawn.len(),
                    d.fragments.len(),
                    self.drawn.join(", "),
                    tri(g),
                    g.mesh.triangle_count(),
                    looks(g)
                ),
                None => "; no gun".into(),
            }
        )];
        lines.push(format!(
            "view model weapon: type {}; parts from {}: {}; fragments not in the gestalt table {:?}; hidden bones {:?} ({} found)",
            d.weapon_type.as_deref().unwrap_or("none"),
            d.parts_from,
            d.parts.iter().map(|p| format!("{} {}", p.slot, p.path)).collect::<Vec<_>>().join(", "),
            self.missing_fragments,
            d.hidden_bones,
            self.gun_hidden.len()
        ));
        lines.push(format!(
            "view model placement: PlayerViewOffset ({}, {}, {}) (forward, right, up); FOV used {} degrees horizontal{} \
             (vertical {} at the last frame's aspect), near {} uu, own depth; hands component template translation \
             ({}, {}, {}) rotation ({}, {}, {}) read, not added",
            d.view_offset[0],
            d.view_offset[1],
            d.view_offset[2],
            self.horizontal_fov(),
            match (self.fov_override, d.mesh_fov) {
                (Some(_), _) => format!(" (DEBUG OVERRIDE {FOV_OVERRIDE}; the type's is {:?})", d.mesh_fov),
                (None, Some(_)) => " (FirstPersonMeshFOV)".to_string(),
                (None, None) => " (FALLBACK, the type gives none)".to_string(),
            },
            self.last.map_or_else(|| "unknown".into(), |f| format!("{:.2}", f.vertical_fov)),
            VIEW_NEAR,
            d.hands.translation[0],
            d.hands.translation[1],
            d.hands.translation[2],
            d.hands.rotation.pitch,
            d.hands.rotation.yaw,
            d.hands.rotation.roll
        ));
        let attach = d.attach_socket.as_deref().and_then(|n| self.arms_piece.sockets.iter().find(|s| s.name == n));
        let muzzle = self.muzzle_mapped.0.as_deref().and_then(|m| self.gun.as_ref()?.sockets.iter().find(|s| s.name == m));
        lines.push(format!(
            "view model sockets: attach {} ({}; {} arms sockets read); muzzle {} -> {} ({}; {} drawn fragments map it; {} gun \
             sockets read); muzzle found on {} of {} frames",
            d.attach_socket.as_deref().unwrap_or("unnamed"),
            attach.map_or_else(|| "NOT FOUND".to_string(), |s| format!("found on bone {}", s.bone)),
            self.arms_piece.sockets.len(),
            d.muzzle_socket.as_deref().unwrap_or("unnamed"),
            self.muzzle_mapped.0.as_deref().unwrap_or("no mapping"),
            muzzle.map_or_else(|| "NOT FOUND".to_string(), |s| format!("found on bone {}", s.bone)),
            self.muzzle_mapped.1,
            self.gun.as_ref().map_or(0, |g| g.sockets.len()),
            self.muzzle_frames,
            self.frames
        ));
        let show = |p: Option<[f32; 3]>| p.map_or_else(|| "none".to_string(), |p| format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2]));
        lines.push(format!(
            "view model points at the last frame, view axes (forward, right, up) from the eye: arms Camera bone {}, gun \
             origin {}, muzzle {}",
            show(self.view_points[0]),
            show(self.view_points[1]),
            show(self.view_points[2])
        ));
        // Lane V2-ANIMPERTRACK hook: the posed Camera bone in mesh space, and in the bind pose, as evidence that the
        // decoded clip drives the pose. The live idle read measured the bone from the component origin with the game's
        // camera-bone node applied (not read here), so it is printed but is not comparable to the mesh-space value.
        let camera = self.pose.as_ref().and_then(|p| p.model.get(self.arms.camera_bone)).map(|c| c.translation.map(|v| v as f32));
        let bind = self.arms.skeleton.bind_pose().model.get(self.arms.camera_bone).map(|c| c.translation.map(|v| v as f32));
        lines.push(format!(
            "view model pose: Camera bone in mesh space {} at the last frame, {} in the bind pose (the live idle offset \
             from the component origin, {}, is measured after the game's camera-bone node and is not compared)",
            show(camera),
            show(bind),
            show(Some(IDLE_CAMERA_OFFSET))
        ));
        if let Some(m) = self.last.and_then(|f| f.muzzle) {
            lines.push(format!(
                "view model muzzle at the last frame: foreground point ({:.1}, {:.1}, {:.1}), screen-matched world point \
                 ({:.1}, {:.1}, {:.1}), socket X axis ({:.2}, {:.2}, {:.2})",
                m.true_at[0], m.true_at[1], m.true_at[2], m.at[0], m.at[1], m.at[2], m.axis[0], m.axis[1], m.axis[2]
            ));
        }
        lines.push(format!(
            "view model sway and bob: not applied (the native rule is not read); the type sets {}",
            if d.sway.is_empty() {
                "none of them".to_string()
            } else {
                d.sway.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
            }
        ));
        lines.push(
            "view model lighting: sun, sky and the camera's run-time lights; no dynamic shadow map (foreground); drawn \
             into the HDR scene before the SDPG_PostProcess entries (bloom, grade), after the world's ink"
                .into(),
        );
        // Lane V1-WEAPMAT hook: the weapon material's census.
        if let Some(p) = &self.gun_paint {
            lines.extend(p.census_lines().into_iter().map(|l| format!("view model {l}")));
        }
        for n in d.notes.iter().take(12) {
            lines.push(format!("view model note: {n}"));
        }
        // Lane V1-CHARMAT hook: the character materials and the packed tangents' check.
        lines.extend(self.charmat.iter().cloned());
        lines.push(format!("charmat tangents arms: {}", self.arms_piece.tangent_check.line()));
        if let Some(g) = &self.gun {
            lines.push(format!("charmat tangents gun: {}", g.tangent_check.line()));
        }
        lines
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;

//! BL2_MMO fork (decision 2026-12-15-14; AI-assisted, Claude Code). The natives behind the Status menu's skills page:
//! `PlayerSkillTree.InitializeGFxHelper`, `InitializeGFxHelper_ActionAbility` and `UpdateBranchProgression`,
//! `SkillTreeGFxObject`'s cell-map natives (`ClearCellMap`, `GetUICell`, `GetCellClip`, `GetHighlightClip`,
//! `Navigate`, `CellClicked`, `CellRolledOver`), its icon natives (`SetSkillIconVisibility`, `UpdateAllSkillIcons`,
//! `UpdateAllSkillIcons_Branch`, `UpdateSkillIcon`, `PlaySpendFlourish`, `GetPlayerClassMod`) and
//! `WillowClassMod.IsModifyingSkill`.
//!
//! **Read in the executable** (`Borderlands2.exe`, own words; the listings stay under ignored `local/analysis/`).
//!
//! The skills page object keeps a native map, skill definition to cell (`SkillDefinitionToUICell`, a `MapProperty`
//! script cannot read); here it is a host service keyed by the page object. A cell is the `SkillTreeUICell` struct:
//! branch, tier and cell numbers and four movie clips (cell, highlight, outline, overclocked).
//!
//! - **InitializeGFxHelper(Helper, BranchIdx)**: nothing without the helper's `MovieDef`. The branches are the tree
//!   root's children in order; only the one at `BranchIdx` is built, and nothing when it has no `Layout`. While the
//!   helper has a `Movie`: `SetTreeName(BranchIdx, BranchName)` on the helper; the branch's clip is `Tree<n>` (n from 1;
//!   nothing more without it). For each tier row `t` below `NumTiersPerBranch`: the row clip `SkillRow<t+1>` (a missing
//!   one skips the row); the walk stops at the first tier the layout has no row for. The tier's skills are laid, in
//!   order, on the row's occupied cells below `NumCellsPerTier` (`bCellIsOccupied`), stopping at the end of the layout
//!   row. Each laid skill gets its cell; while the helper has a `Movie`, its clips are the row's `Cell<c+1>` and
//!   `Highlight<c+1>`, and, when the cell clip exists, `Init(branch, tier, cell, kill skill)` is called on it (kill
//!   skill: `SkillType` 3, as 1 or 0) and its `overclocked` and `outline` children are the other two clips.
//! - **InitializeGFxHelper_ActionAbility(Helper)**: nothing without `MovieDef`; the map is emptied first
//!   (`ClearCellMap`); then the tree's action skill gets the cell (-1, -1, -1), its clips (while the helper has a
//!   `Movie`) the helper's `ActiveAbility` child's `BackgroundState` and `highlight`, and when that cell clip exists
//!   `Init(-1, -1, -1, 0)` is called on it and its `overclocked` and `outline` children are the other two.
//! - **UpdateBranchProgression(Helper)**: for each of the first `NumBranchesPerTree` root children, the branch's
//!   points over the sum of its tiers' `PointsToUnlockNextTier`, held to [0, 1] (as the executable's comparisons do,
//!   so 0/0 stays NaN), times `SkillBranchProgressionMaskSize`, into the helper's `FinalLeft`, `FinalMiddle` and
//!   `FinalRightBranchProgressionMask` (branches 0, 1 and 2).
//! - **GetUICell / GetCellClip / GetHighlightClip**: the map's cell for the skill (false, or None, without one).
//! - **ClearCellMap**: empties the map.
//! - **SetSkillIconVisibility(CurrentBranch)**: `SetAllSkillIconsInvisible()` on the page, `SetCellVisible(branch,
//!   tier, cell)` for every mapped cell, then `SetArrowsAndInfoBoxVisibility(CurrentBranch >= 1, CurrentBranch <
//!   NumBranchesPerTree - 1, true)`, each false in overview mode (`bOverviewMode`).
//! - **UpdateAllSkillIcons / UpdateAllSkillIcons_Branch(n)**: `UpdateSkillIcon` for every mapped skill (of branch `n`).
//! - **UpdateSkillIcon(Skill, ClassMod)**: nothing without `WPCOwner`, its `PlayerSkillTree`, `MovieDef`, the skill,
//!   the skill's cell clip or the owner's `WillowPlayerReplicationInfo`. `AttachIconClip(path)` on the cell clip for a
//!   skill with a `SkillIcon` (the path its `GetPathForLoadMovie` gives); the state frame, from the tree's state of
//!   the skill: `SkillDisabledName` when locked or below level 5, else `SkillEnabledName` at grade 0,
//!   `SkillPartialName` below `MaxGrade`, `SkillMaxedName` at it; a kill skill (`SkillType` 3, or one of three skills
//!   named in the executable: BloodOverdrive, Bloodbath, FuelTheBlood) gets `KillSkillPrefix` in front;
//!   `SetState(frame)` on the cell clip. The class mod's `IsModifyingSkill` gives whether it modifies the skill and by
//!   how much; the overclocked clip is shown for a modified skill and hidden otherwise; when unlocked and above level 4,
//!   the cell clip's `points` child's `htmlText` is `grade + bonus / MaxGrade` (0 at grade 0), the first number in
//!   `#33FFFF` when a class mod modifies the trained skill.
//! - **PlaySpendFlourish(Skill, Grade)**: the cell clip's `spend` child plays `SkillMaxedName` at `MaxGrade`, else
//!   `SkillSpentName` (`gotoAndPlay`).
//! - **GetPlayerClassMod()**: the readied class mod of the owner's pawn (here through the inventory manager's script
//!   `GetCurrentClassMod`; the executable reads a field the host does not keep, UNVERIFIED equivalence).
//! - **CellClicked(Branch, Tier, Cell)**: `HACK_PrevBranchForClick` = the script's `GetEffectiveCurrentBranchNumber()`;
//!   with branch or cell -1, `BranchNavPref` = `OverrideBranchNum` unless that is -1; otherwise `CellNavPref` = cell
//!   and `BranchNavPref` = branch; then `OnCellClicked(skill)` for every mapped skill at that cell.
//! - **CellRolledOver(Branch, Tier, Cell)**: `OnCellRolledOver(skill)` for every mapped skill at that cell.
//! - **Navigate(Dir)**: from `CurrentSkill`'s cell (itself when unmapped), the nearest mapped cell in the direction:
//!   up (0) the tier above in the same branch or the action skill, by cell distance, a cell at `CellNavPref` taking a
//!   tie; down (1) the tier below likewise (from the action skill the distance counts branches as 10 cells from
//!   `BranchNavPref` and `CellNavPref`); left (2) and right (3) the same tier, branches as 10 cells, the nearest on that
//!   side (from the action skill as if at tier 0, cell 0 or 2, of `BranchNavPref`). A move remembers the start cell's
//!   cell and branch in `CellNavPref` and `BranchNavPref`. Returns the skill found, else `CurrentSkill`.
//! - **WillowClassMod.IsModifyingSkill(Skill, out Amount)**: over the item's `AttributeSlots`, a slot marked
//!   `bIncludeInModifierText` whose attribute's last context resolver is a `SkillAttributeContextResolver` for the
//!   skill and whose last value resolver is an `ObjectPropertyAttributeValueResolver` of `Grade`: true, `Amount` its
//!   `ComputedModifierValue` truncated (the last such slot's). The resolver's skill path form
//!   (`AssociatedSkillPathName`, used when `AssociatedSkill` is None) is not compared here (UNVERIFIED gap).
//!
//! - **GetSkillDescriptionForGrade(Skill, Grade, GradeModifier, PlayerOwner, bIncludeHTML)** (static): the skill's
//!   effect lines at `Grade`, one per line. The number colour is the page class defaults' `SkillMaxGradeColor` when
//!   the skill is `bSubjectToGradeRules` and `Grade - GradeModifier` reaches `MaxGrade`, else
//!   `SkillIntermediateGradeColor`. The lines come from `SkillEffectPresentations` in order: a presentation that shows
//!   no number gives a line with value 0; otherwise the `SkillEffectDefinitions` entry modifying the presentation's
//!   `Attribute` gives the value (`CalculateModifierValue` at the grade, `PlayerOwner` as the context), and the line is
//!   left out when there is none or the value's size is below 0.00000001. Each line is the presentation's translation
//!   (`TranslateValue`, mode 1, no constraint), its number wrapped as `<font color='#rrggbb'>n</font>` with HTML.
//! - **AttributePresentationDefinition translation** (as the skill text uses it): the globals'
//!   `AttributePresentationTranslation`, or `$NUMBER$ $CONSTRAINT$ $DESCRIPTION$` when empty; the number placeholders
//!   are removed with `bUseCustomNumberPlacement`; `$DESCRIPTION$` becomes `Description`; `$NUMBER$` the number (with
//!   its following space removed when the number is empty); `$CONSTRAINT$` the `NoConstraintText` likewise; then
//!   `Prefix` in front and `Suffix` behind when `bIncludePrefixInTranslation` / `bIncludeSuffixInTranslation`. The
//!   number is empty with `bDontDisplayNumber`, else the value after the presentation rules: a size below 0.00000001
//!   is 0; a percentage is times 100, otherwise the remap applies (`RemappingData` when `bValueRemappingEnabled`);
//!   the sign is flipped for `SignStyle` 4, for 1 below zero, for 2 above zero, and otherwise when not
//!   `bBiggerIsBetter`; rounded by the effective rounding mode (`RoundingMode`, or 1 for a percentage with mode 0
//!   and not `bDisplayPercentAsFloat`) at `FloatPrecision` held to 0..10; a non-zero value that rounds to below
//!   0.00000001 shows as 1 or -1. Mode 0 prints `%.*f%s` (or `%+.*f%s` unless `bDontDisplayPlusSign`) with `%` for a
//!   percentage; the integer modes print `%d%s` (or `%+d%s`). The executable's decimal-comma swap for some languages
//!   is not done (English only).
//!
//! All UNVERIFIED in the running game. The map keeps the order cells were added (the executable's is its hash map's).

use std::cell::RefCell;
use std::rc::Rc;

use ow_attr::api::EvalCx;
use ow_combat::hit::bind_fn;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ruffle_core::external::Value as Ext;

use super::saves::{build_struct, read, struct_get, write};

const G: &str = "WillowGame.SkillTreeGFxObject.";
const T: &str = "WillowGame.PlayerSkillTree.";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Cell {
    branch: i32,
    tier: i32,
    cell: i32,
    clip: Option<ObjRef>,
    highlight: Option<ObjRef>,
    outline: Option<ObjRef>,
    overclocked: Option<ObjRef>,
}

impl Cell {
    fn at(branch: i32, tier: i32, cell: i32) -> Self {
        Cell { branch, tier, cell, ..Cell::default() }
    }
}

/// The page objects' cell maps, in the order cells were added (generic over the handle for the tests).
struct Maps<K> {
    maps: Vec<(K, Vec<(K, Cell)>)>,
}

impl<K> Default for Maps<K> {
    fn default() -> Self {
        Maps { maps: Vec::new() }
    }
}

type CellMaps = Maps<ObjRef>;

impl<K: Copy + PartialEq> Maps<K> {
    fn get(&self, page: K) -> &[(K, Cell)] {
        self.maps.iter().find(|(p, _)| *p == page).map(|(_, m)| m.as_slice()).unwrap_or(&[])
    }

    fn put(&mut self, page: K, skill: K, cell: Cell) {
        let i = match self.maps.iter().position(|(p, _)| *p == page) {
            Some(i) => i,
            None => {
                self.maps.push((page, Vec::new()));
                self.maps.len() - 1
            }
        };
        let m = &mut self.maps[i].1;
        match m.iter_mut().find(|(s, _)| *s == skill) {
            Some(e) => e.1 = cell,
            None => m.push((skill, cell)),
        }
    }

    fn clear(&mut self, page: K) {
        self.maps.retain(|(p, _)| *p != page);
    }
}

fn maps(vm: &mut Vm) -> Result<Rc<RefCell<CellMaps>>, VmError> {
    match vm.service::<CellMaps>() {
        Some(s) => Ok(s),
        None => vm.add_service(CellMaps::default()),
    }
}

fn cells(vm: &mut Vm, page: ObjRef) -> Result<Vec<(ObjRef, Cell)>, VmError> {
    Ok(maps(vm)?.borrow().get(page).to_vec())
}

fn lookup(vm: &mut Vm, page: ObjRef, skill: ObjRef) -> Result<Option<Cell>, VmError> {
    Ok(maps(vm)?.borrow().get(page).iter().find(|(s, _)| *s == skill).map(|(_, c)| *c))
}

fn err(function: &str, message: impl Into<String>) -> VmError {
    VmError::Script { function: function.to_string(), message: message.into() }
}

fn obj(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name) {
        Some(Value::Object(x)) => x,
        _ => None,
    }
}

fn int(vm: &Vm, o: ObjRef, name: &str) -> i32 {
    match read(vm, o, name) {
        Some(Value::Int(i)) => i,
        Some(Value::Byte(b)) => i32::from(b),
        _ => 0,
    }
}

fn string(vm: &Vm, o: ObjRef, name: &str) -> String {
    match read(vm, o, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

fn arg_int(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        Ok(Value::Byte(b)) => i32::from(*b),
        _ => 0,
    }
}

fn arg_obj(c: &NativeCall<'_>, i: usize) -> Option<ObjRef> {
    ow_combat::hit::arg_object(c, i).ok().flatten()
}

/// Calls `name` on `on` by its class and state; an error when it has no such function.
fn call(vm: &mut Vm, on: ObjRef, name: &str, args: Vec<Value>) -> Result<Value, VmError> {
    let (class, state) = {
        let o = vm.space.heap.get(on)?;
        (o.class, o.state)
    };
    let f = vm.find_method(class, name, state)?.ok_or_else(|| err(name, "the object has no such function"))?;
    Ok(vm.call(f, Some(on), args)?.ret)
}

/// `GFxObject.GetObject(member)`.
fn child(vm: &mut Vm, on: ObjRef, member: &str) -> Result<Option<ObjRef>, VmError> {
    Ok(match call(vm, on, "GetObject", vec![Value::string(member)])? {
        Value::Object(o) => o,
        _ => None,
    })
}

fn invoke(vm: &mut Vm, on: ObjRef, member: &str, args: Vec<Ext>) -> Result<(), VmError> {
    super::movies::object_invoke(vm, on, member, args)?;
    Ok(())
}

fn num(i: i32) -> Ext {
    Ext::Number(f64::from(i))
}

fn flag(b: bool) -> Ext {
    Ext::Number(if b { 1.0 } else { 0.0 })
}

/// The root's children of `tree`: each branch's definition, name, layout presence and tiers (each tier's occupied
/// flags and skills).
#[allow(clippy::type_complexity)]
fn branches(vm: &mut Vm, tree: ObjRef) -> Result<Vec<(ObjRef, Vec<(Option<Vec<bool>>, Vec<ObjRef>)>)>, VmError> {
    let trees = ow_skills::tree::install(vm)?;
    let t = trees.borrow();
    let Some(t) = t.get(tree) else { return Ok(Vec::new()) };
    let def = t.def();
    let Some(root) = def.branches.first() else { return Ok(Vec::new()) };
    Ok(root
        .children
        .iter()
        .filter_map(|&i| def.branches.get(i))
        .map(|b| (b.object, b.tiers.iter().map(|t| (t.occupied.clone(), t.skills.clone())).collect()))
        .collect())
}

fn initialize_helper(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let (Some(tree), Some(page)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::None) };
    let index = arg_int(c, 1);
    let vm = &mut *c.vm;
    let Some(def) = obj(vm, page, "MovieDef") else { return Ok(Value::None) };
    let (n_branches, n_tiers, n_cells) =
        (int(vm, def, "NumBranchesPerTree"), int(vm, def, "NumTiersPerBranch"), int(vm, def, "NumCellsPerTier"));
    let movie = obj(vm, page, "Movie").is_some();
    let all = branches(vm, tree)?;
    let Some((branch, tiers)) = usize::try_from(index).ok().filter(|_| index < n_branches).and_then(|i| all.get(i).cloned())
    else {
        return Ok(Value::None);
    };
    let _ = vm.defs.ensure_loaded(&mut vm.space, branch);
    if obj(vm, branch, "Layout").is_none() {
        return Ok(Value::None);
    }
    if movie {
        let name = string(vm, branch, "BranchName");
        invoke(vm, page, "SetTreeName", vec![num(index), Ext::String(name)])?;
    }
    let Some(tree_clip) = child(vm, page, &format!("Tree{}", index + 1))? else { return Ok(Value::None) };
    for (t, (occupied, skills)) in tiers.iter().enumerate().take(usize::try_from(n_tiers).unwrap_or(0)) {
        let Some(row) = child(vm, tree_clip, &format!("SkillRow{}", t + 1))? else { continue };
        let Some(occupied) = occupied else { break };
        let mut next = skills.iter();
        for (ci, &on) in occupied.iter().enumerate().take(usize::try_from(n_cells).unwrap_or(0)) {
            if !on {
                continue;
            }
            let Some(&skill) = next.next() else { break };
            let _ = vm.defs.ensure_loaded(&mut vm.space, skill);
            let (ti, cc) = (t as i32, ci as i32);
            let mut cell = Cell::at(index, ti, cc);
            if movie {
                cell.clip = child(vm, row, &format!("Cell{}", ci + 1))?;
                cell.highlight = child(vm, row, &format!("Highlight{}", ci + 1))?;
                if let Some(clip) = cell.clip {
                    let kill = int(vm, skill, "SkillType") == 3;
                    invoke(vm, clip, "Init", vec![num(index), num(ti), num(cc), flag(kill)])?;
                    cell.overclocked = child(vm, clip, "overclocked")?;
                    cell.outline = child(vm, clip, "outline")?;
                }
            }
            maps(vm)?.borrow_mut().put(page, skill, cell);
        }
    }
    Ok(Value::None)
}

fn initialize_action(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let (Some(tree), Some(page)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    if obj(vm, page, "MovieDef").is_none() {
        return Ok(Value::None);
    }
    maps(vm)?.borrow_mut().clear(page);
    let action = {
        let trees = ow_skills::tree::install(vm)?;
        let t = trees.borrow();
        t.get(tree).and_then(|t| t.action_skill())
    };
    let Some(action) = action else { return Ok(Value::None) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, action);
    let mut cell = Cell::at(-1, -1, -1);
    if obj(vm, page, "Movie").is_some() {
        if let Some(active) = child(vm, page, "ActiveAbility")? {
            cell.clip = child(vm, active, "BackgroundState")?;
            cell.highlight = child(vm, active, "highlight")?;
        }
        if let Some(clip) = cell.clip {
            invoke(vm, clip, "Init", vec![num(-1), num(-1), num(-1), num(0)])?;
            cell.overclocked = child(vm, clip, "overclocked")?;
            cell.outline = child(vm, clip, "outline")?;
        }
    }
    maps(vm)?.borrow_mut().put(page, action, cell);
    Ok(Value::None)
}

fn update_branch_progression(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let (Some(tree), Some(page)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    let Some(def) = obj(vm, page, "MovieDef") else { return Ok(Value::None) };
    let n = int(vm, def, "NumBranchesPerTree");
    let size = int(vm, def, "SkillBranchProgressionMaskSize") as f32;
    let fractions: Vec<f32> = {
        let trees = ow_skills::tree::install(vm)?;
        let t = trees.borrow();
        let Some(t) = t.get(tree) else { return Ok(Value::None) };
        let Some(root) = t.def().branches.first() else { return Ok(Value::None) };
        let mut out = Vec::new();
        for &b in root.children.iter().take(usize::try_from(n).unwrap_or(0)) {
            let points = t.branch_points(b).map_err(|e| err("PlayerSkillTree.UpdateBranchProgression", e.to_string()))?;
            let total = t.def().branches.get(b).map_or(0, |x| x.unlock_total);
            let mut f = points as f32 / total as f32;
            if f < 0.0 || f >= 1.0 {
                f = if f < 0.0 { 0.0 } else { 1.0 };
            }
            out.push(f);
        }
        out
    };
    for (i, f) in fractions.into_iter().enumerate() {
        let name = match i {
            0 => "FinalLeftBranchProgressionMask",
            1 => "FinalMiddleBranchProgressionMask",
            2 => "FinalRightBranchProgressionMask",
            _ => continue,
        };
        write(vm, page, name, Value::Float(size * f))?;
    }
    Ok(Value::None)
}

fn get_ui_cell(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(page) = c.this else { return Ok(Value::Bool(false)) };
    let Some(skill) = arg_obj(c, 0) else { return Ok(Value::Bool(false)) };
    let found = lookup(c.vm, page, skill)?;
    let cell = found.unwrap_or_default();
    let kind = c.vm.function(c.function).and_then(|f| f.params.get(1)).map(|p| p.kind.clone());
    if let Some(kind) = kind
        && let Some(v) = build_struct(c.vm, &kind, &[
            ("BranchNum", Value::Int(cell.branch)),
            ("TierNum", Value::Int(cell.tier)),
            ("CellNum", Value::Int(cell.cell)),
            ("Clip_Cell", Value::Object(cell.clip)),
            ("Clip_Highlight", Value::Object(cell.highlight)),
            ("Clip_Outline", Value::Object(cell.outline)),
            ("Clip_Overclocked", Value::Object(cell.overclocked)),
        ])
    {
        c.set_out(1, v)?;
    }
    Ok(Value::Bool(found.is_some()))
}

/// The readied class mod of the page owner's pawn.
fn player_class_mod(vm: &mut Vm, page: ObjRef) -> Result<Option<ObjRef>, VmError> {
    let Some(wpc) = obj(vm, page, "WPCOwner") else { return Ok(None) };
    let Some(pawn) = obj(vm, wpc, "Pawn") else { return Ok(None) };
    let Some(inv) = obj(vm, pawn, "InvManager") else { return Ok(None) };
    Ok(match call(vm, inv, "GetCurrentClassMod", Vec::new())? {
        Value::Object(o) => o,
        _ => None,
    })
}

const KILL_SKILL_NAMES: [&str; 3] = ["BLOODOVERDRIVE", "BLOODBATH", "FUELTHEBLOOD"];

fn update_skill_icon(vm: &mut Vm, page: ObjRef, skill: Option<ObjRef>, class_mod: Option<ObjRef>) -> Result<(), VmError> {
    let Some(wpc) = obj(vm, page, "WPCOwner") else { return Ok(()) };
    let Some(tree) = obj(vm, wpc, "PlayerSkillTree") else { return Ok(()) };
    let Some(def) = obj(vm, page, "MovieDef") else { return Ok(()) };
    let Some(skill) = skill else { return Ok(()) };
    let Some(cell) = lookup(vm, page, skill)? else { return Ok(()) };
    let Some(clip) = cell.clip else { return Ok(()) };
    let pri = obj(vm, wpc, "PlayerReplicationInfo").filter(|p| {
        let base = vm.space.classes.by_path("WillowGame.WillowPlayerReplicationInfo");
        let class = vm.space.heap.get(*p).map(|o| o.class).ok();
        matches!((class, base), (Some(c), Some(b)) if vm.space.classes.is_child_of(c, b))
    });
    let Some(pri) = pri else { return Ok(()) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, skill);
    if let Some(icon) = obj(vm, skill, "SkillIcon") {
        let path = match call(vm, icon, "GetPathForLoadMovie", Vec::new())? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        invoke(vm, clip, "AttachIconClip", vec![Ext::String(path)])?;
    }
    let state = {
        let trees = ow_skills::tree::install(vm)?;
        let t = trees.borrow();
        match t.get(tree) {
            Some(t) => t.skill_state(&mut EvalCx::new(vm), skill).map_err(|e| err("SkillTreeGFxObject.UpdateSkillIcon", e.to_string()))?,
            None => None,
        }
    };
    let (grade, unlocked) = state.map_or((0, false), |s| (s.grade, s.unlocked));
    let level = int(vm, pri, "ExpLevel");
    let max = int(vm, skill, "MaxGrade");
    let mut frame = string(
        vm,
        def,
        if !unlocked || level < 5 {
            "SkillDisabledName"
        } else if grade == 0 {
            "SkillEnabledName"
        } else if grade < max {
            "SkillPartialName"
        } else {
            "SkillMaxedName"
        },
    );
    let name = ow_vm::path_name::path_name(vm, skill)?;
    let short = name.rsplit('.').next().unwrap_or(&name).to_ascii_uppercase();
    if int(vm, skill, "SkillType") == 3 || KILL_SKILL_NAMES.contains(&short.as_str()) {
        frame = format!("{}{frame}", string(vm, def, "KillSkillPrefix"));
    }
    invoke(vm, clip, "SetState", vec![Ext::String(frame)])?;
    let (modifies, bonus) = match class_mod {
        Some(m) => is_modifying_skill(vm, m, skill)?,
        None => (false, 0),
    };
    if let Some(over) = cell.overclocked {
        call(vm, over, "SetVisible", vec![Value::Bool(modifies)])?;
    }
    if unlocked && level > 4
        && let Some(points) = child(vm, clip, "points")?
    {
        let shown = if grade < 1 { 0 } else { bonus + grade };
        let text = if !modifies || grade < 1 {
            format!("{shown}/{max}")
        } else {
            format!("<font color='#33FFFF'>{shown}</font>/{max}")
        };
        call(vm, points, "SetString", vec![Value::string("htmlText"), Value::string(&text)])?;
    }
    Ok(())
}

fn update_all(vm: &mut Vm, page: ObjRef, branch: Option<i32>) -> Result<(), VmError> {
    let class_mod = player_class_mod(vm, page)?;
    for (skill, cell) in cells(vm, page)? {
        if branch.is_none_or(|b| b == cell.branch) {
            update_skill_icon(vm, page, Some(skill), class_mod)?;
        }
    }
    Ok(())
}

/// `WillowClassMod.IsModifyingSkill(Skill, out Amount)` (module notes): whether, and by how much.
fn is_modifying_skill(vm: &mut Vm, item: ObjRef, skill: ObjRef) -> Result<(bool, i32), VmError> {
    let class = vm.space.heap.get(item)?.class;
    let Some(p) = vm.space.prop(class, "AttributeSlots") else { return Ok((false, 0)) };
    let dim = vm.space.classes.decl(p).map_or(1, |d| u32::try_from(d.array_dim.max(1)).unwrap_or(1));
    let context_base = vm.space.classes.by_path("WillowGame.SkillAttributeContextResolver");
    let value_base = vm.space.classes.by_path("Engine.ObjectPropertyAttributeValueResolver");
    let (Some(context_base), Some(value_base)) = (context_base, value_base) else { return Ok((false, 0)) };
    let last = |vm: &Vm, o: ObjRef, name: &str| match read(vm, o, name) {
        Some(Value::Array(a)) => match a.last() {
            Some(Value::Object(x)) => *x,
            _ => None,
        },
        _ => None,
    };
    let mut answer = (false, 0);
    for i in 0..dim {
        let slot = vm.space.read(item, PropAddr { prop: p, index: i })?.clone();
        if !matches!(struct_get(vm, &slot, "bIncludeInModifierText"), Some(Value::Bool(true))) {
            continue;
        }
        let Some(Value::Object(Some(attr))) = struct_get(vm, &slot, "AttributeToModify") else { continue };
        let _ = vm.defs.ensure_loaded(&mut vm.space, attr);
        let (Some(context), Some(value)) = (last(vm, attr, "ContextResolverChain"), last(vm, attr, "ValueResolverChain")) else {
            continue;
        };
        let _ = vm.defs.ensure_loaded(&mut vm.space, context);
        let _ = vm.defs.ensure_loaded(&mut vm.space, value);
        let is = |vm: &Vm, o: ObjRef, base| vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, base));
        if !is(vm, context, context_base) || !is(vm, value, value_base) {
            continue;
        }
        if obj(vm, context, "AssociatedSkill") != Some(skill) {
            continue;
        }
        let grade = matches!(read(vm, value, "PropertyName"), Some(Value::Name(n)) if vm.space.names.text(n).eq_ignore_ascii_case("Grade"));
        if !grade {
            continue;
        }
        let amount = match struct_get(vm, &slot, "ComputedModifierValue") {
            Some(Value::Float(f)) => f as i32,
            _ => 0,
        };
        answer = (true, amount);
    }
    Ok(answer)
}

/// The nearest mapped cell from `CurrentSkill` in direction `dir` (module notes).
fn navigate(vm: &mut Vm, page: ObjRef, dir: u8) -> Result<Option<ObjRef>, VmError> {
    let current = obj(vm, page, "CurrentSkill");
    let Some(cur) = current else { return Ok(current) };
    let Some(start) = lookup(vm, page, cur)? else { return Ok(current) };
    let (pref_cell, pref_branch) = (int(vm, page, "CellNavPref"), int(vm, page, "BranchNavPref"));
    let (mut tier, mut cell_n, mut branch) = (start.tier, start.cell, start.branch);
    let mut best = 10000i32;
    let mut found = current;
    for (skill, e) in cells(vm, page)? {
        match dir {
            0 => {
                if (e.branch == branch || e.branch == -1) && e.tier == tier - 1 {
                    let d = (e.cell - cell_n).abs();
                    if d < best || (d > 0 && e.cell == pref_cell) {
                        found = Some(skill);
                        best = d;
                    }
                }
            }
            1 => {
                if (e.branch == branch || branch == -1) && e.tier == tier + 1 {
                    let (mut at, mut from) = (e.cell, cell_n);
                    if branch == -1 {
                        from = pref_cell;
                        at = e.cell + (e.branch - pref_branch) * 10;
                    }
                    let d = (at - from).abs();
                    if d < best || (d > 0 && e.cell == pref_cell) {
                        found = Some(skill);
                        best = d;
                    }
                }
            }
            2 | 3 => {
                if tier == -1 {
                    tier = 0;
                    cell_n = if dir == 2 { 0 } else { 2 };
                    branch = pref_branch;
                }
                if e.tier == tier {
                    let d = e.cell + (e.branch - branch) * 10 - cell_n;
                    let d = if dir == 2 { -d } else { d };
                    if d > 0 && d < best {
                        found = Some(skill);
                        best = d;
                    }
                }
            }
            _ => {}
        }
    }
    if found != current && best > 0 {
        write(vm, page, "CellNavPref", Value::Int(cell_n))?;
        write(vm, page, "BranchNavPref", Value::Int(branch))?;
    }
    Ok(found)
}

fn cell_skills(vm: &mut Vm, page: ObjRef, b: i32, t: i32, n: i32) -> Result<Vec<ObjRef>, VmError> {
    Ok(cells(vm, page)?.into_iter().filter(|(_, e)| e.branch == b && e.tier == t && e.cell == n).map(|(s, _)| s).collect())
}


// ------------------------------------------------------------------------------------------------- skill text

const SIZE: f32 = 0.000_000_01;

fn flag_of(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read(vm, o, name), Some(Value::Bool(true)))
}

fn globals_definition(vm: &mut Vm) -> Option<ObjRef> {
    let f = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok()?;
    let Value::Object(Some(globals)) = vm.call(f, None, Vec::new()).ok()?.ret else { return None };
    let g = vm.find_function("WillowGame.WillowGlobals.GetGlobalsDefinition").ok()?;
    let Value::Object(Some(def)) = vm.call(g, Some(globals), Vec::new()).ok()?.ret else { return None };
    Some(def)
}

/// `RemapValue`: the value unchanged without `bValueRemappingEnabled`; else the four remap values evaluated with
/// `ctx` (`bUseContextOverride`) or the world's `GRI` as the context, and the card's remap.
fn remap_value(vm: &mut Vm, p: ObjRef, v: f32, ctx: Option<ObjRef>) -> Result<f32, VmError> {
    if !flag_of(vm, p, "bValueRemappingEnabled") {
        return Ok(v);
    }
    let Some(data) = read(vm, p, "RemappingData") else { return Ok(v) };
    let context = if matches!(struct_get(vm, &data, "bUseContextOverride"), Some(Value::Bool(true))) {
        ctx
    } else {
        let wi = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()));
        wi.and_then(|w| obj(vm, w, "GRI"))
    };
    let mut out = [0.0f32; 4];
    for (slot, name) in out.iter_mut().zip(["InputValueMn", "InputValueMx", "OutputValueMn", "OutputValueMx"]) {
        let Some(field) = struct_get(vm, &data, name) else { return Ok(v) };
        let init = ow_attr::eval::init_data(&vm.space, &field).map_err(|e| err("AttributePresentationDefinition.RemapValue", e.to_string()))?;
        let sys = vm.attrs.clone();
        *slot = sys.evaluate_init(&init, context, None, &mut EvalCx::new(vm))?;
    }
    Ok(ow_inventory::equip::card::remap(v, out))
}

fn effective_rounding(vm: &Vm, p: ObjRef, mode: u8) -> u8 {
    let r = match read(vm, p, "RoundingMode") {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    if mode == 1 && flag_of(vm, p, "bDisplayAsPercentage") && r == 0 && !flag_of(vm, p, "bDisplayPercentAsFloat") { 1 } else { r }
}

fn precision(vm: &Vm, p: ObjRef) -> i32 {
    int(vm, p, "FloatPrecision").clamp(0, 10)
}

/// `ApplyPresentationRulesToValue(Value, Mode, false, Context)` (module notes).
fn apply_rules(vm: &mut Vm, p: ObjRef, value: f32, mode: u8, ctx: Option<ObjRef>) -> Result<f32, VmError> {
    let style = match read(vm, p, "SignStyle") {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    let percent = flag_of(vm, p, "bDisplayAsPercentage");
    let nonzero = value.abs() >= SIZE;
    let mut v = if nonzero { value } else { 0.0 };
    if mode == 0 || (mode == 1 && !percent) {
        v = remap_value(vm, p, v, ctx)?;
    } else if mode == 1 && nonzero {
        v *= 100.0;
    }
    let mut inverse_allowed = true;
    let negate = match style {
        3 => false,
        4 => true,
        1 if !(v > 0.0) && v != 0.0 => true,
        2 if v > 0.0 => true,
        _ if mode == 1 => {
            if flag_of(vm, p, "bBiggerIsBetter") {
                inverse_allowed = false;
                false
            } else {
                true
            }
        }
        _ => false,
    };
    if negate {
        v = -v;
    }
    if inverse_allowed && mode == 0 && flag_of(vm, p, "bDisplayAsInverse") {
        v = 1.0 / v;
    }
    let rounded = if mode == 2 {
        v
    } else {
        let d = ow_inventory::equip::card::Display {
            percent: false,
            remap: None,
            sign_style: 3,
            bigger_is_better: true,
            rounding: effective_rounding(vm, p, mode),
            precision: precision(vm, p),
            percent_as_float: true,
        };
        ow_inventory::equip::card::displayed_value(&d, v)
    };
    if rounded.abs() < SIZE && nonzero {
        return Ok(if v > 0.0 { 1.0 } else { -1.0 });
    }
    Ok(rounded)
}

/// `ValueToString(Value, Mode, Context)` (module notes).
fn value_to_string(vm: &mut Vm, p: ObjRef, value: f32, mode: u8, ctx: Option<ObjRef>) -> Result<String, VmError> {
    if mode == 3 {
        return Ok(String::new());
    }
    let v = apply_rules(vm, p, value, mode, ctx)?;
    let pct = if flag_of(vm, p, "bDisplayAsPercentage") { "%" } else { "" };
    let plus = !flag_of(vm, p, "bDontDisplayPlusSign");
    let prec = usize::try_from(precision(vm, p)).unwrap_or(0);
    Ok(match (effective_rounding(vm, p, mode), mode) {
        (0, 0) => format!("{v:.prec$}"),
        (0, 1) if plus => format!("{v:+.prec$}{pct}"),
        (0, 1) => format!("{v:.prec$}{pct}"),
        (_, 0) => format!("{}", v as i32),
        (_, 1) if plus => format!("{:+}{pct}", v as i32),
        (_, 1) => format!("{}{pct}", v as i32),
        _ => format!("{v:.4}"),
    })
}

fn hex(color: &Value, vm: &Vm) -> String {
    let c = |n: &str| match struct_get(vm, color, n) {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    format!("{:02x}{:02x}{:02x}", c("R"), c("G"), c("B"))
}

/// `TranslateValue(Value, Mode 1, no constraint)` with the number wrapped in `color` (module notes).
fn translate(vm: &mut Vm, p: ObjRef, value: f32, ctx: Option<ObjRef>, template: &str, color: Option<&str>) -> Result<String, VmError> {
    let mut number = if flag_of(vm, p, "bDontDisplayNumber") { String::new() } else { value_to_string(vm, p, value, 1, ctx)? };
    if let Some(c) = color
        && !number.is_empty()
    {
        number = format!("<font color='#{c}'>{number}</font>");
    }
    let constraint = string(vm, p, "NoConstraintText");
    let description = string(vm, p, "Description");
    let mut t = template.to_string();
    if flag_of(vm, p, "bUseCustomNumberPlacement") {
        t = t.replace("$NUMBER$ ", "").replace("$NUMBER$", "");
    }
    t = t.replace("$DESCRIPTION$", &description);
    if number.is_empty() {
        t = t.replace("$NUMBER$ ", "");
    }
    t = t.replace("$NUMBER$", &number);
    if constraint.is_empty() {
        t = t.replace("$CONSTRAINT$ ", "");
    }
    t = t.replace("$CONSTRAINT$", &constraint);
    if flag_of(vm, p, "bIncludePrefixInTranslation") {
        let prefix = string(vm, p, "Prefix");
        if !prefix.is_empty() {
            t = format!("{prefix}{t}");
        }
    }
    if flag_of(vm, p, "bIncludeSuffixInTranslation") {
        t.push_str(&string(vm, p, "Suffix"));
    }
    Ok(t)
}

fn objects(v: Option<Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

/// `SkillTreeGFxObject.GetSkillDescriptionForGrade` (module notes).
fn skill_description(vm: &mut Vm, skill: ObjRef, grade: i32, grade_mod: i32, owner: Option<ObjRef>, html: bool) -> Result<String, VmError> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, skill);
    let maxed = flag_of(vm, skill, "bSubjectToGradeRules") && grade - grade_mod >= int(vm, skill, "MaxGrade");
    let color = if html {
        let path = ow_core::ObjectPath::parse("WillowGame.Default__SkillTreeGFxObject").ok();
        let cdo = path.and_then(|p| vm.defs.find(&mut vm.space, &p).ok().flatten());
        if let Some(d) = cdo {
            let _ = vm.defs.ensure_loaded(&mut vm.space, d);
        }
        cdo.and_then(|d| read(vm, d, if maxed { "SkillMaxGradeColor" } else { "SkillIntermediateGradeColor" })).map(|c| hex(&c, vm))
    } else {
        None
    };
    let template = globals_definition(vm).map(|g| string(vm, g, "AttributePresentationTranslation")).unwrap_or_default();
    let template = if template.is_empty() { "$NUMBER$ $CONSTRAINT$ $DESCRIPTION$".to_string() } else { template };
    let effects = objects(read(vm, skill, "SkillEffectDefinitions"));
    let mut lines: Vec<(ObjRef, f32)> = Vec::new();
    for pv in objects(read(vm, skill, "SkillEffectPresentations")) {
        let Value::Object(Some(p)) = pv else { continue };
        let _ = vm.defs.ensure_loaded(&mut vm.space, p);
        if flag_of(vm, p, "bDontDisplayNumber") {
            lines.push((p, 0.0));
            continue;
        }
        let attr = obj(vm, p, "Attribute");
        let Some(effect) = effects.iter().find(|e| matches!(struct_get(vm, e, "AttributeToModify"), Some(Value::Object(a)) if a == attr)) else {
            continue;
        };
        let effect = effect.clone();
        let v = ow_skills::action_skill::calculate_modifier_value(vm, &effect, grade, owner)?;
        if v.abs() >= SIZE {
            lines.push((p, v));
        }
    }
    let mut out = String::new();
    for (p, v) in lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&translate(vm, p, v, owner, &template, color.as_deref())?);
    }
    Ok(out)
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    bind_fn(vm, &format!("{G}GetSkillDescriptionForGrade"), |c| {
        let Some(skill) = arg_obj(c, 0) else { return Ok(Value::string("")) };
        let (grade, grade_mod, owner) = (arg_int(c, 1), arg_int(c, 2), arg_obj(c, 3));
        let html = matches!(c.arg(4), Ok(Value::Bool(true)));
        Ok(Value::string(&skill_description(c.vm, skill, grade, grade_mod, owner, html)?))
    })?;
    bind_fn(vm, &format!("{T}InitializeGFxHelper"), initialize_helper)?;
    bind_fn(vm, &format!("{T}InitializeGFxHelper_ActionAbility"), initialize_action)?;
    bind_fn(vm, &format!("{T}UpdateBranchProgression"), update_branch_progression)?;
    bind_fn(vm, &format!("{G}GetUICell"), get_ui_cell)?;
    for (name, clip) in [("GetCellClip", 0u8), ("GetHighlightClip", 1)] {
        bind_fn(vm, &format!("{G}{name}"), move |c| {
            let (Some(page), Some(skill)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::Object(None)) };
            let cell = lookup(c.vm, page, skill)?;
            Ok(Value::Object(cell.and_then(|x| if clip == 0 { x.clip } else { x.highlight })))
        })?;
    }
    bind_fn(vm, &format!("{G}ClearCellMap"), |c| {
        if let Some(page) = c.this {
            maps(c.vm)?.borrow_mut().clear(page);
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}SetSkillIconVisibility"), |c| {
        let Some(page) = c.this else { return Ok(Value::None) };
        let current = arg_int(c, 0);
        let vm = &mut *c.vm;
        invoke(vm, page, "SetAllSkillIconsInvisible", Vec::new())?;
        for (_, e) in cells(vm, page)? {
            invoke(vm, page, "SetCellVisible", vec![num(e.branch), num(e.tier), num(e.cell)])?;
        }
        let overview = matches!(read(vm, page, "bOverviewMode"), Some(Value::Bool(true)));
        let n = obj(vm, page, "MovieDef").map_or(0, |d| int(vm, d, "NumBranchesPerTree"));
        invoke(vm, page, "SetArrowsAndInfoBoxVisibility", vec![
            flag(current >= 1 && !overview),
            flag(current < n - 1 && !overview),
            flag(!overview),
        ])?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}UpdateAllSkillIcons"), |c| {
        if let Some(page) = c.this {
            update_all(c.vm, page, None)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}UpdateAllSkillIcons_Branch"), |c| {
        let n = arg_int(c, 0);
        if let Some(page) = c.this {
            update_all(c.vm, page, Some(n))?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}UpdateSkillIcon"), |c| {
        let (skill, class_mod) = (arg_obj(c, 0), arg_obj(c, 1));
        if let Some(page) = c.this {
            update_skill_icon(c.vm, page, skill, class_mod)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}PlaySpendFlourish"), |c| {
        let (Some(page), Some(skill)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::None) };
        let grade = arg_int(c, 1);
        let vm = &mut *c.vm;
        let Some(def) = obj(vm, page, "MovieDef") else { return Ok(Value::None) };
        let Some(clip) = lookup(vm, page, skill)?.and_then(|x| x.clip) else { return Ok(Value::None) };
        let Some(spend) = child(vm, clip, "spend")? else { return Ok(Value::None) };
        let frame = string(vm, def, if grade == int(vm, skill, "MaxGrade") { "SkillMaxedName" } else { "SkillSpentName" });
        invoke(vm, spend, "gotoAndPlay", vec![Ext::String(frame)])?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}GetPlayerClassMod"), |c| {
        let Some(page) = c.this else { return Ok(Value::Object(None)) };
        Ok(Value::Object(player_class_mod(c.vm, page)?))
    })?;
    bind_fn(vm, &format!("{G}Navigate"), |c| {
        let Some(page) = c.this else { return Ok(Value::Object(None)) };
        let dir = u8::try_from(arg_int(c, 0)).unwrap_or(u8::MAX);
        Ok(Value::Object(navigate(c.vm, page, dir)?))
    })?;
    bind_fn(vm, &format!("{G}CellClicked"), |c| {
        let Some(page) = c.this else { return Ok(Value::None) };
        let (b, t, n) = (arg_int(c, 0), arg_int(c, 1), arg_int(c, 2));
        let vm = &mut *c.vm;
        let prev = call(vm, page, "GetEffectiveCurrentBranchNumber", Vec::new())?;
        write(vm, page, "HACK_PrevBranchForClick", prev)?;
        if b == -1 || n == -1 {
            let over = int(vm, page, "OverrideBranchNum");
            if over != -1 {
                write(vm, page, "BranchNavPref", Value::Int(over))?;
            }
        } else {
            write(vm, page, "CellNavPref", Value::Int(n))?;
            write(vm, page, "BranchNavPref", Value::Int(b))?;
        }
        for skill in cell_skills(vm, page, b, t, n)? {
            call(vm, page, "OnCellClicked", vec![Value::Object(Some(skill))])?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{G}CellRolledOver"), |c| {
        let Some(page) = c.this else { return Ok(Value::None) };
        let (b, t, n) = (arg_int(c, 0), arg_int(c, 1), arg_int(c, 2));
        for skill in cell_skills(c.vm, page, b, t, n)? {
            call(c.vm, page, "OnCellRolledOver", vec![Value::Object(Some(skill))])?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowClassMod.IsModifyingSkill", |c| {
        let (Some(item), Some(skill)) = (c.this, arg_obj(c, 0)) else { return Ok(Value::Bool(false)) };
        let (yes, amount) = is_modifying_skill(c.vm, item, skill)?;
        c.set_out(1, Value::Int(amount))?;
        Ok(Value::Bool(yes))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(i: u32) -> u32 {
        i
    }

    #[test]
    fn the_cell_map_keeps_one_cell_per_skill_in_order_and_clears_per_page() {
        let mut m = Maps::<u32>::default();
        m.put(r(1), r(10), Cell::at(0, 0, 1));
        m.put(r(1), r(11), Cell::at(0, 1, 0));
        m.put(r(1), r(10), Cell::at(0, 0, 2));
        m.put(r(2), r(10), Cell::at(-1, -1, -1));
        assert_eq!(m.get(r(1)).iter().map(|(s, c)| (*s, c.cell)).collect::<Vec<_>>(), vec![(r(10), 2), (r(11), 0)]);
        m.clear(r(1));
        assert!(m.get(r(1)).is_empty());
        assert_eq!(m.get(r(2)).len(), 1);
    }
}

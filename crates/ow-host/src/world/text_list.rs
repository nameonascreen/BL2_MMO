//! BL2_MMO fork (decision 2026-12-15-12; AI-assisted, Claude Code). The natives of `WillowGame.GFxTextListContainer`,
//! the scrolling text list behind the mission log, the challenge list, the mission-accept screen and the hash displays.
//!
//! **Read in the executable** (`Borderlands2.exe`, own words; the listings stay under ignored `local/analysis/`). The
//! container keeps its state in its script properties, which these natives read and write:
//! - `OneTimeArray`: one entry per `AddDataEntry` (`Text`, `Icon`, `IconOverride`, `TextColor`, `Data`);
//! - `SortableArray`: one entry per data entry (`bFiltered`, `OneTimeIdx`, `CategoryIdx`, `Data`), which the screens'
//!   own natives sort and give categories (`UpdateMissionTextList`, not here);
//! - `CategoryLabelsArray`: the category names in use;
//! - `TextEntries`: the rows as shown (`Kind` 0 a data entry, 1 a category heading; `ArrayIdx` into the one-time
//!   entries or the labels). An index outside it has kind 2.
//!
//! The rows are drawn by calling the movie's functions under the list definition's `FunctionPath`: `ClearAllEntries`,
//! `SetTextEntry(container, slot, text, icon)` for each visible row (slots count from 1), `MoveHighlightBar(container,
//! slot)` and `SetMoreBars(upName, up, downName, down)`. A data row's text is
//! `<font color='#rrggbb'>Text</font>` in its own colour, or the definition's `TextHighlightColor` on the highlighted row
//! while `bHighlightBarNormal` is set; its icon is `IconOverride` when set, else `Icon`. A category row's text is
//! `CategoryPrefix` + label + `CategoryPostfix`, its icon `CategoryIconLabel`. All UNVERIFIED in the running game.

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ruffle_core::external::Value as Ext;

use super::saves::{build_struct, prop_kind, read, struct_get, struct_set, write};

const C: &str = "WillowGame.GFxTextListContainer.";

/// Row kinds (`EArrayKind`): a data entry, a category heading, nothing.
const DATA: u8 = 0;
const CATEGORY: u8 = 1;
const NONE: u8 = 2;

fn int(vm: &Vm, o: ObjRef, name: &str) -> i32 {
    match read(vm, o, name) {
        Some(Value::Int(i)) => i,
        _ => 0,
    }
}

fn set_int(vm: &mut Vm, o: ObjRef, name: &str, v: i32) -> Result<(), VmError> {
    write(vm, o, name, Value::Int(v))
}

fn list(vm: &Vm, o: ObjRef, name: &str) -> Vec<Value> {
    match read(vm, o, name) {
        Some(Value::Array(a)) => a.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

fn set_list(vm: &mut Vm, o: ObjRef, name: &str, items: Vec<Value>) -> Result<(), VmError> {
    write(vm, o, name, Value::Array(std::rc::Rc::new(items)))
}

fn field_int(vm: &Vm, v: &Value, name: &str) -> i32 {
    match struct_get(vm, v, name) {
        Some(Value::Int(i)) => i,
        Some(Value::Byte(b)) => i32::from(b),
        _ => 0,
    }
}

fn field_str(vm: &Vm, v: &Value, name: &str) -> String {
    match struct_get(vm, v, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

fn field_obj(vm: &Vm, v: &Value, name: &str) -> Option<ObjRef> {
    match struct_get(vm, v, name) {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

fn obj(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name) {
        Some(Value::Object(x)) => x,
        _ => None,
    }
}

fn text(vm: &Vm, o: ObjRef, name: &str) -> String {
    match read(vm, o, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// The rows: (kind, array index).
fn rows(vm: &Vm, me: ObjRef) -> Vec<(u8, i32)> {
    list(vm, me, "TextEntries")
        .iter()
        .map(|r| (u8::try_from(field_int(vm, r, "Kind")).unwrap_or(NONE), field_int(vm, r, "ArrayIdx")))
        .collect()
}

/// `GetTextEntryKindAtIndex(i)`: the row's kind, 2 outside the rows.
fn kind_at(vm: &Vm, me: ObjRef, i: i32) -> u8 {
    let r = rows(vm, me);
    usize::try_from(i).ok().and_then(|i| r.get(i)).map_or(NONE, |(k, _)| *k)
}

/// The one-time entry a data row shows.
fn entry_at(vm: &Vm, me: ObjRef, i: i32) -> Option<Value> {
    let r = rows(vm, me);
    let (kind, idx) = *usize::try_from(i).ok().and_then(|i| r.get(i))?;
    if kind != DATA {
        return None;
    }
    list(vm, me, "OneTimeArray").get(usize::try_from(idx).ok()?).cloned()
}

/// `GetObjectAtIndex(i)`: a data row's `Data`, else None.
fn object_at(vm: &Vm, me: ObjRef, i: i32) -> Option<ObjRef> {
    entry_at(vm, me, i).and_then(|e| field_obj(vm, &e, "Data"))
}

/// `FindObjectIndex(o)`: the first data row whose entry's `Data` is `o`; -1 (also for None).
fn find(vm: &Vm, me: ObjRef, o: Option<ObjRef>) -> i32 {
    let Some(o) = o else { return -1 };
    let entries = list(vm, me, "OneTimeArray");
    for (i, (kind, idx)) in rows(vm, me).into_iter().enumerate() {
        if kind == DATA
            && let Some(e) = usize::try_from(idx).ok().and_then(|x| entries.get(x))
            && field_obj(vm, e, "Data") == Some(o)
        {
            return i32::try_from(i).unwrap_or(-1);
        }
    }
    -1
}

/// `GetTextEntryIndexOfFirstRealEntry()`: -1 with no data entry; 0 or 1 when that row is a data row; else -1.
fn first_real(vm: &Vm, me: ObjRef) -> i32 {
    if list(vm, me, "OneTimeArray").is_empty() {
        return -1;
    }
    if kind_at(vm, me, 0) == DATA {
        0
    } else if kind_at(vm, me, 1) == DATA {
        1
    } else {
        -1
    }
}

/// A colour (`Core.Object.Color`) as `rrggbb`.
fn hex(vm: &Vm, color: Option<Value>) -> String {
    let c = color.unwrap_or(Value::None);
    let b = |n: &str| u8::try_from(field_int(vm, &c, n)).unwrap_or(0);
    format!("{:02x}{:02x}{:02x}", b("R"), b("G"), b("B"))
}

/// The text and icon of row `i` (`GetTextAndIconAtIndex`; the highlight colour only on the highlighted row while
/// `bHighlightBarNormal`). None for a row of kind 2.
fn text_and_icon(vm: &Vm, me: ObjRef, i: i32) -> Option<(String, String)> {
    let r = rows(vm, me);
    let (kind, idx) = *usize::try_from(i).ok().and_then(|x| r.get(x))?;
    let def = obj(vm, me, "ListDef");
    let def_str = |n: &str| def.map(|d| text(vm, d, n)).unwrap_or_default();
    match kind {
        DATA => {
            let e = list(vm, me, "OneTimeArray").get(usize::try_from(idx).ok()?).cloned()?;
            let highlighted = i == int(vm, me, "HighlightedEntry") && matches!(read(vm, me, "bHighlightBarNormal"), Some(Value::Bool(true)));
            let color = if highlighted { def.and_then(|d| read(vm, d, "TextHighlightColor")) } else { struct_get(vm, &e, "TextColor") };
            let t = format!("<font color='#{}'>{}</font>", hex(vm, color), field_str(vm, &e, "Text"));
            let o = field_str(vm, &e, "IconOverride");
            let icon = if o.is_empty() { field_str(vm, &e, "Icon") } else { o };
            Some((t, icon))
        }
        CATEGORY => {
            let labels = list(vm, me, "CategoryLabelsArray");
            let label = match usize::try_from(idx).ok().and_then(|x| labels.get(x)) {
                Some(Value::Str(s)) => s.to_string(),
                _ => String::new(),
            };
            Some((format!("{}{label}{}", def_str("CategoryPrefix"), def_str("CategoryPostfix")), def_str("CategoryIconLabel")))
        }
        _ => None,
    }
}

/// Calls `FunctionPath` + `function` on the parent movie.
fn call(vm: &mut Vm, me: ObjRef, function: &str, args: Vec<Ext>) -> Result<(), VmError> {
    let (Some(movie), Some(def)) = (obj(vm, me, "ParentMovie"), obj(vm, me, "ListDef")) else { return Ok(()) };
    let path = format!("{}{function}", text(vm, def, "FunctionPath"));
    super::movies::invoke(vm, movie, &path, args)?;
    Ok(())
}

fn container_name(vm: &Vm, me: ObjRef) -> String {
    obj(vm, me, "ListDef").map(|d| text(vm, d, "ContainerName")).unwrap_or_default()
}

/// `SetMoreBars(bMoreUp, bMoreDown)`.
fn more_bars(vm: &mut Vm, me: ObjRef, up: bool, down: bool) -> Result<(), VmError> {
    let def = obj(vm, me, "ListDef");
    let (u, d) = def.map(|d| (text(vm, d, "MoreUpName"), text(vm, d, "MoreDownName"))).unwrap_or_default();
    call(vm, me, "SetMoreBars", vec![Ext::String(u), Ext::Bool(up), Ext::String(d), Ext::Bool(down)])
}

/// `UpdateTextEntries()`: the movie's rows cleared, then a highlighted category row moved off (down when it is the top
/// row, else up, and the bar placed again, which draws the rows), or each visible row written and the more-bars set.
pub(crate) fn update(vm: &mut Vm, me: ObjRef, depth: u8) -> Result<(), VmError> {
    let name = container_name(vm, me);
    call(vm, me, "ClearAllEntries", vec![Ext::String(name.clone())])?;
    let highlighted = int(vm, me, "HighlightedEntry");
    let top = int(vm, me, "IndexOfTopEntry");
    if kind_at(vm, me, highlighted) == CATEGORY {
        set_int(vm, me, "HighlightedEntry", if highlighted == top { highlighted + 1 } else { highlighted - 1 })?;
        // The executable recurses through PositionHighlightBar; a guard keeps a list of headings alone finite.
        if depth < 8 {
            return position(vm, me, depth + 1);
        }
        return Ok(());
    }
    let count = i32::try_from(rows(vm, me).len()).unwrap_or(0);
    let per_page = int(vm, me, "NumberEntriesPerPage");
    if count > 0 {
        let mut slot = 0;
        while slot < per_page && top + slot < count {
            let (t, icon) = text_and_icon(vm, me, top + slot).unwrap_or_default();
            call(vm, me, "SetTextEntry", vec![Ext::String(name.clone()), Ext::Number(f64::from(slot + 1)), Ext::String(t), Ext::String(icon)])?;
            slot += 1;
        }
    }
    more_bars(vm, me, top > 0, per_page + top < count)
}

/// `MoveHighlightBar(frame)`: the movie's bar moved to row slot `frame`, then the rows drawn.
fn move_bar(vm: &mut Vm, me: ObjRef, frame: i32, depth: u8) -> Result<(), VmError> {
    let name = container_name(vm, me);
    call(vm, me, "MoveHighlightBar", vec![Ext::String(name), Ext::Number(f64::from(frame))])?;
    update(vm, me, depth)
}

/// `PositionHighlightBar()`: an unset highlight (-1) becomes the first data row; one past the end the last row; the
/// top row follows it up; then the bar is moved to its slot.
fn position(vm: &mut Vm, me: ObjRef, depth: u8) -> Result<(), VmError> {
    let mut h = int(vm, me, "HighlightedEntry");
    if h == -1 {
        h = first_real(vm, me);
    }
    let count = i32::try_from(rows(vm, me).len()).unwrap_or(0);
    if count > 0 && count <= h {
        h = count - 1;
    }
    set_int(vm, me, "HighlightedEntry", h)?;
    let mut top = int(vm, me, "IndexOfTopEntry");
    if h < top {
        top = h;
        set_int(vm, me, "IndexOfTopEntry", top)?;
    }
    move_bar(vm, me, h - top + 1, depth)
}

/// Rebuilds the rows from the sortable entries (the executable's step after a screen sorts and categorizes them): the
/// labels emptied; for each entry not filtered, in order, a heading row when its category differs from the last one
/// and names one of `categories` (the label appended), then its data row; then the bar placed (which draws them).
pub(crate) fn rebuild_rows(vm: &mut Vm, me: ObjRef, categories: Option<&[String]>) -> Result<(), VmError> {
    let sortable = list(vm, me, "SortableArray");
    let Some(kind) = prop_kind(vm, me, "TextEntries") else { return Ok(()) };
    let mut labels: Vec<Value> = Vec::new();
    let mut out = Vec::new();
    let mut last = -1;
    for s in &sortable {
        if matches!(struct_get(vm, s, "bFiltered"), Some(Value::Bool(true))) {
            continue;
        }
        if let Some(names) = categories {
            let cat = field_int(vm, s, "CategoryIdx");
            if cat != last
                && let Some(label) = usize::try_from(cat).ok().and_then(|c| names.get(c))
            {
                last = cat;
                labels.push(Value::string(label));
                let idx = i32::try_from(labels.len()).unwrap_or(0) - 1;
                out.extend(build_struct(vm, &kind, &[("ArrayIdx", Value::Int(idx)), ("Kind", Value::Byte(CATEGORY))]));
            }
        }
        let one = field_int(vm, s, "OneTimeIdx");
        out.extend(build_struct(vm, &kind, &[("ArrayIdx", Value::Int(one)), ("Kind", Value::Byte(DATA))]));
    }
    set_list(vm, me, "CategoryLabelsArray", labels)?;
    set_list(vm, me, "TextEntries", out)?;
    position(vm, me, 0)
}

fn this(c: &NativeCall<'_>) -> Result<ObjRef, VmError> {
    c.this.ok_or_else(|| VmError::Script { function: "GFxTextListContainer".into(), message: "a native call without an object".into() })
}

fn int_arg(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        _ => 0,
    }
}

fn obj_arg(c: &NativeCall<'_>, i: usize) -> Option<ObjRef> {
    match c.arg(i) {
        Ok(Value::Object(o)) => *o,
        _ => None,
    }
}

fn str_arg(c: &NativeCall<'_>, i: usize) -> String {
    match c.arg(i) {
        Ok(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    if vm.find_function(&format!("{C}EmptyData")).is_err() {
        return Ok(());
    }
    // EmptyData(): every array emptied.
    bind_fn(vm, &format!("{C}EmptyData"), |c| {
        let me = this(c)?;
        for n in ["SortableArray", "OneTimeArray", "CategoryLabelsArray", "TextEntries"] {
            set_list(c.vm, me, n, Vec::new())?;
        }
        Ok(Value::None)
    })?;
    // AddDataEntry(Entry, LocalizedText, UnselectedTextColor, IconFrameLabel): a one-time entry (no icon override) and
    // a sortable entry pointing at it. The executable leaves the sortable entry's `bFiltered` and `CategoryIdx` as the
    // stack held them (a screen's sort sets the category); here they start at 0 and false (UNVERIFIED).
    bind_fn(vm, &format!("{C}AddDataEntry"), |c| {
        let me = this(c)?;
        let entry = obj_arg(c, 0);
        let (t, color, icon) = (str_arg(c, 1), c.arg(2).cloned().unwrap_or(Value::None), str_arg(c, 3));
        let (Some(ok), Some(sk)) = (prop_kind(c.vm, me, "OneTimeArray"), prop_kind(c.vm, me, "SortableArray")) else {
            return Ok(Value::None);
        };
        let mut once = list(c.vm, me, "OneTimeArray");
        let idx = i32::try_from(once.len()).unwrap_or(0);
        once.extend(build_struct(c.vm, &ok, &[
            ("Text", Value::string(&t)),
            ("Icon", Value::string(&icon)),
            ("IconOverride", Value::string("")),
            ("TextColor", color),
            ("Data", Value::Object(entry)),
        ]));
        set_list(c.vm, me, "OneTimeArray", once)?;
        let mut sortable = list(c.vm, me, "SortableArray");
        sortable.extend(build_struct(c.vm, &sk, &[("OneTimeIdx", Value::Int(idx)), ("Data", Value::Object(entry))]));
        set_list(c.vm, me, "SortableArray", sortable)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}GetHighlightedObject"), |c| {
        let me = this(c)?;
        let h = int(c.vm, me, "HighlightedEntry");
        Ok(Value::Object(object_at(c.vm, me, h)))
    })?;
    // GetHighlightedText(): the highlighted row's text as `GetTextAndIconAtIndex` makes it (its colour: the highlight
    // colour while `bHighlightBarNormal`, else the entry's own); "" for no row.
    bind_fn(vm, &format!("{C}GetHighlightedText"), |c| {
        let me = this(c)?;
        let h = int(c.vm, me, "HighlightedEntry");
        let t = match kind_at(c.vm, me, h) {
            DATA => {
                let e = entry_at(c.vm, me, h).unwrap_or(Value::None);
                let def = obj(c.vm, me, "ListDef");
                let normal = matches!(read(c.vm, me, "bHighlightBarNormal"), Some(Value::Bool(true)));
                let color = if normal { def.and_then(|d| read(c.vm, d, "TextHighlightColor")) } else { struct_get(c.vm, &e, "TextColor") };
                format!("<font color='#{}'>{}</font>", hex(c.vm, color), field_str(c.vm, &e, "Text"))
            }
            CATEGORY => text_and_icon(c.vm, me, h).map(|(t, _)| t).unwrap_or_default(),
            _ => String::new(),
        };
        Ok(Value::string(&t))
    })?;
    bind_fn(vm, &format!("{C}PositionHighlightBar"), |c| {
        let me = this(c)?;
        position(c.vm, me, 0)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}FindObjectIndex"), |c| {
        let me = this(c)?;
        Ok(Value::Int(find(c.vm, me, obj_arg(c, 0))))
    })?;
    // SetObjectHighlighted(o): its row highlighted and scrolled into the page, the bar placed again.
    bind_fn(vm, &format!("{C}SetObjectHighlighted"), |c| {
        let me = this(c)?;
        let i = find(c.vm, me, obj_arg(c, 0));
        if i >= 0 {
            set_int(c.vm, me, "HighlightedEntry", i)?;
            let mut top = int(c.vm, me, "IndexOfTopEntry");
            if i < top {
                top = i;
            }
            let per_page = int(c.vm, me, "NumberEntriesPerPage");
            if per_page <= i - top {
                top = i - per_page + 1;
            }
            set_int(c.vm, me, "IndexOfTopEntry", top)?;
            position(c.vm, me, 0)?;
        }
        Ok(Value::None)
    })?;
    // SetIconOverrideFor(o, icon): every one-time entry of `o` gets the override, then the rows are drawn again.
    bind_fn(vm, &format!("{C}SetIconOverrideFor"), |c| {
        let me = this(c)?;
        let (o, icon) = (obj_arg(c, 0), str_arg(c, 1));
        let once: Vec<Value> = list(c.vm, me, "OneTimeArray")
            .into_iter()
            .map(|e| if field_obj(c.vm, &e, "Data") == o { struct_set(c.vm, &e, "IconOverride", Value::string(&icon)) } else { e })
            .collect();
        set_list(c.vm, me, "OneTimeArray", once)?;
        update(c.vm, me, 0)?;
        Ok(Value::None)
    })?;
    // RemoveObject(o): the sortable entries of `o` removed. The executable steps on after each removal, so of two
    // entries of `o` next to each other the second stays; kept. The rows are not rebuilt.
    bind_fn(vm, &format!("{C}RemoveObject"), |c| {
        let me = this(c)?;
        let o = obj_arg(c, 0);
        let mut s = list(c.vm, me, "SortableArray");
        let mut i = 0;
        while i < s.len() {
            if field_obj(c.vm, &s[i], "Data") == o {
                s.remove(i);
            }
            i += 1;
        }
        set_list(c.vm, me, "SortableArray", s)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}GetObjectAtIndex"), |c| {
        let me = this(c)?;
        Ok(Value::Object(object_at(c.vm, me, int_arg(c, 0))))
    })?;
    bind_fn(vm, &format!("{C}GetTextEntryKindAtIndex"), |c| {
        let me = this(c)?;
        Ok(Value::Byte(kind_at(c.vm, me, int_arg(c, 0))))
    })?;
    bind_fn(vm, &format!("{C}GetTextAndIconAtIndex"), |c| {
        let me = this(c)?;
        match text_and_icon(c.vm, me, int_arg(c, 0)) {
            Some((t, icon)) => {
                c.set_out(1, Value::string(&t))?;
                c.set_out(2, Value::string(&icon))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind_fn(vm, &format!("{C}GetTextEntryIndexOfFirstRealEntry"), |c| {
        let me = this(c)?;
        Ok(Value::Int(first_real(c.vm, me)))
    })?;
    bind_fn(vm, &format!("{C}MoveHighlightBar"), |c| {
        let me = this(c)?;
        move_bar(c.vm, me, int_arg(c, 0), 0)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}UpdateTextEntries"), |c| {
        let me = this(c)?;
        update(c.vm, me, 0)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}SetMoreBars"), |c| {
        let me = this(c)?;
        let b = |i: usize| matches!(c.arg(i), Ok(Value::Bool(true)));
        let (up, down) = (b(0), b(1));
        more_bars(c.vm, me, up, down)?;
        Ok(Value::None)
    })?;
    // GetIndexOfPreviousCategory(): above the highlight, the second heading row found (the first is the highlight's
    // own category); -1.
    bind_fn(vm, &format!("{C}GetIndexOfPreviousCategory"), |c| {
        let me = this(c)?;
        let mut i = int(c.vm, me, "HighlightedEntry");
        let mut skipped = false;
        loop {
            i -= 1;
            if i < 0 {
                return Ok(Value::Int(-1));
            }
            if kind_at(c.vm, me, i) == CATEGORY {
                if skipped {
                    return Ok(Value::Int(i));
                }
                skipped = true;
            }
        }
    })?;
    // GetIndexOfNextCategory(): the first heading row below the highlight; -1.
    bind_fn(vm, &format!("{C}GetIndexOfNextCategory"), |c| {
        let me = this(c)?;
        let count = i32::try_from(rows(c.vm, me).len()).unwrap_or(0);
        let mut i = int(c.vm, me, "HighlightedEntry") + 1;
        while i < count {
            if kind_at(c.vm, me, i) == CATEGORY {
                return Ok(Value::Int(i));
            }
            i += 1;
        }
        Ok(Value::Int(-1))
    })?;
    bind_fn(vm, "WillowGame.StatusMenuExGFxMovie.UpdateMissionTextList", |c| {
        let me = this(c)?;
        update_mission_text_list(c.vm, me)?;
        Ok(Value::None)
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// StatusMenuExGFxMovie.UpdateMissionTextList (decision 2026-12-15-12), read in the executable (own words):
// the movie's `MissionCategories` emptied; the mission log list's sortable entries sorted and given categories by the
// movie's `MissionSortType`; then the rows rebuilt with `MissionCategories` as the labels (`rebuild_rows`).
//
// A mission's (status, filtered, blocked) is its entry in the movie's `ClientMissions` (`WorldMissions` while
// `bShowWorldMissions`), its `MissionStatus`, `bIsFiltered` and `bIsBlocked`. A mission not listed there is status 0,
// not blocked; its filtered flag the executable asks the controller for through a call not read, taken as false
// (UNVERIFIED). Comparisons put an entry with no mission after one with one.
//
// Keys:
// - rank: Complete 3, else filtered 2, else blocked 1, else 0, ascending;
// - status order: ReadyToTurnIn, RequiredObjectivesComplete, Active, NotStarted, then the rest;
// - region: the mission's place (below), compared without case, ascending;
// - plot: plot-critical missions of the base game first, then plot-critical DLC ones, then the rest; then
//   `MissionNumber` ascending.
//
// Sort types (`GetSortString`): 0 region (rank, region, status order; categories: completed, filtered, blocked, else
// the region's name), 1 status (rank, status order; categories: completed, filtered, blocked, else accepted for
// Active and RequiredObjectivesComplete, ready, undiscovered for NotStarted, failed), 3 all (plot; categories story or
// optional missions). Decision 2026-12-17-02: 2 difficulty (rank, the mission's game stage, status order;
// categories: the shared three, else by the stage minus the player's level against the globals' `LevelDifference_*`
// floors, from Impossible down to Trivial) and 4 expansion (rank, the expansion's `ContentDisplayName` compared
// without case, "" for the base game, status order; categories: the shared three, else that name, else
// `[Lobby] NewGameArea` of WillowMenu for the base game).
//
// A mission's place: its `TravelStation` must be set. By its tracker record's status: NotStarted, Failed: the
// travel station; ReadyToTurnIn and Complete: the turn-in station, else as Active; Active and
// RequiredObjectivesComplete: the travel station, then each objective set of the chain from `InitialObjectiveSet`
// (through `NextSet`) up to and including the record's `ActiveObjectiveSet` that has a `StationOverride` replaces it.
// The station's `StationLevelName` is looked up in the globals' level dependency list (`PersistentMap`); the place is
// that entry's `LevelName`, "" when none. Sorting ties keep the list order here (the executable's sort is not
// stable: UNVERIFIED).
// ---------------------------------------------------------------------------------------------------------------------

/// (status, filtered, blocked) of `mission` as the movie lists it.
fn eligibility(vm: &Vm, movie: ObjRef, mission: ObjRef) -> (u8, bool, bool) {
    let world = matches!(read(vm, movie, "bShowWorldMissions"), Some(Value::Bool(true)));
    let set = list(vm, movie, if world { "WorldMissions" } else { "ClientMissions" });
    for e in &set {
        if field_obj(vm, e, "MissionDef") == Some(mission) {
            let status = u8::try_from(field_int(vm, e, "MissionStatus")).unwrap_or(0);
            let b = |n: &str| matches!(struct_get(vm, e, n), Some(Value::Bool(true)));
            return (status, b("bIsFiltered"), b("bIsBlocked"));
        }
    }
    (0, false, false)
}

fn rank(vm: &Vm, movie: ObjRef, mission: ObjRef) -> i32 {
    let (status, filtered, blocked) = eligibility(vm, movie, mission);
    if status == 4 {
        3
    } else if filtered {
        2
    } else {
        i32::from(blocked)
    }
}

fn status_order(vm: &Vm, movie: ObjRef, mission: ObjRef) -> i32 {
    match eligibility(vm, movie, mission).0 {
        3 => 0,
        2 => 1,
        1 => 2,
        0 => 3,
        _ => 4,
    }
}

fn plot_rank(vm: &Vm, mission: ObjRef) -> i32 {
    if !matches!(read(vm, mission, "bPlotCritical"), Some(Value::Bool(true))) {
        return 0;
    }
    if obj(vm, mission, "DlcExpansion").is_some() { 1 } else { 2 }
}

/// The world's mission tracker (`WorldInfo.GRI.MissionTracker`).
fn tracker(vm: &Vm) -> Option<ObjRef> {
    let wi = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.world_info()?;
    let gri = obj(vm, wi, "GRI")?;
    obj(vm, gri, "MissionTracker")
}

/// The level dependency list's `PersistentMap` -> `LevelName`.
pub(crate) fn level_names(vm: &mut Vm) -> Vec<(String, String)> {
    let Ok(f) = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals") else { return Vec::new() };
    let Ok(r) = vm.call(f, None, Vec::new()) else { return Vec::new() };
    let Value::Object(Some(globals)) = r.ret else { return Vec::new() };
    let Ok(f) = vm.find_function("WillowGame.WillowGlobals.GetLevelDependencyList") else { return Vec::new() };
    let Ok(r) = vm.call(f, Some(globals), Vec::new()) else { return Vec::new() };
    let Value::Object(Some(levels)) = r.ret else { return Vec::new() };
    let _ = vm.defs.ensure_loaded(&mut vm.space, levels);
    list(vm, levels, "LevelList")
        .iter()
        .filter_map(|e| match struct_get(vm, e, "PersistentMap") {
            Some(Value::Name(n)) => Some((vm.space.names.text(n).to_string(), field_str(vm, e, "LevelName"))),
            _ => None,
        })
        .collect()
}

fn station_level(vm: &mut Vm, station: ObjRef) -> Option<String> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, station);
    match read(vm, station, "StationLevelName") {
        Some(Value::Name(n)) => Some(vm.space.names.text(n).to_string()),
        _ => None,
    }
}

/// The mission's place (the level name of the station the module notes pick), "" when none.
fn region(vm: &mut Vm, mission: ObjRef, levels: &[(String, String)]) -> String {
    let _ = vm.defs.ensure_loaded(&mut vm.space, mission);
    let Some(travel) = obj(vm, mission, "TravelStation") else { return String::new() };
    let record = tracker(vm).and_then(|t| match read(vm, t, "MissionList") {
        Some(Value::Array(l)) => l.iter().find(|r| field_obj(vm, r, "MissionDef") == Some(mission)).cloned(),
        _ => None,
    });
    let (status, active) = match &record {
        Some(r) => (u8::try_from(field_int(vm, r, "Status")).unwrap_or(0), field_obj(vm, r, "ActiveObjectiveSet")),
        None => (0, None),
    };
    let mut station = Some(travel);
    let along_chain = |vm: &mut Vm, station: &mut Option<ObjRef>| {
        if active.is_none() {
            return;
        }
        let mut set = obj(vm, mission, "InitialObjectiveSet");
        let mut seen = 0;
        while let Some(s) = set {
            let _ = vm.defs.ensure_loaded(&mut vm.space, s);
            if let Some(o) = obj(vm, s, "StationOverride") {
                *station = Some(o);
            }
            seen += 1;
            if Some(s) == active || seen > 64 {
                break;
            }
            set = obj(vm, s, "NextSet");
        }
    };
    match status {
        3 | 4 => match obj(vm, mission, "TurnInStation") {
            Some(t) => station = Some(t),
            None => along_chain(vm, &mut station),
        },
        1 | 2 => along_chain(vm, &mut station),
        0 | 5 => {}
        _ => station = None,
    }
    let Some(level) = station.and_then(|s| station_level(vm, s)) else { return String::new() };
    levels.iter().find(|(m, _)| m.eq_ignore_ascii_case(&level)).map(|(_, n)| n.clone()).unwrap_or_default()
}

/// The mission's expansion name (`DlcExpansion.ContentDisplayName`), "" for the base game.
fn dlc_name(vm: &mut Vm, mission: ObjRef) -> String {
    let Some(dlc) = obj(vm, mission, "DlcExpansion") else { return String::new() };
    let _ = vm.defs.ensure_loaded(&mut vm.space, dlc);
    field_str_of(vm, dlc, "ContentDisplayName")
}

fn field_str_of(vm: &Vm, o: ObjRef, name: &str) -> String {
    match read(vm, o, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// The difficulty label key for a mission `diff` levels above the player (the globals' `LevelDifference_*` floors).
fn difficulty_key(vm: &mut Vm, diff: i32) -> &'static str {
    let globals = vm
        .service::<ow_world::query::WorldQuery>()
        .and_then(|q| q.try_borrow().ok().and_then(|q| q.globals()))
        .and_then(|g| obj(vm, g, "TheGlobalsDefinition"));
    let floor = |vm: &Vm, name: &str| -> i32 {
        globals.and_then(|g| match read(vm, g, name) {
            Some(Value::Int(n)) => Some(n),
            _ => None,
        })
        .unwrap_or(i32::MAX)
    };
    if diff >= floor(vm, "LevelDifference_Impossible") {
        "mlogdifficultyimpossible"
    } else if diff >= floor(vm, "LevelDifference_Hard") {
        "mlogdifficultyhard"
    } else if diff >= floor(vm, "LevelDifference_Tough") {
        "mlogdifficultytough"
    } else if diff >= floor(vm, "LevelDifference_Normal") {
        "mlogdifficultynormal"
    } else {
        "mlogdifficultytrivial"
    }
}

fn label(vm: &mut Vm, key: &str) -> String {
    vm.service::<ow_world::world::localize::Localization>()
        .and_then(|l| l.borrow().raw("CategoryLabels", key, "WillowGame"))
        .unwrap_or_default()
}

/// `MissionCategories`' index of `name`, added when missing (compared without case).
fn category(names: &mut Vec<String>, name: String) -> i32 {
    if let Some(i) = names.iter().position(|n| n.eq_ignore_ascii_case(&name)) {
        return i32::try_from(i).unwrap_or(-1);
    }
    names.push(name);
    i32::try_from(names.len()).unwrap_or(0) - 1
}

/// The completed / filtered / blocked categories shared by sort types 0 and 1; None for none of them.
fn shared_category(vm: &mut Vm, movie: ObjRef, mission: ObjRef, names: &mut Vec<String>) -> Option<i32> {
    let (status, filtered, blocked) = eligibility(vm, movie, mission);
    let key = if status == 4 {
        "mlogcompleted"
    } else if filtered {
        "mlogfiltered"
    } else if blocked {
        "mlogblocked"
    } else {
        return None;
    };
    let l = label(vm, key);
    Some(category(names, l))
}

pub(crate) fn update_mission_text_list(vm: &mut Vm, movie: ObjRef) -> Result<(), VmError> {
    let Some(container) = obj(vm, movie, "MissionLogTextList") else { return Ok(()) };
    let sort = match read(vm, movie, "MissionSortType") {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    if sort > 4 {
        return Err(ow_core::NotYet::not_read(
            format!("StatusMenuExGFxMovie.UpdateMissionTextList sort type {sort}"),
            "docs/decisions/2026-12/2026-12-17-02",
        )
        .into());
    }
    if std::env::var_os("OW_MISSION_LOG_TRACE").is_some() {
        let world = matches!(read(vm, movie, "bShowWorldMissions"), Some(Value::Bool(true)));
        let set = list(vm, movie, if world { "WorldMissions" } else { "ClientMissions" });
        let mut hist = std::collections::BTreeMap::new();
        for e in &set {
            *hist.entry(field_int(vm, e, "MissionStatus")).or_insert(0) += 1;
        }
        eprintln!("mission log: world view {world}, {} listed by status {hist:?}, {} sortable entries", set.len(), list(vm, container, "SortableArray").len());
    }
    let mut names: Vec<String> = Vec::new();
    let mut entries = list(vm, container, "SortableArray");
    let mission_of = |vm: &mut Vm, e: &Value| {
        let m = field_obj(vm, e, "Data");
        if let Some(m) = m {
            let _ = vm.defs.ensure_loaded(&mut vm.space, m);
        }
        m
    };
    let levels = if sort == 0 { level_names(vm) } else { Vec::new() };
    let player_level = obj(vm, movie, "WPCOwner")
        .and_then(|pc| obj(vm, pc, "PlayerReplicationInfo"))
        .map_or(0, |pri| match read(vm, pri, "ExpLevel") {
            Some(Value::Int(n)) => n,
            _ => 0,
        });
    // The keys of each entry, computed once (the comparisons read the same data each time).
    let mut keyed: Vec<(Value, Option<ObjRef>, [i32; 3], String)> = Vec::new();
    for e in entries.drain(..) {
        let m = mission_of(vm, &e);
        let (k, place) = match m {
            Some(m) => match sort {
                0 => ([rank(vm, movie, m), 0, status_order(vm, movie, m)], region(vm, m, &levels)),
                1 => ([rank(vm, movie, m), status_order(vm, movie, m), 0], String::new()),
                2 => {
                    let stage = super::mission_rewards::game_stage(vm, m)?;
                    ([rank(vm, movie, m), stage, status_order(vm, movie, m)], String::new())
                }
                4 => ([rank(vm, movie, m), 0, status_order(vm, movie, m)], dlc_name(vm, m)),
                _ => {
                    let number = match read(vm, m, "MissionNumber") {
                        Some(Value::Int(n)) => n,
                        _ => 0,
                    };
                    ([-plot_rank(vm, m), number, 0], String::new())
                }
            },
            None => ([0; 3], String::new()),
        };
        keyed.push((e, m, k, place));
    }
    keyed.sort_by(|a, b| match (a.1, b.1) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        _ => a.2[0]
            .cmp(&b.2[0])
            .then_with(|| a.3.to_lowercase().cmp(&b.3.to_lowercase()))
            .then_with(|| a.2[1].cmp(&b.2[1]))
            .then_with(|| a.2[2].cmp(&b.2[2])),
    });
    let mut out = Vec::with_capacity(keyed.len());
    for (e, m, _, place) in keyed {
        let cat = match m {
            None => -1,
            Some(m) => match sort {
                0 => match shared_category(vm, movie, m, &mut names) {
                    Some(c) => c,
                    None if !place.is_empty() => category(&mut names, place),
                    None => -1,
                },
                1 => match shared_category(vm, movie, m, &mut names) {
                    Some(c) => c,
                    None => {
                        let key = match eligibility(vm, movie, m).0 {
                            1 | 2 => Some("mlogaccepted"),
                            3 => Some("mlogready"),
                            0 => Some("mlogundiscovered"),
                            5 => Some("mlogfailed"),
                            _ => None,
                        };
                        match key {
                            Some(k) => {
                                let l = label(vm, k);
                                category(&mut names, l)
                            }
                            None => -1,
                        }
                    }
                },
                2 => match shared_category(vm, movie, m, &mut names) {
                    Some(c) => c,
                    None => {
                        let diff = super::mission_rewards::game_stage(vm, m)? - player_level;
                        let key = difficulty_key(vm, diff);
                        let l = label(vm, key);
                        category(&mut names, l)
                    }
                },
                4 => match shared_category(vm, movie, m, &mut names) {
                    Some(c) => c,
                    None if !place.is_empty() => category(&mut names, place),
                    None => {
                        let l = vm
                            .service::<ow_world::world::localize::Localization>()
                            .and_then(|l| l.borrow().raw("Lobby", "NewGameArea", "WillowMenu"))
                            .unwrap_or_default();
                        category(&mut names, l)
                    }
                },
                _ => {
                    let key = if matches!(read(vm, m, "bPlotCritical"), Some(Value::Bool(true))) { "mlogstorymissions" } else { "mlogoptionalmissions" };
                    let l = label(vm, key);
                    category(&mut names, l)
                }
            },
        };
        out.push(struct_set(vm, &e, "CategoryIdx", Value::Int(cat)));
    }
    set_list(vm, container, "SortableArray", out)?;
    set_list(vm, movie, "MissionCategories", names.iter().map(|n| Value::string(n)).collect())?;
    rebuild_rows(vm, container, Some(&names))
}

#[cfg(test)]
mod tests {
    use super::category;

    #[test]
    fn categories_are_added_once_without_case() {
        let mut names = Vec::new();
        assert_eq!(category(&mut names, "Region A".into()), 0);
        assert_eq!(category(&mut names, "Region B".into()), 1);
        assert_eq!(category(&mut names, "REGION a".into()), 0);
        assert_eq!(names, vec!["Region A".to_string(), "Region B".to_string()]);
    }
}

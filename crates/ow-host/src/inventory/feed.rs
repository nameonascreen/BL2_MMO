//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). What the host writes into the game's open StatusMenu movie:
//! the selected item's card from the fork's loadout, and where the equipped cells are, for the 3D thumbnails.
//!
//! **Why the host writes at all.** In the game the StatusMenu's script fills the card and the cells from the inventory
//! manager's items (`PrepareListOfAllInventory`, `InitCellData`, the item card's natives). The fork's world holds no
//! items (the loadout is the play thread's, and the save's serials are not decoded), so the script finds none; the
//! card the movie shows is written here instead, through the movie's own ActionScript card functions.
//!
//! **Ported from upstream BL2_ReBased** (MIT) `9b067ee6` (INV3), `4e8f96b6` (VP-INV1), `eb49a1c5` (P1) and `eeec438b`
//! (P2), `crates/ow-host/src/inventory_movie.rs` (its header: "AI-assisted (Antigravity / Gemini 4 Neon)"): the card
//! clips and functions it found in the movie (`inventory.mainCard` with `SetVisible_`, `SetBackgroundStyle`,
//! `SetTitle(manufacturer, title, colour, type icon, element, equipped)`, `TurnOffAllTopStats`,
//! `SetTopStat(index, label, value, arrow, aux, icon)`, `SetLevelRequirement`) and the equipped cells
//! (`inventory.equippedPanel.cell1` to `cell4`). Upstream's own movie driver (its boot, frame stepping, 1.09
//! composition scale, 11-degree tilt, panel placement, gold band, backpack rows, hit boxes and keys) is not taken: in
//! the fork the game's script opens the movie, places its panels and takes its keys. All of it is **UNVERIFIED**
//! against the running game.
//!
//! **Cells.** Each tick while the movie is open, the equipped cells' bounds (the cells' own `thumbnail` clips are empty
//! here and have no bounds) in stage pixels (`getBounds(_level0)`) are
//! read back and published ([`cell_rects`]); the play drawer draws each slot's thumbnail there.

use std::sync::Mutex;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ruffle_core::external::Value as Ext;

use super::model::{self, Inventory};

/// The movie's root clip of the inventory screen.
pub const INVENTORY: &str = "_level1.inventory";
/// The selected item's card.
pub const MAIN_CARD: &str = "_level1.inventory.mainCard";
/// The equipped weapon cells, quick slots 1 to 4.
pub const CELLS: [&str; 4] = [
    "_level1.inventory.equippedPanel.cell1",
    "_level1.inventory.equippedPanel.cell2",
    "_level1.inventory.equippedPanel.cell3",
    "_level1.inventory.equippedPanel.cell4",
];

/// A cell's rectangle in the movies' stage (x, y, width, height), px.
pub type Rect = [f32; 4];

static CELL_RECTS: Mutex<Vec<(u8, Rect)>> = Mutex::new(Vec::new());

/// The equipped cells' stage rectangles at the last tick the movie was open, by quick slot; empty when closed.
pub fn cell_rects() -> Vec<(u8, Rect)> {
    CELL_RECTS.lock().map(|g| g.clone()).unwrap_or_default()
}

fn publish_rects(r: Vec<(u8, Rect)>) {
    if let Ok(mut g) = CELL_RECTS.lock() {
        *g = r;
    }
}

/// Clears the published cells (the movie closed).
pub fn closed() {
    publish_rects(Vec::new());
    publish_backpack(Vec::new()); // Lane R11-INVENTORY
}

/// Lane R11-INVENTORY: the backpack list's visible cells (stage rectangle, the listed weapon's identity), from the last
/// tick the movie was open.
static BACKPACK_RECTS: Mutex<Vec<(Rect, String)>> = Mutex::new(Vec::new());

/// Lane R11-INVENTORY: the backpack cells that show a weapon, with its identity (`world_items::key_of_weapon`).
pub fn backpack_rects() -> Vec<(Rect, String)> {
    BACKPACK_RECTS.lock().map(|g| g.clone()).unwrap_or_default()
}

/// BL2_MMO fork: each listed weapon's [`super::world_items::GunSpec`], by its identity (for the gun-only thumbnails).
static GUN_SPECS: Mutex<Vec<(String, super::world_items::GunSpec)>> = Mutex::new(Vec::new());

/// The gun description published for weapon identity `key`, if any.
pub fn gun_spec(key: &str) -> Option<super::world_items::GunSpec> {
    GUN_SPECS.lock().ok()?.iter().find(|(k, _)| k == key).map(|(_, s)| s.clone())
}

fn remember_spec(key: &str, spec: super::world_items::GunSpec) {
    if let Ok(mut g) = GUN_SPECS.lock()
        && !g.iter().any(|(k, _)| k == key)
    {
        g.push((key.to_string(), spec));
    }
}

fn publish_backpack(r: Vec<(Rect, String)>) {
    if let Ok(mut g) = BACKPACK_RECTS.lock() {
        *g = r;
    }
}

/// The renderers the backpack list keeps (`InventoryListPanelGFxObject.InventoryCellsData` is sized 8 by the panel's
/// `Init`, and `extOnNewBackpackRenderer` reads `container.mainRenderer<N>` below 8).
const BACKPACK_RENDERERS: usize = 8;

fn bounds(vm: &mut Vm, movie: ObjRef, target: &str) -> Option<Rect> {
    let call = vec![
        Ext::String(target.into()),
        Ext::String("apply".into()),
        Ext::String("getBounds".into()),
        Ext::List(vec![Ext::String("\u{1}_level0".into())]),
    ];
    let Ok(Some(Ext::Object(b))) = crate::world::movies::call_movie(vm, movie, call) else { return None };
    let f = |k: &str| number(b.get(k)).map(|v| v as f32);
    let (x0, y0, x1, y1) = (f("xMin")?, f("yMin")?, f("xMax")?, f("yMax")?);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// Lane R11-INVENTORY: the backpack cells' rectangles and weapons. The game draws each backpack cell's item into a
/// render texture the cell's `thumbnail` clip shows (`PrepareCell` attaches the linkage `exportbp<N>`, the script's
/// `extOnNewBackpackRenderer` binds it with `SetExternalTexture` and `GearboxRenderTextureManager.SetThumbnailMesh`;
/// both natives, not read). The fork has no render-texture path into the movie (Ruffle), so the host lays its own 3D
/// thumbnails over the cells as it does for the equipped ones. Which item a renderer shows: the script's
/// `InventoryCellsData[N].Inv` when `SetRendererInfo` wrote it, else the listed thing at the renderer's index (an
/// unscrolled list's order; UNVERIFIED once scrolled). Only weapons get one (the fork has no item thumbnail renderer).
pub(crate) fn backpack_cells(vm: &mut Vm, counts: &mut dyn FnMut(String)) {
    backpack_cells_with(vm, Vec::new(), counts);
}

/// [`backpack_cells`] with `extra` keyed cells published beside the lists' (the equipped gear's).
fn backpack_cells_with(vm: &mut Vm, extra: Vec<(Rect, String)>, counts: &mut dyn FnMut(String)) {
    let mut out = extra;
    let weapon = vm.space.classes.by_path("WillowGame.WillowWeapon");
    for (panel, things) in super::list::listed(vm) {
        let Some((owner, path)) = crate::world::movies::wrapper_target(vm, panel) else { continue };
        // BL2_MMO fork (decision 2026-12-11-18): a panel the movie does not draw (it or a parent hidden or fully
        // transparent: the shop movie keeps a second, hidden copy of its panels) gets no thumbnails.
        if !drawn(vm, owner, &path) {
            continue;
        }
        let cells = super::world_items::read(vm, panel, "InventoryCellsData");
        let cells: Vec<Value> = match cells {
            Some(Value::Array(a)) => a.iter().cloned().collect(),
            _ => Vec::new(),
        };
        for i in 0..BACKPACK_RENDERERS {
            let renderer = format!("{path}.list.container.mainRenderer{i}");
            if matches!(get(vm, owner, &renderer, "_visible"), Some(Ext::Bool(false)) | None) {
                continue;
            }
            let from_cells = cells.get(i).and_then(|c| super::world_items::field(vm, c, "Inv")).and_then(|v| match v {
                Value::Object(o) => o,
                _ => None,
            });
            let Some(thing) = from_cells.or_else(|| things.get(i).copied()) else { continue };
            let is_weapon = weapon.zip(vm.space.heap.get(thing).ok().map(|x| x.class)).is_some_and(|(w, c)| vm.space.classes.is_child_of(c, w));
            // BL2_MMO fork (decision 2026-12-11-19): an item that is not a weapon is drawn from its own static mesh
            // (`WillowItem.Mesh`, as a dropped pickup's), keyed `mesh:<path>`.
            let item_mesh = (!is_weapon).then(|| item_static_mesh(vm, thing)).flatten();
            if let Some(mesh) = item_mesh {
                let rect = bounds(vm, owner, &format!("{renderer}.cell.thumbnail")).or_else(|| bounds(vm, owner, &format!("{renderer}.cell")));
                if let Some(r) = rect {
                    let args = vec![Ext::String(format!("{renderer}.cell.thumbnail")), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(false)];
                    let _ = crate::world::movies::call_movie(vm, owner, args);
                    out.push((r, format!("mesh:{mesh}")));
                    continue;
                }
            } else if !is_weapon
                && let Some(spec) = super::world_items::spec_of_item(vm, thing)
            {
                // BL2_MMO fork (decision 2026-12-12-09): a composite item (a shield, a grenade mod...) drawn from its
                // gestalt mesh as a gun is, keyed by its definition and parts.
                let rect = bounds(vm, owner, &format!("{renderer}.cell.thumbnail")).or_else(|| bounds(vm, owner, &format!("{renderer}.cell")));
                if let Some(r) = rect {
                    let key = format!("item|{}|{}", spec.weapon_type, spec.parts.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>().join("|"));
                    remember_spec(&key, spec);
                    let args = vec![Ext::String(format!("{renderer}.cell.thumbnail")), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(false)];
                    let _ = crate::world::movies::call_movie(vm, owner, args);
                    out.push((r, key));
                    continue;
                }
            } else if !is_weapon {
                counts("listed item with no static mesh (no thumbnail)".into());
            }
            if !is_weapon {
                // BL2_MMO fork: no host thumbnail here, so the movie's own placeholder stays (see below).
                let args = vec![Ext::String(format!("{renderer}.cell.thumbnail")), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(true)];
                let _ = crate::world::movies::call_movie(vm, owner, args);
                continue;
            }
            let Some(key) = super::world_items::key_of_weapon(vm, thing) else { continue };
            if let Some(spec) = super::world_items::spec_of_weapon(vm, thing) {
                remember_spec(&key, spec); // BL2_MMO fork: for a gun-only thumbnail
            }
            let rect = bounds(vm, owner, &format!("{renderer}.cell.thumbnail")).or_else(|| bounds(vm, owner, &format!("{renderer}.cell")));
            if std::env::var_os("OW_CELL_TRACE").is_some() {
                eprintln!("cell {path} #{i} {rect:?} {key:.60}");
            }
            match rect {
                Some(r) => {
                    // BL2_MMO fork (decision 2026-12-11-18): the cell's `thumbnail` clip holds the movie's placeholder
                    // ("(OFFLINE)") for the picture the game supplies by render texture; where the host lays its own
                    // thumbnail over the cell, the placeholder is hidden (it showed through).
                    let clip = format!("{renderer}.cell.thumbnail");
                    let args = vec![Ext::String(clip), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(false)];
                    let _ = crate::world::movies::call_movie(vm, owner, args);
                    out.push((r, key));
                }
                None => counts(format!("backpack renderer {i} bounds not read")),
            }
        }
    }
    item_of_the_day(vm, &mut out, counts);
    if !out.is_empty() {
        counts(format!("backpack weapon cells laid out: {}", out.len()));
    }
    publish_backpack(out);
}

/// BL2_MMO fork (decision 2026-12-18-14): the vending machine's Item of the Day. `ItemOfTheDayPanelGFxObject.
/// SetItemOfTheDayItem` points the render texture manager's thumbnail at the featured item (`SetThumbnailMesh`,
/// native, not read) and the panel's `cell.thumbnail` clip shows that texture. As for the list cells, the host lays its
/// own thumbnail over that clip instead: the movie's `ItemOfTheDayData.Item` drawn as a gun (a weapon), from its
/// gestalt mesh (a composite item) or from its static mesh. UNVERIFIED: framing and lighting are the host's.
fn item_of_the_day(vm: &mut Vm, out: &mut Vec<(Rect, String)>, counts: &mut dyn FnMut(String)) {
    let Some(vending) = vm.space.classes.by_path("WillowGame.VendingMachineExGFxMovie") else { return };
    let weapon = vm.space.classes.by_path("WillowGame.WillowWeapon");
    let mut movies: Vec<ObjRef> = super::list::listed(vm).into_iter().filter_map(|(panel, _)| crate::world::movies::wrapper_target(vm, panel).map(|(m, _)| m)).collect();
    movies.dedup();
    for provider in movies {
        let Ok(class) = vm.space.heap.get(provider).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, vending) {
            continue;
        }
        let Some(Value::Object(Some(panel))) = super::world_items::read(vm, provider, "ItemOfTheDayPanel") else { continue };
        let item = super::world_items::read(vm, provider, "ItemOfTheDayData")
            .and_then(|d| super::world_items::field(vm, &d, "Item"))
            .and_then(|v| match v {
                Value::Object(o) => o,
                _ => None,
            });
        let Some(thing) = item else { continue };
        let Some((owner, path)) = crate::world::movies::wrapper_target(vm, panel) else { continue };
        if !drawn(vm, owner, &path) {
            continue;
        }
        let clip = format!("{path}.cell.thumbnail");
        let Some(rect) = bounds(vm, owner, &clip).or_else(|| bounds(vm, owner, &format!("{path}.cell"))) else {
            counts("item of the day bounds not read".into());
            continue;
        };
        let is_weapon = weapon.zip(vm.space.heap.get(thing).ok().map(|x| x.class)).is_some_and(|(w, c)| vm.space.classes.is_child_of(c, w));
        let key = if is_weapon {
            let key = super::world_items::key_of_weapon(vm, thing);
            if let (Some(k), Some(spec)) = (&key, super::world_items::spec_of_weapon(vm, thing)) {
                remember_spec(k, spec);
            }
            key
        } else if let Some(mesh) = item_static_mesh(vm, thing) {
            Some(format!("mesh:{mesh}"))
        } else if let Some(spec) = super::world_items::spec_of_item(vm, thing) {
            let key = format!("item|{}|{}", spec.weapon_type, spec.parts.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>().join("|"));
            remember_spec(&key, spec);
            Some(key)
        } else {
            None
        };
        let Some(key) = key else {
            counts("item of the day with no thumbnail".into());
            continue;
        };
        let args = vec![Ext::String(clip), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(false)];
        let _ = crate::world::movies::call_movie(vm, owner, args);
        out.push((rect, key));
        counts("item of the day thumbnail laid out".into());
    }
}

/// BL2_MMO fork: the static mesh of item `thing`'s `Mesh` component, as an object path.
/// The overlap of two stage rectangles, `None` when they do not overlap.
fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

fn item_static_mesh(vm: &Vm, thing: ObjRef) -> Option<String> {
    let Some(Value::Object(Some(c))) = super::world_items::read(vm, thing, "Mesh") else { return None };
    match super::world_items::read(vm, c, "StaticMesh") {
        Some(Value::Object(Some(m))) => Some(crate::population::world::path_of(vm, m)),
        _ => None,
    }
}

/// Whether clip `path` and each clip above it (below `_level1`) is visible with some alpha.
fn drawn(vm: &mut Vm, movie: ObjRef, path: &str) -> bool {
    let parts: Vec<&str> = path.split('.').collect();
    (2..=parts.len()).all(|n| {
        let clip = parts[..n].join(".");
        let hidden = matches!(get(vm, movie, &clip, "_visible"), Some(Ext::Bool(false)));
        let clear = matches!(number(get(vm, movie, &clip, "_alpha").as_ref()), Some(a) if a <= 0.0);
        !hidden && !clear
    })
}

fn get(vm: &mut Vm, movie: ObjRef, target: &str, member: &str) -> Option<Ext> {
    let args = vec![Ext::String(target.into()), Ext::String("get".into()), Ext::String(member.into())];
    crate::world::movies::call_movie(vm, movie, args).ok().flatten()
}

fn apply(vm: &mut Vm, movie: ObjRef, target: &str, function: &str, args: Vec<Ext>) -> bool {
    let call = vec![Ext::String(target.into()), Ext::String("apply".into()), Ext::String(function.into()), Ext::List(args)];
    crate::world::movies::call_movie(vm, movie, call).is_ok()
}

fn number(v: Option<&Ext>) -> Option<f64> {
    match v? {
        Ext::Number(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// Whether the inventory clip is there and the movie has streamed in whole.
pub fn ready(vm: &mut Vm, movie: ObjRef) -> bool {
    let loaded = number(get(vm, movie, "_level1", "_framesloaded").as_ref());
    let total = number(get(vm, movie, "_level1", "_totalframes").as_ref());
    let whole = matches!((loaded, total), (Some(l), Some(t)) if t >= 1.0 && l >= t);
    if !whole || !matches!(get(vm, movie, INVENTORY, "_name"), Some(Ext::String(_))) {
        return false;
    }
    // The card's functions are defined by the card clip's own frame script: wait until they are there.
    let args = vec![Ext::String(MAIN_CARD.into()), Ext::String("typeof".into()), Ext::String("SetTitle".into())];
    matches!(crate::world::movies::call_movie(vm, movie, args), Ok(Some(Ext::String(t))) if t == "function")
}

/// The equipped weapon cells' member writes for `inv`: (clip, member, value). In this movie a cell
/// (`equippedPanel.cellN`) has no setter functions of its own (upstream's `SetSoldOut` / `SetEmptyCell` /
/// `SetCellState` are undefined here, read back by `typeof`); it has the clips `soldOutLabel`, `emptyLabel`,
/// `equipped`, `favorite`, `trash`, `thumbnail`, `rarity` and others, so their visibility is written: the sold-out and
/// mark clips hidden, the empty label on an empty cell only, the equipped mark on a filled one only. Which clips the
/// game's own cell code shows is not read (UNVERIFIED).
pub fn cell_sets(inv: &Inventory) -> Vec<(String, &'static str, Ext)> {
    let filled: Vec<u8> = (1..=4u8).filter(|s| inv.in_slot(*s).is_some()).collect();
    cell_sets_for(&filled)
}

/// Lane R9-INVENTORY: [`cell_sets`] for the quick slots in `filled`.
pub fn cell_sets_for(filled_slots: &[u8]) -> Vec<(String, &'static str, Ext)> {
    let mut out = Vec::new();
    for s in 1..=4u8 {
        let cell = format!("_level1.inventory.equippedPanel.cell{s}");
        let filled = filled_slots.contains(&s);
        for (clip, shown) in [("soldOutLabel", false), ("favorite", false), ("trash", false), ("emptyLabel", !filled), ("equipped", filled)] {
            out.push((format!("{cell}.{clip}"), "_visible", Ext::Bool(shown)));
        }
    }
    out
}

/// The calls that put `card` on the card clip `target` (module documentation), `compare` giving the arrows.
pub fn card_calls(card: &model::Card, compare: Option<&model::Card>) -> Vec<(&'static str, Vec<Ext>)> {
    let mut out = vec![
        ("SetVisible_", vec![Ext::Bool(true)]),
        ("SetBackgroundStyle", vec![Ext::String("normal".into())]),
        (
            "SetTitle",
            vec![
                Ext::String(card.manufacturer.to_ascii_lowercase()),
                Ext::String(escape_html(&card.title)),
                Ext::Number(f64::from(card.rarity_colour)),
                Ext::String(card.type_icon.into()),
                Ext::String("none".into()),
                Ext::Bool(card.equipped),
            ],
        ),
        ("TurnOffAllTopStats", Vec::new()),
        // No fun stats (red text) are read for the fork's weapons: the movie's placeholder lines are cleared.
        ("SetFunStats", vec![Ext::String(String::new())]),
    ];
    for (i, row) in card.stats.iter().take(7).enumerate() {
        let arrow = compare.map_or(model::CompareArrow::None, |c| model::compare(row, &c.stats));
        out.push((
            "SetTopStat",
            vec![
                Ext::Number(i as f64),
                Ext::String(row.label.into()),
                Ext::String(row.display.clone()),
                Ext::String(arrow.label().into()),
                Ext::String(String::new()),
                Ext::String(row.icon.into()),
            ],
        ));
    }
    let show = card.level > 1;
    out.push((
        "SetLevelRequirement",
        vec![
            Ext::Bool(show),
            Ext::Bool(true),
            Ext::Bool(false),
            Ext::String(if show { format!("LEVEL REQUIREMENT: {}", card.level) } else { String::new() }),
        ],
    ));
    out
}

/// `&`, `<`, `>` and `"` escaped for a Flash `htmlText` (upstream's `escape_flash_html`).
pub fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The card and cells are written again this often, in ready ticks.
pub const REWRITE_TICKS: u64 = 60;

/// What the feed did to the open movie.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Fed {
    /// The movie (index, generation) whose card was written.
    pub card_for: Option<(u32, u32)>,
    /// Ready ticks seen.
    pub ticks: u64,
    pub calls: usize,
    pub failed: usize,
}

/// One tick with the StatusMenu `movie` open: the card once per movie, then the cells' bounds.
/// Whether the inventory page is the one shown: its clip and each clip above it visible.
fn inventory_shown(vm: &mut Vm, movie: ObjRef) -> bool {
    if std::env::var_os("OW_CELL_TRACE").is_some() {
        for p in ["_level1", INVENTORY, "_level1.inventory.equippedPanel"] {
            eprintln!("inventory page {p}: _visible {:?} _alpha {:?} _x {:?}", get(vm, movie, p, "_visible"), get(vm, movie, p, "_alpha"), get(vm, movie, p, "_x"));
        }
    }
    !["_level1", INVENTORY].iter().any(|p| matches!(get(vm, movie, p, "_visible"), Some(Ext::Bool(false))))
}

pub fn tick(vm: &mut Vm, movie: ObjRef, inv: Option<&Inventory>, fed: &mut Fed, counts: &mut dyn FnMut(String)) {
    if !ready(vm, movie) {
        counts("ticks while the StatusMenu streams in or has no inventory clip".into());
        // BL2_MMO fork (decision 2026-12-15-11): no inventory page, so no cells to lay thumbnails on.
        publish_rects(Vec::new());
        publish_backpack(Vec::new());
        return;
    }
    // BL2_MMO fork (decision 2026-12-15-11): on the status menu's other pages (skills, mission log, map...) the
    // inventory page's clip is hidden, but its cells keep their bounds, so the thumbnails were laid over those pages.
    // While it is hidden nothing is laid out.
    if !inventory_shown(vm, movie) {
        counts("ticks on another status-menu page (no thumbnails laid out)".into());
        publish_rects(Vec::new());
        publish_backpack(Vec::new());
        return;
    }
    let key = (movie.index(), movie.generation());
    // Written once per movie, then again every REWRITE_TICKS (the movie's own frame scripts and the game's refresh
    // timer may reset the card and cells to the movie's placeholders).
    fed.ticks += 1;
    if fed.card_for != Some(key) || fed.ticks % REWRITE_TICKS == 0 {
        let first = fed.card_for != Some(key);
        fed.card_for = Some(key);
        // Lane R9-INVENTORY: once the world's inventory manager holds the weapons, the game's script fills the card
        // itself (`ItemCardGFxObject.SetItemCardEx`); only the cells' visibility is still written, from the world's
        // manager (the game's `SetCellInfo` reaches the movie but its cells keep the movie's placeholders here).
        if let Some(world) = super::world_items::world_inventory() {
            let filled: Vec<u8> = world.items.iter().filter(|i| i.readied && i.slot > 0).map(|i| i.slot).collect();
            let (mut calls, mut failed) = (0, 0);
            for (target, member, value) in cell_sets_for(&filled) {
                calls += 1;
                let call = vec![Ext::String(target), Ext::String("set".into()), Ext::String(member.into()), value];
                failed += usize::from(crate::world::movies::call_movie(vm, movie, call).is_err());
            }
            fed.calls += calls;
            fed.failed += failed;
            counts(format!("cells written from the world's manager ({} filled; the card is the script's; {calls} calls, {failed} failed)", filled.len()));
        } else {
        match inv.and_then(|i| i.first().map(|f| (i, f))) {
            Some((inv, item)) => {
                let card = model::card(item);
                // The arrows compare with the other equipped weapon, when there is one.
                let other = inv.items.iter().find(|x| x.slot.is_some() && *x != item).map(model::card);
                let (mut calls, mut failed) = (0, 0);
                for (f, args) in card_calls(&card, other.as_ref()) {
                    calls += 1;
                    failed += usize::from(!apply(vm, movie, MAIN_CARD, f, args));
                }
                for (target, member, value) in cell_sets(inv) {
                    calls += 1;
                    let call = vec![Ext::String(target), Ext::String("set".into()), Ext::String(member.into()), value];
                    failed += usize::from(crate::world::movies::call_movie(vm, movie, call).is_err());
                }
                fed.calls += calls;
                fed.failed += failed;
                if first {
                    counts(format!("card and cells written ({}, {} stat rows; {calls} calls, {failed} failed)", card.title, card.stats.len()));
                } else {
                    counts("card and cells written again".into());
                }
            }
            None => counts("no item to show (no loadout published)".into()),
        }
        }
    }
    let mut rects = Vec::new();
    for (i, cell) in CELLS.iter().enumerate() {
        let call = vec![
            Ext::String((*cell).into()),
            Ext::String("apply".into()),
            Ext::String("getBounds".into()),
            Ext::List(vec![Ext::String("\u{1}_level0".into())]),
        ];
        let b = match crate::world::movies::call_movie(vm, movie, call) {
            Ok(Some(Ext::Object(b))) => b,
            other => {
                let what = match other {
                    Ok(Some(v)) => format!("{v:?}").chars().take(60).collect::<String>(),
                    Ok(None) => "no movie".into(),
                    Err(e) => e.to_string().chars().take(60).collect(),
                };
                counts(format!("cell {} bounds not read: {what}", i + 1));
                continue;
            }
        };
        let f = |k: &str| number(b.get(k)).map(|v| v as f32);
        if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (f("xMin"), f("yMin"), f("xMax"), f("yMax"))
            && x1 > x0
            && y1 > y0
        {
            let visible = !matches!(get(vm, movie, cell, "_visible"), Some(Ext::Bool(false)));
            if visible {
                rects.push((i as u8 + 1, [x0, y0, x1 - x0, y1 - y0]));
            }
        }
    }
    if rects.is_empty() {
        counts("ticks with no equipped cell bounds read".into());
    }
    publish_rects(rects);
    let gear = gear_cells(vm, movie, counts); // BL2_MMO fork (decision 2026-12-12-10)
    backpack_cells_with(vm, gear, counts); // Lane R11-INVENTORY
}

/// BL2_MMO fork (decision 2026-12-12-10): the equipped gear cells and the gear's identity. The movie's
/// `SetEquippedCells` puts the shield in `cell5`, the grenade mod in `cell6`, the class mod in `cell7` and the relic
/// in `cell8` (the movie's ActionScript, read locally). The item is the local player's equipped one of that class
/// (the inventory manager's `ItemChain`). Each is keyed as a backpack item is (a static mesh, else a composite), so the
/// same thumbnail drawer lays it over the cell; the cell's own placeholder is hidden then.
fn gear_cells(vm: &mut Vm, movie: ObjRef, counts: &mut dyn FnMut(String)) -> Vec<(Rect, String)> {
    const GEAR: [(&str, &str); 4] = [
        ("cell5", "WillowGame.WillowShield"),
        ("cell6", "WillowGame.WillowGrenadeMod"),
        ("cell7", "WillowGame.WillowClassMod"),
        ("cell8", "WillowGame.WillowArtifact"),
    ];
    let mut out = Vec::new();
    let Some(pc) = crate::world::player_pawn(vm).map(|(pc, _)| pc) else { return out };
    let Some((_, manager)) = super::world_items::pawn_and_manager(vm, pc) else { return out };
    let mut equipped = Vec::new();
    let mut cursor = match super::world_items::read(vm, manager, "ItemChain") {
        Some(Value::Object(o)) => o,
        _ => None,
    };
    while let Some(o) = cursor {
        if equipped.contains(&o) || equipped.len() > 64 {
            break;
        }
        equipped.push(o);
        cursor = match super::world_items::read(vm, o, "Inventory") {
            Some(Value::Object(n)) => n,
            _ => None,
        };
    }
    for (cell, class) in GEAR {
        let Some(class) = vm.space.classes.by_path(class) else { continue };
        let Some(item) = equipped.iter().copied().find(|&o| {
            vm.space.heap.get(o).is_ok_and(|x| !x.destroyed && vm.space.classes.is_child_of(x.class, class))
        }) else {
            continue;
        };
        let key = if let Some(mesh) = item_static_mesh(vm, item) {
            format!("mesh:{mesh}")
        } else if let Some(spec) = super::world_items::spec_of_item(vm, item) {
            let key = format!("item|{}|{}", spec.weapon_type, spec.parts.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>().join("|"));
            remember_spec(&key, spec);
            key
        } else {
            counts(format!("equipped gear in {cell} with no mesh to draw"));
            continue;
        };
        let path = format!("_level1.inventory.equippedPanel.{cell}");
        // The cell's `thumbnail` clip can reach past the cell's frame (a class mod spilled over): the overlap of the
        // two, else whichever reads.
        let thumb = bounds(vm, movie, &format!("{path}.thumbnail"));
        let cell_box = bounds(vm, movie, &path);
        let Some(r) = (match (thumb, cell_box) {
            (Some(t), Some(c)) => overlap(t, c).or(Some(c)),
            (t, c) => t.or(c),
        }) else {
            continue;
        };
        let args = vec![Ext::String(format!("{path}.thumbnail")), Ext::String("set".into()), Ext::String("_visible".into()), Ext::Bool(false)];
        let _ = crate::world::movies::call_movie(vm, movie, args);
        out.push((r, key));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_calls_follow_the_card() {
        let item = model::Item {
            slot: Some(1),
            definition: "Invented.WT_SMG_Acme".into(),
            balance: Some("Invented.Gun_3_Rare".into()),
            manufacturer: Some("Invented.Acme".into()),
            parts: Vec::new(),
            level: 9,
            numbers: Some(model::CardNumbers { damage: 10.0, projectiles: None, fire_interval: 0.5, clip_size: Some(8), reload_time: Some(2.0) }),
            name: None,
        };
        let calls = card_calls(&model::card(&item), None);
        let names: Vec<&str> = calls.iter().map(|(f, _)| *f).collect();
        assert_eq!(names, vec!["SetVisible_", "SetBackgroundStyle", "SetTitle", "TurnOffAllTopStats", "SetFunStats", "SetTopStat", "SetTopStat", "SetTopStat", "SetTopStat", "SetLevelRequirement"]);
        assert_eq!(calls[2].1[1], Ext::String("Acme SMG".into()));
        assert_eq!(calls[9].1[3], Ext::String("LEVEL REQUIREMENT: 9".into()));
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(escape_html("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }
}

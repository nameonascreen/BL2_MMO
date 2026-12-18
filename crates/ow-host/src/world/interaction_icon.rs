//! Owner: BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-18-01). The HUD's use prompt: the icon and the
//! "[E] Talk" text the game shows over the crosshair when the player can use something, in place of the host's own
//! key-cap placeholder (`crate::overlay::use_prompt`, kept only while no HUD movie is up).
//!
//! **What the game does** (own words from the executable: `WillowPlayerController.UpdateInteractionIcon`, the
//! controller's per-use-type icon pick, and the HUD movie's `UpdateInteractionIcon`). For the usable object the
//! controller has, and for each use type (0 primary, 1 secondary):
//! - the icon definition is the object's own answer (the `IUsable` side of each class):
//!   - an interactive object: its `InteractionIconOverride[type]`, else its definition's `HUDIconDef` (primary) or
//!     `HUDIconDefSecondary`;
//!   - an AI pawn: its `InteractionIconOverride[type]`, else its mind's AI class's `UsableIconDef` /
//!     `UsableIconDefSecondary`;
//!   - a trigger: its `HUDIconDef`, primary only;
//!   - an interaction proxy: its definition's `HUDIconDef` / `HUDIconDefSecondary` (decision 2026-12-18-10);
//! - with no definition but the object usable that way, the globals' `InteractionIcon_Default_Use`;
//! - the cost: the object's `bCostsToUse`, `CostsToUseType` and `CostsToUseAmount` for the type.
//!
//! The HUD then shows, for the primary prompt on `p1.tools` and the secondary on `p1.toolsSecondary`: the frame for
//! the definition's `Icon` (`use`, `talk`, `heal`, `shop`, `computer`, `drive`, `guns` for the gunner and side seats,
//! `smash`, `cannotUse`, `flip`, `open`, `objective`, `pickup`, `full_static`; `full` played for the fading full icon;
//! `none` for no definition, `INTERACTION_ICON_None` and `Trade`), and as `desc.htmlText` the definition's `Text`,
//! led by `[<key>] ` when its `Action` is set (`[<StringAliasMap:Action.<Action>>] <Text>`, the key the action is
//! bound to; without the brackets when the HUD is in its gamepad mode), plus the cost: ` (<symbol><amount>)` when the
//! player can pay, else ` <font color = "#...">(<symbol><amount>)</font>` in red. The symbol is `$` for credits,
//! U+2030 for Eridium (type 1), U+00B6 for Seraph crystals (type 3) and the localized `TorgueTokenAbbrev` for type 4.
//! `desc._width` is set to 600.
//!
//! **Not ported (UNVERIFIED or left out):** which object is "the usable object" is the engine's native look-at and
//! touch pick, not read: the host's use rule picks it (`touch::usable_target`: the nearest touched usable, else the one
//! looked at). Per-component icon overrides from an object's instance data, the objective icon for an object that is a
//! tracked waypoint, the "already discovered" icon, a vehicle seat's weapon text, the AI pawn's extra "can't use now"
//! flag, the over sound (`InWorld_Use_Over`) and the gamepad mode are not ported. Other usable classes (vehicles,
//! interaction proxies, switches) get the default icon when the object is usable at all.

use std::sync::Mutex;

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// One prompt the HUD shows: the `p1.tools` frame label, whether it is played (`gotoAndPlay`) rather than stopped on,
/// and the description text, markup resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub frame: &'static str,
    pub play: bool,
    pub desc: String,
}

/// The prompts last worked out (primary, secondary); read by the HUD driver (`crate::hud`).
static CURRENT: Mutex<[Option<Prompt>; 2]> = Mutex::new([None, None]);

/// The prompts the HUD should show now (primary, secondary).
pub fn current() -> [Option<Prompt>; 2] {
    CURRENT.lock().map(|c| c.clone()).unwrap_or_default()
}

/// The frame for an `EInteractionIcons` value (the HUD native's switch): `None` hides the prompt (`none`).
pub fn frame_for(icon: u8) -> Option<(&'static str, bool)> {
    Some(match icon {
        1 => ("use", false),
        2 => ("talk", false),
        3 => ("heal", false),
        4 => ("shop", false),
        5 => ("computer", false),
        6 => ("drive", false),
        7 | 11 | 12 => ("guns", false),
        8 => ("smash", false),
        9 => ("cannotUse", false),
        10 => ("flip", false),
        13 => ("open", false),
        15 => ("objective", false),
        16 => ("pickup", false),
        17 => ("full_static", false),
        18 => ("full", true),
        _ => return None,
    })
}

/// The currency symbol for a cost's type (the HUD native's switch); `torgue` is the localized abbreviation.
pub fn currency_symbol(kind: u8, torgue: &str) -> String {
    match kind {
        1 => "\u{2030}".into(),
        3 => "\u{b6}".into(),
        4 => torgue.into(),
        _ => "$".into(),
    }
}

/// The prompt text before markup resolution: `text`, led by the action's key when `action` is set; then the cost
/// `(symbol, amount, affordable)` when there is one (`amount` > 0).
pub fn describe(action: &str, text: &str, cost: Option<(&str, i32, bool)>) -> String {
    let mut desc = if action.is_empty() { text.to_string() } else { format!("[<StringAliasMap:Action.{action}>] {text}") };
    if let Some((symbol, amount, affordable)) = cost
        && amount > 0
    {
        desc = if affordable {
            format!("{desc} ({symbol}{amount})")
        } else {
            // The executable prints the colour (A=ff R=cc G=00 B=00) as three whole words with `%02x`, so the text
            // carries more than six digits; a text field reads the last six, `cc0000`.
            format!("{desc} <font color = \"#ffccffcc00ffcc0000\">({symbol}{amount})</font>")
        };
    }
    desc
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name)? {
        Value::Object(x) => x,
        _ => None,
    }
}

fn has(vm: &Vm, o: ObjRef, name: &str) -> bool {
    vm.space.heap.get(o).ok().and_then(|x| vm.space.prop(x.class, name)).is_some()
}

/// Element `t` of a static array (or the scalar for `t` 0), as an integer-like value.
fn element(vm: &Vm, o: ObjRef, name: &str, t: usize) -> Option<Value> {
    let all = super::saves::read_elements(vm, o, name);
    if all.len() > 1 { all.get(t).cloned() } else if t == 0 { all.into_iter().next() } else { None }
}

fn int_of(v: Option<Value>) -> i64 {
    match v {
        Some(Value::Int(n)) => i64::from(n),
        Some(Value::Byte(n)) => i64::from(n),
        Some(Value::Bool(b)) => i64::from(b),
        _ => 0,
    }
}

fn is_a(vm: &Vm, o: ObjRef, class: &str) -> bool {
    let (Some(c), Ok(x)) = (vm.space.classes.by_path(class), vm.space.heap.get(o)) else { return false };
    vm.space.classes.is_child_of(x.class, c)
}

/// The object's own icon definition for use type `t` (module notes).
fn own_icon(vm: &Vm, o: ObjRef, t: usize) -> Option<ObjRef> {
    if let Some(Value::Object(Some(i))) = element(vm, o, "InteractionIconOverride", t) {
        return Some(i);
    }
    let pick = |def: ObjRef, primary: &str, secondary: &str| object(vm, def, if t == 0 { primary } else { secondary });
    if is_a(vm, o, "WillowGame.WillowInteractiveObject") {
        return object(vm, o, "InteractiveObjectDefinition").and_then(|d| pick(d, "HUDIconDef", "HUDIconDefSecondary"));
    }
    if is_a(vm, o, "WillowGame.WillowAIPawn") {
        let class = object(vm, o, "MyWillowMind").and_then(|m| object(vm, m, "AIClass"));
        return class.and_then(|c| pick(c, "UsableIconDef", "UsableIconDefSecondary"));
    }
    if is_a(vm, o, "WillowGame.WillowTrigger") {
        return if t == 0 { object(vm, o, "HUDIconDef") } else { None };
    }
    if is_a(vm, o, "WillowGame.InteractionProxy") {
        // The proxy's definition (a `WillowPawnInteractionDefinition` carries the icons).
        return object(vm, o, "Definition").and_then(|d| pick(d, "HUDIconDef", "HUDIconDefSecondary"));
    }
    None
}

/// Whether the object can be used that way: `bCanBeUsed[t]` (interactive objects), `bUsable[t]` (AI pawns), else
/// (other classes, UNVERIFIED) the primary use only.
fn usable(vm: &Vm, o: ObjRef, t: usize) -> bool {
    if is_a(vm, o, "WillowGame.InteractionProxy") {
        return proxy_allows_use(vm, o, t);
    }
    for name in ["bCanBeUsed", "bUsable"] {
        if has(vm, o, name) {
            return int_of(element(vm, o, name, t)) != 0;
        }
    }
    t == 0
}

fn flag(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read(vm, o, name), Some(Value::Bool(true)))
}

/// An interaction proxy's `AllowUseEvent(UseType)` (decision 2026-12-18-10; own words from the executable). A plain
/// proxy: its definition's `bSupportsUseEvents`, and its `Owner` none or not hidden. A pawn's proxy: a `Base` and its
/// definition's `bSupportsUseEvents`, and the base pawn alive (health above 0; the pawn's own check is a virtual not
/// read, UNVERIFIED) or the definition's `bSupportsUseEventsWhenDead`. Secondary use needs that and the proxy's
/// `bSecondaryUsable`.
pub fn proxy_allows_use(vm: &Vm, o: ObjRef, t: usize) -> bool {
    let Some(def) = object(vm, o, "Definition") else { return false };
    if !flag(vm, def, "bSupportsUseEvents") {
        return false;
    }
    let primary = if is_a(vm, o, "WillowGame.PawnInteractionProxy") {
        match object(vm, o, "Base") {
            Some(base) => {
                let alive = match read(vm, base, "Health") {
                    Some(Value::Int(h)) => h > 0,
                    Some(Value::Float(h)) => h > 0.0,
                    _ => true,
                };
                alive || flag(vm, def, "bSupportsUseEventsWhenDead")
            }
            None => false,
        }
    } else {
        object(vm, o, "Owner").is_none_or(|w| !flag(vm, w, "bHidden"))
    };
    match t {
        0 => primary,
        1 => primary && flag(vm, o, "bSecondaryUsable"),
        _ => false,
    }
}

/// The cost of use type `t`: (costs, currency type, amount).
fn cost(vm: &Vm, o: ObjRef, t: usize) -> (bool, u8, i32) {
    let costs = int_of(element(vm, o, "bCostsToUse", t)) != 0;
    let kind = int_of(element(vm, o, "CostsToUseType", t)) as u8;
    let amount = int_of(element(vm, o, "CostsToUseAmount", t)) as i32;
    (costs, kind, amount)
}

/// Works out the prompts for `target` (the usable object the player has, if any) and stores them for the HUD.
pub fn update(vm: &mut Vm, pc: Option<ObjRef>, target: Option<ObjRef>) {
    let mut out: [Option<Prompt>; 2] = [None, None];
    if let Some(o) = target {
        let default = super::movies::globals_definition(vm).and_then(|g| object(vm, g, "InteractionIcon_Default_Use"));
        for (t, slot) in out.iter_mut().enumerate() {
            let can = usable(vm, o, t);
            let icon = match own_icon(vm, o, t) {
                Some(i) if can => Some(i),
                Some(_) => None,
                None if can => default,
                None => None,
            };
            let Some(icon) = icon else { continue };
            *slot = prompt(vm, pc, o, t, icon);
        }
    }
    if let Ok(mut c) = CURRENT.lock() {
        *c = out;
    }
}

fn prompt(vm: &mut Vm, pc: Option<ObjRef>, o: ObjRef, t: usize, icon: ObjRef) -> Option<Prompt> {
    // The icon definition is a definition handle until something loads it.
    if vm.defs.is_unloaded(&vm.space, icon) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, icon);
        let log = vm.defs.take_log();
        vm.log.extend(log);
    }
    let kind = int_of(read(vm, icon, "Icon")) as u8;
    let (frame, play) = frame_for(kind)?;
    let text = |name: &str| match read(vm, icon, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let (action, label) = (text("Action"), text("Text"));
    let (costs, currency, amount) = cost(vm, o, t);
    let torgue = if currency == 4 {
        vm.service::<ow_world::world::localize::Localization>()
            .and_then(|l| l.borrow().raw("Currency", "TorgueTokenAbbrev", "WillowMenu"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let symbol = currency_symbol(currency, &torgue);
    let affordable = match pc.and_then(|p| object(vm, p, "PlayerReplicationInfo")) {
        Some(info) => ow_combat::down::currency_on_hand(vm, info, i64::from(currency)).is_ok_and(|have| have >= i64::from(amount)),
        None => false,
    };
    let raw = describe(&action, &label, costs.then_some((symbol.as_str(), amount, affordable)));
    let desc = super::movies::resolve_text(vm, &raw).unwrap_or(raw);
    Some(Prompt { frame, play, desc })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_the_icon_enum() {
        assert_eq!(frame_for(2), Some(("talk", false)));
        assert_eq!(frame_for(12), Some(("guns", false)));
        assert_eq!(frame_for(18), Some(("full", true)));
        assert_eq!(frame_for(0), None);
        assert_eq!(frame_for(14), None);
    }

    #[test]
    fn the_text_leads_with_the_key_and_ends_with_the_cost() {
        assert_eq!(describe("", "Flavour", None), "Flavour");
        assert_eq!(describe("Use", "Open", None), "[<StringAliasMap:Action.Use>] Open");
        assert_eq!(describe("Use", "Buy", Some(("$", 12, true))), "[<StringAliasMap:Action.Use>] Buy ($12)");
        assert_eq!(
            describe("Use", "Buy", Some((&currency_symbol(1, ""), 3, false))),
            "[<StringAliasMap:Action.Use>] Buy <font color = \"#ffccffcc00ffcc0000\">(\u{2030}3)</font>"
        );
        assert_eq!(describe("Use", "Free", Some(("$", 0, false))), "[<StringAliasMap:Action.Use>] Free");
    }
}

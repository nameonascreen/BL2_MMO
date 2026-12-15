//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). What the inventory shows: the fork's loadout
//! (`crate::loadout`) as equipped and backpack items, and the item card of each (its title line and stat rows).
//!
//! **Ported from upstream BL2_ReBased** (MIT, the same project): the card's stat rows, their rounding and the compare
//! arrows come from upstream `87c0a319` (INV2) and `eeec438b` (P2-CARDS-STATE), `crates/ow-host/src/inventory.rs`
//! (`weapon_card_view`, `card_round_*`, the compare rule), whose own header reads "AI-assisted (Antigravity / Gemini 4
//! Neon)". Upstream's inventory state machine (its own backpack, equip, swap, drop, sort and marks over its rolled
//! loadout) is not taken: in the fork the game's StatusMenu script owns navigation and equip, and the items are the
//! fork's loadout.
//!
//! **Where the items come from.** The save's item serials are not decoded in the fork (`crate::loadout`, "Where the
//! weapons come from"), so the inventory holds what the loadout holds: each weapon file given with `--weapon` or
//! `--loadout`, in its quick slot, or in the backpack when no slot was left for it ([`crate::loadout::Placement`]).
//! Gear (shields, grenade mods, class mods, relics) is not in the loadout and is not shown.
//!
//! **Host stand-ins, UNVERIFIED:** the title (manufacturer and weapon type from the object names; the game builds the
//! name from its parts' localized prefix and title, not read here), the rarity (the balance name's grade word), the
//! rarity colours (upstream's host palette), and the card's rounding (upstream's reading of `item_card.js`). Accuracy
//! is not shown: the fork's evaluation does not read the spread it would come from, and upstream's spread remap was
//! its own invention. Value (money) is not shown: not evaluated.

use std::sync::Mutex;

/// One stat row's compare arrow against the other card (upstream's `CompareArrow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompareArrow {
    #[default]
    None,
    Equal,
    Better,
    Worse,
}

impl CompareArrow {
    /// The movie's arrow frame name for `ItemCard.SetTopStat` (upstream's `compare_arrow_label`).
    pub fn label(self) -> &'static str {
        match self {
            CompareArrow::Better => "up",
            CompareArrow::Worse => "down",
            CompareArrow::None | CompareArrow::Equal => "none",
        }
    }
}

/// The evaluated numbers a weapon's card shows (from `crate::weapon::WeaponStats` and its ammunition).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CardNumbers {
    /// Per projectile.
    pub damage: f64,
    pub projectiles: Option<f64>,
    /// Seconds between shots.
    pub fire_interval: f64,
    pub clip_size: Option<i32>,
    /// Seconds.
    pub reload_time: Option<f64>,
}

/// One item of the inventory.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The quick slot (1..=4), or `None` in the backpack.
    pub slot: Option<u8>,
    pub definition: String,
    pub balance: Option<String>,
    pub manufacturer: Option<String>,
    /// `(slot, part path)`, as the weapon file gives them (the thumbnail's view model reads them).
    pub parts: Vec<(String, String)>,
    pub level: i32,
    /// `None` when the weapon did not evaluate.
    pub numbers: Option<CardNumbers>,
    /// BL2_MMO fork (decision 2026-12-14-14): the game's own name for it
    /// (`WillowWeapon.GenerateHumanReadableNameFromDefinitionParts`), when it was built; the card's title then.
    pub name: Option<String>,
}

/// One formatted stat row of a card.
#[derive(Debug, Clone, PartialEq)]
pub struct StatRow {
    pub key: &'static str,
    pub label: &'static str,
    pub display: String,
    /// The rounded value the arrows compare.
    pub value: f64,
    pub higher_is_better: bool,
    /// The movie's icon frame name.
    pub icon: &'static str,
}

/// A card: the title line and the stat rows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    pub manufacturer: String,
    pub title: String,
    pub type_label: String,
    /// The movie's weapon type icon frame name.
    pub type_icon: &'static str,
    pub rarity: String,
    /// sRGB 0xRRGGBB.
    pub rarity_colour: u32,
    pub level: i32,
    pub equipped: bool,
    pub stats: Vec<StatRow>,
}

/// The inventory as the screen shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Inventory {
    pub items: Vec<Item>,
}

impl Inventory {
    /// The weapon in quick slot `slot`.
    pub fn in_slot(&self, slot: u8) -> Option<&Item> {
        self.items.iter().find(|i| i.slot == Some(slot))
    }

    /// The backpack's items, in the order given.
    pub fn backpack(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.slot.is_none())
    }

    /// The first item the screen selects: the lowest filled quick slot, else the first backpack item.
    pub fn first(&self) -> Option<&Item> {
        (1..=4).find_map(|s| self.in_slot(s)).or_else(|| self.backpack().next())
    }

    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "inventory (R8-UPINV) items: {} equipped, {} in the backpack (from the loadout; the save's items are not decoded)",
            self.items.iter().filter(|i| i.slot.is_some()).count(),
            self.backpack().count()
        )];
        for i in &self.items {
            let c = card(i);
            out.push(format!(
                "inventory (R8-UPINV) {}: {} ({}, level {}): {}",
                i.slot.map_or_else(|| "backpack".to_string(), |s| format!("slot {s}")),
                c.title,
                c.rarity,
                c.level,
                c.stats.iter().map(|r| format!("{} {}", r.label, r.display)).collect::<Vec<_>>().join(", ")
            ));
        }
        out
    }
}

/// The play mode's inventory, set where the loadout is built and read by the world thread's feed.
static PLAY_INVENTORY: Mutex<Option<Inventory>> = Mutex::new(None);

/// Publishes the run's inventory (the loadout's weapons).
pub fn publish(inv: Inventory) {
    if let Ok(mut g) = PLAY_INVENTORY.lock() {
        *g = Some(inv);
    }
}

/// The run's inventory, when one was published.
pub fn published() -> Option<Inventory> {
    PLAY_INVENTORY.lock().ok().and_then(|g| g.clone())
}

// ------------------------------------------------------------------------------------------------ names

/// The last dot-separated part of an object path.
fn object_name(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The manufacturer's name from its object path (`...Manufacturers.Maliwan` -> `Maliwan`); host stand-in.
pub fn manufacturer_name(path: Option<&str>) -> String {
    path.map(object_name).filter(|s| !s.is_empty()).unwrap_or("Unknown").to_string()
}

/// The weapon type from the definition's name: the first of the known type words it contains (host stand-in, a name
/// match; UNVERIFIED). The label, the movie's type icon frame (upstream's `weapon_movie_type_icon`).
pub fn weapon_type(definition: &str) -> (&'static str, &'static str) {
    let name = object_name(definition).to_ascii_lowercase();
    const TYPES: &[(&str, &str, &str)] = &[
        ("sniper", "Sniper Rifle", "sniper"),
        ("shotgun", "Shotgun", "shotgun"),
        ("smg", "SMG", "smg"),
        ("assaultrifle", "Assault Rifle", "assault"),
        ("assault", "Assault Rifle", "assault"),
        ("ar_", "Assault Rifle", "assault"),
        ("launcher", "Rocket Launcher", "launcher"),
        ("pistol", "Pistol", "pistol"),
    ];
    TYPES.iter().find(|(k, _, _)| name.contains(k)).map_or(("Weapon", "pistol"), |(_, l, i)| (*l, *i))
}

/// The rarity word in the balance name (`Pistol_Maliwan_2_Uncommon` -> `Uncommon`), else `Common`; host stand-in.
pub fn rarity(balance: Option<&str>) -> String {
    const WORDS: &[&str] = &["Common", "Uncommon", "Rare", "VeryRare", "Legendary", "Unique", "Seraph", "Pearlescent"];
    let name = balance.map(object_name).unwrap_or("");
    name.rsplit('_')
        .find_map(|p| WORDS.iter().find(|w| w.eq_ignore_ascii_case(p)))
        .map_or("Common", |w| *w)
        .to_string()
}

/// Upstream's host rarity palette (`rarity_color_for_band`, linear RGB), UNVERIFIED.
pub fn rarity_linear(rarity: &str) -> [f32; 3] {
    match rarity.to_ascii_lowercase().as_str() {
        "uncommon" => [0.22, 0.85, 0.28],
        "rare" => [0.20, 0.56, 0.96],
        "veryrare" => [0.68, 0.30, 0.95],
        "legendary" => [0.98, 0.62, 0.12],
        "seraph" | "unique" => [0.95, 0.45, 0.65],
        "pearlescent" => [0.22, 0.90, 0.95],
        _ => [0.92, 0.92, 0.92],
    }
}

/// A linear colour as sRGB 0xRRGGBB (upstream's `linear_rgb_to_hex_u32`).
pub fn linear_to_hex(rgb: [f32; 3]) -> u32 {
    let ch = |v: f32| -> u32 {
        if !v.is_finite() || v <= 0.0 {
            return 0;
        }
        let c = f64::from(v.clamp(0.0, 1.0));
        let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * ow_core::num::pow_f64(c, 1.0 / 2.4) - 0.055 };
        (s.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u32
    };
    (ch(rgb[0]) << 16) | (ch(rgb[1]) << 8) | ch(rgb[2])
}

/// The rarity's card colour, sRGB 0xRRGGBB.
pub fn rarity_colour(rarity: &str) -> u32 {
    linear_to_hex(rarity_linear(rarity))
}

// ------------------------------------------------------------------------------------------------ rounding

/// A value stored in single precision, as the card's attribute is (upstream's `f32r`).
fn f32r(v: f64) -> f64 {
    f64::from(v as f32)
}

/// `ATTRROUNDING_IntCeil` (upstream's `card_round_ceil`).
pub fn round_ceil(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let s = f32r(v);
    if s.abs() < 1e-8 { 0.0 } else { s.ceil() }
}

/// `ATTRROUNDING_IntFloor` (upstream's `card_round_floor`).
pub fn round_floor(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let s = f32r(v);
    if s.abs() < 1e-8 { 0.0 } else { s.floor() }
}

/// `ATTRROUNDING_Float`, half up in single precision (upstream's `card_round_half_up`).
pub fn round_half_up(v: f64, decimals: u8) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let mut s = f32r(v);
    if s.abs() < 1e-8 {
        s = 0.0;
    }
    let scale = f32r(10f64.powi(i32::from(decimals.min(6))));
    let floored = f32r(f32r(s * scale) + 0.5).floor();
    floored / scale
}

fn fixed(v: f64, decimals: usize) -> String {
    ow_core::fmt::fmt_f(v, decimals)
}

// ------------------------------------------------------------------------------------------------ cards

/// The card of `item` (module documentation; rows as upstream's `weapon_card_view`, accuracy left out).
pub fn card(item: &Item) -> Card {
    let (type_label, type_icon) = weapon_type(&item.definition);
    let manufacturer = manufacturer_name(item.manufacturer.as_deref());
    let rarity = rarity(item.balance.as_deref());
    let stats = item.numbers.map(|n| stat_rows(&n)).unwrap_or_default();
    Card {
        title: item.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{manufacturer} {type_label}")),
        manufacturer,
        type_label: type_label.to_string(),
        type_icon,
        rarity_colour: rarity_colour(&rarity),
        rarity,
        level: item.level,
        equipped: item.slot.is_some(),
        stats,
    }
}

/// The card's stat rows for a weapon's numbers (upstream's rows and rounding; lane R8-UPINV).
pub fn stat_rows(n: &CardNumbers) -> Vec<StatRow> {
    let n = *n;
    let mut stats = Vec::new();
    {
        let damage = round_ceil(n.damage);
        let pellets = n.projectiles.filter(|p| p.is_finite() && *p > 1.5).map(|p| p.round() as u32);
        let display = match pellets {
            Some(k) => format!("{}x{k}", fixed(damage, 0)),
            None => fixed(damage, 0),
        };
        stats.push(StatRow { key: "damage", label: "Damage", display, value: damage, higher_is_better: true, icon: "weaponDamage" });
        let rate = if n.fire_interval.is_finite() && n.fire_interval > 1e-4 { 1.0 / n.fire_interval } else { 0.0 };
        let rate = round_half_up(rate, 1);
        stats.push(StatRow { key: "firerate", label: "Fire Rate", display: fixed(rate, 1), value: rate, higher_is_better: true, icon: "weaponFireRate" });
        if let Some(r) = n.reload_time {
            let r = round_half_up(r, 1);
            stats.push(StatRow { key: "reloadtime", label: "Reload Speed", display: fixed(r, 1), value: r, higher_is_better: false, icon: "weaponsReloadSpeed" });
        }
        if let Some(c) = n.clip_size {
            let c = round_floor(f64::from(c.max(0)));
            stats.push(StatRow { key: "magazine", label: "Magazine Size", display: fixed(c, 0), value: c, higher_is_better: true, icon: "weaponClipSize" });
        }
    }
    stats
}

/// The arrow of `row` against the row of the same key in `other` (upstream's `compute_compare_arrow`): none when
/// the other card has no such row.
pub fn compare(row: &StatRow, other: &[StatRow]) -> CompareArrow {
    let Some(o) = other.iter().find(|r| r.key == row.key) else { return CompareArrow::None };
    if (row.value - o.value).abs() < 1e-6 {
        CompareArrow::Equal
    } else if (row.value > o.value) == row.higher_is_better {
        CompareArrow::Better
    } else {
        CompareArrow::Worse
    }
}

#[cfg(test)]
mod tests;

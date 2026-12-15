//! Lane R8-UPINV: the inventory model on invented items (rule 9: synthetic values only).

use super::*;

fn item(slot: Option<u8>, def: &str, balance: &str, numbers: Option<CardNumbers>) -> Item {
    Item {
        slot,
        definition: def.into(),
        balance: Some(balance.into()),
        manufacturer: Some("Invented.Makers.Acme".into()),
        parts: Vec::new(),
        level: 7,
        numbers,
        name: None,
    }
}

fn numbers(damage: f64, projectiles: Option<f64>) -> CardNumbers {
    CardNumbers { damage, projectiles, fire_interval: 0.25, clip_size: Some(12), reload_time: Some(1.84) }
}

#[test]
fn names_come_from_the_object_names() {
    assert_eq!(manufacturer_name(Some("Invented.Makers.Acme")), "Acme");
    assert_eq!(manufacturer_name(None), "Unknown");
    assert_eq!(weapon_type("Invented.Types.WT_SMG_Acme"), ("SMG", "smg"));
    assert_eq!(weapon_type("Invented.Types.WeaponType_Acme_Pistol"), ("Pistol", "pistol"));
    assert_eq!(weapon_type("Invented.Types.Thing"), ("Weapon", "pistol"));
    assert_eq!(rarity(Some("Invented.Bal.Gun_Acme_2_Uncommon")), "Uncommon");
    assert_eq!(rarity(Some("Invented.Bal.Gun_Acme")), "Common");
    assert_eq!(rarity(None), "Common");
}

#[test]
fn rounding_follows_the_card_rules() {
    assert_eq!(round_ceil(10.01), 11.0);
    assert_eq!(round_floor(12.9), 12.0);
    assert_eq!(round_half_up(1.84, 1), 1.8);
    assert_eq!(round_half_up(1.85, 1), 1.9);
    assert_eq!(round_half_up(f64::NAN, 1), 0.0);
}

#[test]
fn a_card_has_the_weapon_rows() {
    let c = card(&item(Some(1), "Invented.Types.WT_SMG_Acme", "Invented.Bal.Gun_Acme_3_Rare", Some(numbers(20.2, Some(3.0)))));
    assert_eq!(c.title, "Acme SMG");
    assert_eq!(c.rarity, "Rare");
    assert!(c.equipped);
    let shown: Vec<(&str, &str)> = c.stats.iter().map(|r| (r.label, r.display.as_str())).collect();
    assert_eq!(shown, vec![("Damage", "21x3"), ("Fire Rate", "4.0"), ("Reload Speed", "1.8"), ("Magazine Size", "12")]);
}

#[test]
fn a_weapon_that_did_not_evaluate_has_no_rows() {
    let c = card(&item(None, "Invented.Types.WT_SMG_Acme", "x", None));
    assert!(c.stats.is_empty());
    assert!(!c.equipped);
}

#[test]
fn compare_arrows_follow_the_row_polarity() {
    let a = card(&item(Some(1), "WT_SMG", "b", Some(numbers(30.0, None))));
    let mut slow = numbers(20.0, None);
    slow.reload_time = Some(3.0);
    let b = card(&item(Some(2), "WT_SMG", "b", Some(slow)));
    let damage = a.stats.iter().find(|r| r.key == "damage").unwrap();
    let reload = a.stats.iter().find(|r| r.key == "reloadtime").unwrap();
    let rate = a.stats.iter().find(|r| r.key == "firerate").unwrap();
    assert_eq!(compare(damage, &b.stats), CompareArrow::Better);
    assert_eq!(compare(reload, &b.stats), CompareArrow::Better); // lower is better
    assert_eq!(compare(rate, &b.stats), CompareArrow::Equal);
    assert_eq!(compare(damage, &[]), CompareArrow::None);
    assert_eq!(CompareArrow::Worse.label(), "down");
}

#[test]
fn the_first_item_is_the_lowest_slot() {
    let inv = Inventory {
        items: vec![
            item(None, "WT_SMG", "b", None),
            item(Some(3), "WT_SMG", "b", None),
            item(Some(2), "Pistol", "b", None),
        ],
    };
    assert_eq!(inv.first().and_then(|i| i.slot), Some(2));
    assert_eq!(inv.backpack().count(), 1);
    assert_eq!(inv.lines().len(), 4);
}

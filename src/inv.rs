//! Player inventory: view and clicks. Slot numbers are the ones of the player window:
//! 5-8 armor, 9-35 main, 36-44 hotbar, 45 off hand.

use crate::error::{ApiError, ApiResult, user};
use azalea::{
    Client,
    entity::inventory::Inventory,
    inventory::operations::{PickupClick, ThrowClick},
    registry::item::components::{Damage, MaxDamage},
};
use serde_json::{Value, json};

pub fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn label(name: &str) -> String {
    name.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn offline() -> ApiError {
    ApiError::new(409, "Bot is offline")
}

/// The player inventory is only usable while no other container is open.
fn ensure_player_window(c: &Client) -> ApiResult<()> {
    match c.component::<Inventory>() {
        Ok(inv) if inv.id == 0 => Ok(()),
        Ok(_) => Err(user("Close the open container first")),
        Err(_) => Err(offline()),
    }
}

pub fn item_name(c: &Client, slot: usize) -> Option<String> {
    let menu = c.menu().ok()?;
    let stack = menu.slot(slot)?;
    stack.as_present().map(|d| short(d.kind.to_str()).to_string())
}

pub fn view(c: &Client, version: &str) -> ApiResult<Value> {
    ensure_player_window(c)?;
    let menu = c.menu().map_err(|_| offline())?;
    let slots: Vec<Value> = (0..46)
        .map(|i| {
            let Some(d) = menu.slot(i).and_then(|s| s.as_present()) else { return Value::Null };
            let name = short(d.kind.to_str()).to_string();
            let mut v = json!({ "name": name, "label": label(&name), "count": d.count });
            if let Some(max) = d.get_component::<MaxDamage>().map(|m| m.amount).filter(|m| *m > 0) {
                let used = d.get_component::<Damage>().map(|x| x.amount).unwrap_or(0);
                v["durability"] = json!((1.0 - used as f64 / max as f64).max(0.0));
            }
            v
        })
        .collect();
    let selected = c.selected_hotbar_slot().unwrap_or(0);
    Ok(json!({ "version": version, "selected": selected, "slots": slots }))
}

fn accepts(slot: usize, name: &str) -> bool {
    match slot {
        5 => name.ends_with("_helmet") || name.ends_with("_head") || name.ends_with("_skull") || name == "carved_pumpkin",
        6 => name.ends_with("_chestplate") || name == "elytra",
        7 => name.ends_with("_leggings"),
        8 => name.ends_with("_boots"),
        _ => true,
    }
}
const EQUIP: [usize; 5] = [5, 6, 7, 8, 45];

/// Move or swap two slots with the same three clicks a player would make.
pub fn move_item(c: &Client, from: usize, to: usize) -> ApiResult<()> {
    ensure_player_window(c)?;
    if EQUIP.contains(&to) {
        let name = item_name(c, from).ok_or_else(|| user("Nothing to move"))?;
        if EQUIP.contains(&from) {
            return Err(user("Move the item to the inventory first"));
        }
        if !accepts(to, &name) {
            return Err(user(&format!("{} cannot go in this slot", label(&name))));
        }
    }
    let handle = c
        .open_inventory()
        .map_err(|_| offline())?
        .ok_or_else(|| user("Close the open container first"))?;
    handle.click(PickupClick::Left { slot: Some(from as u16) });
    handle.click(PickupClick::Left { slot: Some(to as u16) });
    // if the target held an item it is on the cursor now: put it where the first item came from
    handle.click(PickupClick::Left { slot: Some(from as u16) });
    Ok(())
}

pub fn throw(c: &Client, slot: usize, all: bool) -> ApiResult<()> {
    ensure_player_window(c)?;
    if item_name(c, slot).is_none() {
        return Err(user("Slot is empty"));
    }
    let handle = c
        .open_inventory()
        .map_err(|_| offline())?
        .ok_or_else(|| user("Close the open container first"))?;
    if all {
        handle.click(ThrowClick::All { slot: slot as u16 });
    } else {
        handle.click(ThrowClick::Single { slot: slot as u16 });
    }
    Ok(())
}

pub fn hold(c: &Client, slot: u8) {
    c.set_selected_hotbar_slot(slot.min(8));
}

//! Top-down snapshot of the blocks and entities around a bot, for the map in the web page.

use azalea::{
    Client, BlockPos,
    block::BlockTrait,
    core::hit_result::HitResult,
    physics::collision::BlockWithShape,
    player::GameProfileComponent,
};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const RADII: [i32; 2] = [16, 32]; // 33 x 33 on phones, 65 x 65 on desktop

const HOSTILE: &[&str] = &[
    "zombie", "skeleton", "creeper", "spider", "cave_spider", "enderman", "witch", "slime", "magma_cube", "ghast",
    "blaze", "phantom", "drowned", "husk", "stray", "pillager", "vindicator", "evoker", "ravager", "vex", "guardian",
    "elder_guardian", "shulker", "silverfish", "endermite", "hoglin", "zoglin", "piglin_brute", "warden", "wither",
    "ender_dragon", "wither_skeleton", "zombie_villager", "zombified_piglin", "bogged", "breeze", "creaking",
];
/// Entities that are not mobs: dropped items, projectiles, vehicles, decoration.
const NOT_MOBS: &[&str] = &[
    "item", "orb", "arrow", "boat", "raft", "minecart", "frame", "painting", "display", "marker", "interaction",
    "fireball", "snowball", "egg", "pearl", "potion", "firework", "tnt", "falling_block", "lightning", "trident",
    "bottle", "bobber", "leash_knot", "area_effect_cloud", "charge", "armor_stand", "shulker_bullet", "fangs",
    "end_crystal", "llama_spit", "wither_skull", "dragon_fireball", "mannequin",
];

enum Cell {
    Skip,
    Solid(String),
}

fn classify(state: azalea::block::BlockState) -> Cell {
    if state.is_air() {
        return Cell::Skip;
    }
    let block: &'static dyn BlockTrait = state.into();
    let id = block.id();
    if matches!(id, "air" | "cave_air" | "void_air") {
        return Cell::Skip;
    }
    if id == "water" || id == "lava" || state.is_collision_shape_full() {
        Cell::Solid(id.to_string())
    } else {
        Cell::Skip
    }
}

pub fn block_name(c: &Client, pos: BlockPos) -> Option<String> {
    let world = c.world().ok()?;
    let state = world.read().get_block_state(pos)?;
    let block: &'static dyn BlockTrait = state.into();
    Some(block.id().to_string())
}

/// The block in the crosshair, if one is in reach.
pub fn target_block(c: &Client) -> Option<String> {
    match c.hit_result().ok()? {
        HitResult::Block(b) if !b.miss => block_name(c, b.block_pos),
        _ => None,
    }
}

pub fn build(c: &Client, id: &str, version: &str, activity: &str, r: i32) -> Option<Value> {
    let pos = c.position().ok()?;
    let (ox, oy, oz) = (pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
    let world = c.world().ok()?;

    let mut palette: Vec<String> = vec![];
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut cache: HashMap<u32, Cell> = HashMap::new();
    let mut cells: Vec<i64> = Vec::with_capacity(((2 * r + 1) * (2 * r + 1)) as usize);

    {
        let world = world.read();
        for dz in -r..=r {
            for dx in -r..=r {
                let mut value = 0i64;
                for dy in (-10..=6).rev() {
                    let Some(state) = world.get_block_state(BlockPos::new(ox + dx, oy + dy, oz + dz)) else {
                        break; // chunk not loaded
                    };
                    let cell = cache.entry(state.id() as u32).or_insert_with(|| classify(state));
                    if let Cell::Solid(name) = cell {
                        let idx = *index.entry(name.clone()).or_insert_with(|| {
                            palette.push(name.clone());
                            palette.len() - 1
                        });
                        value = (idx as i64 + 1) * 32 + (dy as i64 + 10);
                        break;
                    }
                }
                cells.push(value);
            }
        }
    }

    let me = c.entity().id();
    let mut entities = vec![];
    if let Ok(list) = c.nearest_entities::<()>() {
        for e in list.iter() {
            if entities.len() >= 60 {
                break;
            }
            if e.id() == me {
                continue;
            }
            let (Ok(kind), Ok(p)) = (e.kind(), e.position()) else { continue };
            let (dx, dz) = (p.x - pos.x, p.z - pos.z);
            if dx.abs() > r as f64 + 0.5 || dz.abs() > r as f64 + 0.5 {
                continue;
            }
            let name = crate::inv::short(kind.to_str()).to_string();
            let (class, label) = if name == "player" {
                let n = e.get_component::<GameProfileComponent>().map(|g| g.0.name.clone()).unwrap_or_else(|| "?".into());
                ("player", n)
            } else if NOT_MOBS.iter().any(|k| name.contains(k)) {
                continue;
            } else if HOSTILE.contains(&name.as_str()) {
                ("hostile", name)
            } else {
                ("other", name)
            };
            entities.push(json!({ "kind": class, "name": label, "dx": (dx * 10.0).round() / 10.0, "dz": (dz * 10.0).round() / 10.0 }));
        }
    }

    let dir = c.direction().ok();
    // the page uses radians, yaw 0 = north, west = +90 degrees, pitch up is positive
    let yaw = dir.map(|d| (180.0 - d.y_rot() as f64).to_radians()).unwrap_or(0.0);
    let pitch = dir.map(|d| -(d.x_rot() as f64).to_radians()).unwrap_or(0.0);
    let held = {
        let selected = c.selected_hotbar_slot().unwrap_or(0) as usize;
        crate::inv::item_name(c, 36 + selected)
    };

    Some(json!({
        "id": id,
        "version": version,
        "x": (pos.x * 10.0).round() / 10.0,
        "y": (pos.y * 10.0).round() / 10.0,
        "z": (pos.z * 10.0).round() / 10.0,
        "fx": pos.x - ox as f64,
        "fz": pos.z - oz as f64,
        "yaw": yaw,
        "pitch": pitch,
        "radius": r,
        "palette": palette,
        "cells": cells,
        "entities": entities,
        "target": target_block(c),
        "held": held,
        "activity": activity,
    }))
}

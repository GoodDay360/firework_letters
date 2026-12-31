//! Firework Letters: a craftable Letter Firework whose anvil name is written in the sky.
//!
//! Server-side only, so vanilla clients can join:
//! - the Letter Firework is a vanilla `minecraft:firework_rocket` carrying a marker in
//!   `minecraft:custom_data`; its recipe (paper, gunpowder and coal or charcoal) and the
//!   advancement that unlocks it in the recipe book come from data pack files the mod adds
//!   (`data_pack_files`);
//! - renaming it is the vanilla anvil, which writes `minecraft:custom_name`;
//! - a rocket entity joining a level is read once (`entity_join_level`): when its item has the
//!   marker and a name, the name is kept by entity id;
//! - when that rocket bursts (`firework_explode`) the name becomes a `show::Show` of vanilla
//!   particles and sounds, on a plane turned to the nearest player, played by `server_tick`.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use mod_api::{
    self, DataPackFilesEvent, EntityJoinLevelEvent, FireworkExplodeEvent, Flow, Hooks, Registrar, RegistrationContext, ServerHost, ServerTickEvent, ServerTickPhase,
    Tag,
};

mod font;
mod show;

use show::{Particles, Show};

pub const MOD_ID: &str = "firework_letters";

/// The key in the rocket's `minecraft:custom_data` that marks a Letter Firework, and the one
/// that holds its size.
const MARKER: &str = "firework_letters";
const SIZE: &str = "size";

/// Longest name drawn; the anvil allows 50 characters.
const MAX_CHARS: usize = 50;
/// Rockets remembered at once; past this one is dropped.
const MAX_TRACKED: usize = 512;
/// Shows at once; a new burst past this is skipped.
const MAX_SHOWS: usize = 32;

/// A named Letter Firework in flight.
struct Rocket {
    dimension: String,
    letters: Letters,
}

/// What a Letter Firework's item says: its name, its kind and its size.
#[derive(Debug, PartialEq)]
struct Letters {
    text: String,
    /// Horizontal kind: flat overhead, read from below. Otherwise upright, facing the player.
    flat: bool,
    /// The gunpowder it was crafted with, 1 to 3.
    size: u8,
}

#[derive(Default)]
struct State {
    rockets: HashMap<u32, Rocket>,
    shows: Vec<Show>,
}

#[derive(Default)]
pub struct Mod {
    state: Mutex<State>,
}

impl Mod {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

static KEYS: OnceLock<Particles> = OnceLock::new();

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let _ = KEYS.set(Particles {
            dust: r.particle_key("minecraft:dust"),
            end_rod: r.particle_key("minecraft:end_rod"),
            firework: r.particle_key("minecraft:firework"),
        });
    }

    fn data_pack_files(&self, _host: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        for (path, json) in recipes() {
            event.files.push((format!("advancement/{MOD_ID}:recipes/{path}"), unlock(&path).into_bytes()));
            event.files.push((format!("recipe/{MOD_ID}:{path}"), json.into_bytes()));
        }
    }

    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        if event.kind != "minecraft:firework_rocket" || event.loaded_from_disk {
            return Flow::Continue;
        }
        let Some(entity) = host.entity(event.entity) else {
            return Flow::Continue;
        };
        let Some(letters) = entity.nbt(host).and_then(|nbt| letter_name(&nbt)) else {
            return Flow::Continue;
        };
        let mut state = self.state();
        if state.rockets.len() >= MAX_TRACKED
            && let Some(old) = state.rockets.keys().next().copied()
        {
            state.rockets.remove(&old);
        }
        state.rockets.insert(
            event.entity,
            Rocket {
                dimension: event.dimension.to_owned(),
                letters,
            },
        );
        Flow::Continue
    }

    fn firework_explode(&self, host: &mut dyn ServerHost, event: &mut FireworkExplodeEvent) {
        let Some(rocket) = self.state().rockets.remove(&event.entity) else {
            return;
        };
        let Some(level) = host.level(&rocket.dimension) else {
            return;
        };
        // Turn the letters to the nearest player, so they read left to right for them.
        // Upright: across the line from them to the burst. Flat: along the way they face
        // (their yaw), which still holds when they stand right under it looking up.
        let flat = rocket.letters.flat;
        let mut facing = [0.0, -1.0];
        let mut best = f64::MAX;
        for player in level.online_players(&*host).unwrap_or_default() {
            let entity = player.entity();
            let Some(p) = entity.position(&*host) else { continue };
            let (dx, dz) = (p[0] - event.pos[0], p[2] - event.pos[2]);
            let d = dx * dx + (p[1] - event.pos[1]).powi(2) + dz * dz;
            if d >= best {
                continue;
            }
            if flat {
                if let Some([yaw, _]) = entity.rotation(&*host) {
                    let yaw = f64::from(yaw).to_radians();
                    best = d;
                    facing = [-yaw.sin(), yaw.cos()];
                }
            } else {
                let h = (dx * dx + dz * dz).sqrt();
                if h > 1e-3 {
                    best = d;
                    facing = [-dx / h, -dz / h];
                }
            }
        }
        let Some(show) = Show::new(
            rocket.dimension,
            &rocket.letters.text,
            flat,
            rocket.letters.size,
            event.pos,
            facing,
        ) else {
            return;
        };
        let mut state = self.state();
        if state.shows.len() < MAX_SHOWS {
            state.shows.push(show);
        }
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        let ServerTickPhase::ServerTickEnd {
            world_running: true,
        } = event.phase
        else {
            return;
        };
        // Never hold the lock across calls into the game.
        let mut shows = std::mem::take(&mut self.state().shows);
        if shows.is_empty() {
            return;
        }
        if let Some(&keys) = KEYS.get() {
            for show in &mut shows {
                show.tick(host, keys);
            }
        }
        shows.retain(|s| !s.done());
        self.state().shows.extend(shows);
    }
}

/// What a Letter Firework rocket says, from its entity data: `FireworksItem.components` with
/// the marker in `minecraft:custom_data` (`"letter"` upright or `"flat"`, and `size`) and a
/// `minecraft:custom_name`.
fn letter_name(nbt: &mod_api::Compound) -> Option<Letters> {
    let Some(Tag::Compound(item)) = nbt.get(&"FireworksItem".into()) else {
        return None;
    };
    let Some(Tag::Compound(components)) = item.get(&"components".into()) else {
        return None;
    };
    let Some(Tag::Compound(data)) = components.get(&"minecraft:custom_data".into()) else {
        return None;
    };
    let flat = matches!(
        data.get(&MARKER.into())?,
        Tag::String(kind) if kind.to_string_lossy() == "flat"
    );
    let name = components.get(&"minecraft:custom_name".into())?;
    let mut text = String::new();
    plain_text(name, &mut text, 0);
    let text: String = text.trim().chars().take(MAX_CHARS).collect();
    let size = match data.get(&SIZE.into()) {
        Some(Tag::String(s)) => s.to_string_lossy().parse().unwrap_or(1),
        Some(Tag::Byte(n)) => *n as u8,
        Some(Tag::Int(n)) => *n as u8,
        _ => 1,
    }
    .clamp(1, 3);
    (!text.is_empty()).then_some(Letters {
        text,
        flat,
        size,
    })
}

/// The plain text of a text component as NBT: a string, a list, or a compound with `text`
/// and `extra`.
fn plain_text(tag: &Tag, out: &mut String, depth: usize) {
    if depth > 16 {
        return;
    }
    match tag {
        Tag::String(s) => out.push_str(&s.to_string_lossy()),
        Tag::List(items) => items.iter().for_each(|t| plain_text(t, out, depth + 1)),
        Tag::Compound(c) => {
            if let Some(t) = c.get(&"text".into()) {
                plain_text(t, out, depth + 1);
            }
            if let Some(t) = c.get(&"extra".into()) {
                plain_text(t, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// A Letter Firework recipe: paper, `size` gunpowder and `extra` make three rockets marked
/// `kind`. `extra` (coal or a stick) keeps it apart from vanilla's rocket recipe, which refuses
/// anything but paper, gunpowder and stars. More gunpowder: bigger letters, and at 3 a higher
/// flight to fit them.
fn recipe(extra: &str, kind: &str, name: &str, how: &str, size: u8) -> String {
    let gunpowder = vec!["\"minecraft:gunpowder\""; usize::from(size)].join(", ");
    let flight = if size >= 3 { 3 } else { 2 };
    format!(
        r##"{{
  "type": "minecraft:crafting_shapeless",
  "category": "misc",
  "group": "{MOD_ID}_{kind}",
  "ingredients": ["minecraft:paper", {gunpowder}, "{extra}"],
  "result": {{
    "id": "minecraft:firework_rocket",
    "count": 3,
    "components": {{
      "minecraft:custom_data": {{ "{MARKER}": "{kind}", "{SIZE}": "{size}" }},
      "minecraft:item_name": {{ "text": "{name}", "color": "gold" }},
      "minecraft:lore": [
        {{ "text": "Size {size}", "color": "yellow", "italic": false }},
        {{ "text": "Rename it in an anvil, then launch it:", "color": "gray", "italic": false }},
        {{ "text": "the name is written in the sky {how}.", "color": "gray", "italic": false }}
      ],
      "minecraft:enchantment_glint_override": true,
      "minecraft:fireworks": {{
        "flight_duration": {flight},
        "explosions": [
          {{ "shape": "burst", "colors": [16766720, 16777215], "fade_colors": [16733525], "has_twinkle": true }}
        ]
      }}
    }}
  }}
}}"##
    )
}

/// The two kinds: (path, ingredient, marker, name, how it's written). Each has a recipe per
/// size, 1 to 3 gunpowder.
const KINDS: [(&str, &str, &str, &str, &str); 2] = [
    ("letter_firework", "#minecraft:coals", "letter", "Vertical Letter Firework", "standing up, facing you"),
    ("flat_letter_firework", "minecraft:stick", "flat", "Horizontal Letter Firework", "flat overhead, facing down at you"),
];

/// Every recipe: (recipe path, its JSON).
fn recipes() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (path, extra, kind, name, how) in KINDS {
        for size in 1..=3u8 {
            let path = if size == 1 { path.to_owned() } else { format!("{path}_size_{size}") };
            out.push((path, recipe(extra, kind, name, how, size)));
        }
    }
    out
}

/// Puts a recipe in every player's recipe book on their first tick in the world (vanilla's
/// `minecraft:tick` trigger), so it shows in the inventory's 2x2 grid and the crafting table
/// whatever they hold.
fn unlock(path: &str) -> String {
    format!(
        r##"{{
  "parent": "minecraft:recipes/root",
  "criteria": {{
    "joined": {{ "trigger": "minecraft:tick" }}
  }},
  "requirements": [["joined"]],
  "rewards": {{ "recipes": ["{MOD_ID}:{path}"] }}
}}"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Compound;

    fn compound(entries: Vec<(&str, Tag)>) -> Tag {
        Tag::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    fn rocket(components: Vec<(&str, Tag)>) -> Compound {
        let Tag::Compound(nbt) = compound(vec![(
            "FireworksItem",
            compound(vec![
                ("id", Tag::String("minecraft:firework_rocket".into())),
                ("components", compound(components)),
            ]),
        )]) else {
            unreachable!()
        };
        nbt
    }

    fn marker() -> (&'static str, Tag) {
        (
            "minecraft:custom_data",
            compound(vec![("firework_letters", Tag::String("letter".into()))]),
        )
    }

    #[test]
    fn reads_an_anvil_name() {
        let nbt = rocket(vec![marker(), ("minecraft:custom_name", Tag::String("2027".into()))]);
        assert_eq!(letter_name(&nbt), Some(letters("2027", false, 1)));
    }

    #[test]
    fn reads_a_styled_name() {
        let name = compound(vec![
            ("text", Tag::String("Happy ".into())),
            ("extra", Tag::List(vec![Tag::String("2027".into())])),
        ]);
        let nbt = rocket(vec![marker(), ("minecraft:custom_name", name)]);
        assert_eq!(letter_name(&nbt), Some(letters("Happy 2027", false, 1)));
    }

    #[test]
    fn ignores_plain_and_unnamed_rockets() {
        let plain = rocket(vec![("minecraft:custom_name", Tag::String("2027".into()))]);
        assert_eq!(letter_name(&plain), None);
        let unnamed = rocket(vec![marker()]);
        assert_eq!(letter_name(&unnamed), None);
    }

    #[test]
    fn reads_the_flat_kind() {
        let marker = (
            "minecraft:custom_data",
            compound(vec![("firework_letters", Tag::String("flat".into()))]),
        );
        let nbt = rocket(vec![marker, ("minecraft:custom_name", Tag::String("2027".into()))]);
        assert_eq!(letter_name(&nbt), Some(letters("2027", true, 1)));
    }

    #[test]
    fn reads_the_size() {
        let marker = (
            "minecraft:custom_data",
            compound(vec![
                ("firework_letters", Tag::String("letter".into())),
                ("size", Tag::String("3".into())),
            ]),
        );
        let nbt = rocket(vec![marker, ("minecraft:custom_name", Tag::String("2027".into()))]);
        assert_eq!(letter_name(&nbt), Some(letters("2027", false, 3)));
    }

    fn letters(text: &str, flat: bool, size: u8) -> Letters {
        Letters {
            text: text.to_owned(),
            flat,
            size,
        }
    }

    #[test]
    fn pack_files_are_objects() {
        let all = recipes();
        assert_eq!(all.len(), 6);
        for (path, json) in all {
            for text in [json, unlock(&path)] {
                let t = text.trim();
                assert!(t.starts_with('{') && t.ends_with('}'));
                assert_eq!(t.matches('{').count(), t.matches('}').count());
            }
        }
    }
}

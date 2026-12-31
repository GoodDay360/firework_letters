//! Text to a show of vanilla particles and sounds, so a vanilla client sees and hears it with
//! nothing installed.
//!
//! `Show::new` lays the text out once (5x7 font, on a plane turned to the viewer); `Show::tick`
//! plays it, one server tick at a time:
//! 1. reveal: each character pops in `REVEAL_EVERY` ticks after the last, with a small spark
//!    burst and a note-block chime whose pitch climbs along the text;
//! 2. hold: the whole text glows in coloured dust, with end-rod sparkles running across it,
//!    a level-up chime and a twinkle when the last character is in;
//! 3. dissolve: every lit pixel bursts into falling firework sparks, with a crackle.
//!
//! Particles are sent forced (512 blocks, whatever the player's particle setting), so a rocket
//! high in the sky is still seen from the ground.
use mod_api::{LevelRef, ParticleKey, ParticleOptions, ServerHost, SoundSource};

use crate::font;

/// Blocks per font pixel at size 1, and how much each extra gunpowder adds.
const PIXEL: f64 = 0.5;
const PIXEL_PER_SIZE: f64 = 0.25;
/// Characters per line before the text wraps at a space.
pub const LINE_CHARS: usize = 12;
/// Ticks between two characters popping in.
const REVEAL_EVERY: u32 = 2;
/// Ticks the whole text stays up after the last character.
const HOLD_TICKS: u32 = 60;
/// Ticks between redraws (dust lasts about a second; this keeps it solid).
const REDRAW_EVERY: u32 = 3;
/// Dust size at size 1 and per extra gunpowder, vanilla's limit being 4.
const DUST_SCALE: f32 = 2.0;
const DUST_PER_SIZE: f32 = 0.6;
/// Sound volume: above 1 it carries 16 blocks per unit.
const LOUD: f32 = 5.0;

/// New Year colours: gold, white, red, cyan, magenta, lime.
pub const PALETTE: [[f32; 3]; 6] = [
    [1.0, 0.82, 0.2],
    [1.0, 1.0, 1.0],
    [1.0, 0.25, 0.25],
    [0.3, 0.9, 1.0],
    [1.0, 0.35, 0.9],
    [0.5, 1.0, 0.35],
];

/// The vanilla particle types the show uses, requested at registration.
#[derive(Clone, Copy)]
pub struct Particles {
    pub dust: ParticleKey,
    pub end_rod: ParticleKey,
    pub firework: ParticleKey,
}

/// One character on the plane.
struct Glyph {
    points: Vec<[f64; 3]>,
    centre: [f64; 3],
    colour: usize,
}

pub struct Show {
    pub dimension: String,
    glyphs: Vec<Glyph>,
    dust_scale: f32,
    centre: [f64; 3],
    age: u32,
}

impl Show {
    /// `text` around `centre`, read by someone looking along `facing` (a horizontal unit
    /// vector, x and z). `None` when nothing in it can be drawn.
    /// `flat` lays the text in a horizontal plane overhead, readable from below, instead of on
    /// an upright plane; `size` (1 to 3, the rocket's gunpowder) scales the letters.
    pub fn new(
        dimension: String,
        text: &str,
        flat: bool,
        size: u8,
        centre: [f64; 3],
        facing: [f64; 2],
    ) -> Option<Self> {
        let extra = size.clamp(1, 3) - 1;
        let pixel = PIXEL + PIXEL_PER_SIZE * f64::from(extra);
        let glyphs = place(text, flat, pixel, centre, facing);
        (!glyphs.is_empty()).then_some(Self {
            dimension,
            glyphs,
            dust_scale: (DUST_SCALE + DUST_PER_SIZE * f32::from(extra)).min(4.0),
            centre,
            age: 0,
        })
    }

    fn revealed_at(&self) -> u32 {
        self.glyphs.len() as u32 * REVEAL_EVERY
    }

    fn ends_at(&self) -> u32 {
        self.revealed_at() + HOLD_TICKS
    }

    /// Whether the show is over.
    pub fn done(&self) -> bool {
        self.age > self.ends_at()
    }

    /// Plays this tick of the show.
    pub fn tick(&mut self, host: &mut dyn ServerHost, keys: Particles) {
        let age = self.age;
        self.age += 1;
        let Some(level) = host.level(&self.dimension) else {
            return;
        };
        if age == 0 {
            sound(host, level, self.centre, "minecraft:entity.firework_rocket.large_blast_far", 0.9);
            let gold = ParticleOptions::dust(keys.dust, PALETTE[0], 3.0);
            level.send_particles_forced(host, &gold, None, self.centre, [3.0, 2.0, 3.0], 0.0, 60);
        }
        // A character pops in.
        if age % REVEAL_EVERY == 0 {
            let i = (age / REVEAL_EVERY) as usize;
            if let Some(glyph) = self.glyphs.get(i) {
                let sparks = ParticleOptions::simple(keys.firework);
                level.send_particles_forced(host, &sparks, None, glyph.centre, [0.6, 0.9, 0.6], 0.08, 14);
                sound(host, level, glyph.centre, "minecraft:block.note_block.chime", note_pitch(i));
                self.draw_glyph(host, level, keys, i);
            }
        }
        let revealed = self.revealed_at();
        if age == revealed {
            sound(host, level, self.centre, "minecraft:entity.player.levelup", 1.4);
            sound(host, level, self.centre, "minecraft:entity.firework_rocket.twinkle_far", 1.0);
        }
        if age == revealed + HOLD_TICKS / 2 {
            sound(host, level, self.centre, "minecraft:entity.firework_rocket.twinkle_far", 1.2);
        }
        // Keep what's in glowing, with sparkles running across it.
        if age % REDRAW_EVERY == 0 {
            let shown = ((age / REVEAL_EVERY) as usize + 1).min(self.glyphs.len());
            for i in 0..shown {
                // The popping one was drawn above.
                if age % REVEAL_EVERY == 0 && i == (age / REVEAL_EVERY) as usize {
                    continue;
                }
                self.draw_glyph(host, level, keys, i);
            }
            let rod = ParticleOptions::simple(keys.end_rod);
            let mut k = 0usize;
            for glyph in &self.glyphs[..shown] {
                for point in &glyph.points {
                    if (k + age as usize) % 7 == 0 {
                        level.send_particles_forced(host, &rod, None, *point, [0.05; 3], 0.0, 1);
                    }
                    k += 1;
                }
            }
        }
        // The end: every pixel bursts into falling sparks.
        if age == self.ends_at() {
            sound(host, level, self.centre, "minecraft:entity.firework_rocket.blast_far", 0.7);
            sound(host, level, self.centre, "minecraft:entity.firework_rocket.twinkle_far", 0.8);
            let sparks = ParticleOptions::simple(keys.firework);
            for glyph in &self.glyphs {
                for point in &glyph.points {
                    level.send_particles_forced(host, &sparks, None, *point, [0.1; 3], 0.03, 1);
                }
            }
        }
    }

    fn draw_glyph(&self, host: &mut dyn ServerHost, level: LevelRef, keys: Particles, i: usize) {
        let glyph = &self.glyphs[i];
        let dust = ParticleOptions::dust(keys.dust, PALETTE[glyph.colour], self.dust_scale);
        for point in &glyph.points {
            level.send_particles_forced(host, &dust, None, *point, [0.0; 3], 0.0, 1);
        }
    }
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3], id: &str, pitch: f32) {
    level.play_sound(host, id, at, SoundSource::Ambient, LOUD, pitch);
}

/// Note-block pitch for the `i`th character: a major scale up from F#, wrapping after two
/// octaves (vanilla's note range is 0.5 to 2.0).
fn note_pitch(i: usize) -> f32 {
    const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let step = i % 14;
    let semitone = SCALE[step % 7] + 12 * (step / 7) as i32;
    2f32.powf((semitone - 12) as f32 / 12.0)
}

/// `text` split into lines of at most `LINE_CHARS`, at spaces where it can.
pub fn wrap(text: &str) -> Vec<Vec<char>> {
    let mut lines: Vec<Vec<char>> = Vec::new();
    let mut line: Vec<char> = Vec::new();
    for word in text.split_whitespace() {
        let word: Vec<char> = word.chars().collect();
        for chunk in word.chunks(LINE_CHARS) {
            let need = usize::from(!line.is_empty()) + chunk.len();
            if line.len() + need > LINE_CHARS && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.extend_from_slice(chunk);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Each drawable character of `text` as lit pixels centred on (0, 0), in font pixels: x to
/// the right, y up. In reading order.
pub fn layout(text: &str) -> Vec<Vec<(f64, f64)>> {
    let lines = wrap(text);
    let line_h = (font::HEIGHT + 2) as f64;
    let total_h = lines.len() as f64 * line_h - 2.0;
    let mut out = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let width = (line.len() * (font::WIDTH + 1)) as f64 - 1.0;
        let top = total_h / 2.0 - row as f64 * line_h;
        for (col, c) in line.iter().enumerate() {
            let Some(rows) = font::glyph(*c) else { continue };
            let left = col as f64 * (font::WIDTH + 1) as f64 - width / 2.0;
            let mut pixels = Vec::new();
            for (y, bits) in rows.iter().enumerate() {
                for x in 0..font::WIDTH {
                    if bits & (1 << (font::WIDTH - 1 - x)) != 0 {
                        pixels.push((left + x as f64 + 0.5, top - y as f64 - 0.5));
                    }
                }
            }
            if !pixels.is_empty() {
                out.push(pixels);
            }
        }
    }
    out
}

/// Puts the text around `centre` for a viewer looking along `facing` (horizontal, x and z).
/// Upright: on the vertical plane across their view, text up being world up. Flat: on the
/// horizontal plane through `centre`, seen from below. Someone looking up has the top of their
/// view toward their back, so text up points back along `facing`, and text right stays their
/// right; that reads the right way round from underneath.
fn place(text: &str, flat: bool, pixel: f64, centre: [f64; 3], facing: [f64; 2]) -> Vec<Glyph> {
    // The viewer's right: (-fz, fx).
    let right = [-facing[1], facing[0]];
    let at = |x: f64, y: f64| {
        let (up_x, up_y, up_z) = if flat {
            (-facing[0], 0.0, -facing[1])
        } else {
            (0.0, 1.0, 0.0)
        };
        [
            centre[0] + (right[0] * x + up_x * y) * pixel,
            centre[1] + up_y * y * pixel,
            centre[2] + (right[1] * x + up_z * y) * pixel,
        ]
    };
    layout(text)
        .into_iter()
        .enumerate()
        .map(|(i, pixels)| {
            let n = pixels.len() as f64;
            let (sx, sy) = pixels.iter().fold((0.0, 0.0), |(a, b), p| (a + p.0, b + p.1));
            Glyph {
                points: pixels.iter().map(|p| at(p.0, p.1)).collect(),
                centre: at(sx / n, sy / n),
                colour: i % PALETTE.len(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_long_names_at_spaces() {
        let lines: Vec<String> = wrap("HAPPY NEW YEAR 2027")
            .iter()
            .map(|l| l.iter().collect())
            .collect();
        assert_eq!(lines, ["HAPPY NEW", "YEAR 2027"]);
    }

    #[test]
    fn layout_is_centred() {
        let glyphs = layout("2027");
        assert_eq!(glyphs.len(), 4);
        let xs = glyphs.iter().flatten().map(|p| p.0);
        let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        assert!((lo + hi).abs() < 1e-9);
    }

    #[test]
    fn reads_left_to_right_for_the_viewer() {
        // A viewer south of the burst looks north (-z): the first character is to the west.
        let glyphs = place("10", false, PIXEL, [0.0, 100.0, 0.0], [0.0, -1.0]);
        assert!(glyphs[0].points.iter().all(|p| p[0] < 0.0));
        assert!(glyphs[1].points.iter().all(|p| p[0] > 0.0));
    }

    #[test]
    fn notes_stay_in_vanillas_range() {
        for i in 0..40 {
            let p = note_pitch(i);
            assert!((0.5..=2.0).contains(&p), "{i}: {p}");
        }
        assert!(note_pitch(1) > note_pitch(0));
    }

    #[test]
    fn a_show_ends() {
        let dim = || "minecraft:overworld".to_owned();
        let show = Show::new(dim(), "2027", false, 1, [0.0; 3], [0.0, -1.0]).unwrap();
        assert_eq!(show.ends_at(), 4 * REVEAL_EVERY + HOLD_TICKS);
        assert!(Show::new(dim(), "   ", false, 1, [0.0; 3], [0.0, -1.0]).is_none());
    }

    #[test]
    fn more_gunpowder_is_bigger() {
        let width = |size: u8| {
            let show = Show::new("d".into(), "2027", false, size, [0.0; 3], [0.0, -1.0]).unwrap();
            let xs = show.glyphs.iter().flat_map(|g| g.points.iter().map(|p| p[0]));
            let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            hi - lo
        };
        assert!(width(1) < width(2) && width(2) < width(3));
        assert_eq!(width(3), width(9));
    }

    #[test]
    fn flat_lies_level_and_reads_from_below() {
        // Viewer faces north (-z) and looks up: right is east (+x), the top of the view is
        // south (+z).
        let glyphs = place("1", true, PIXEL, [0.0, 100.0, 0.0], [0.0, -1.0]);
        let points = &glyphs[0].points;
        assert!(points.iter().all(|p| (p[1] - 100.0).abs() < 1e-9));
        // The top of "1" (its first row) is the southmost part.
        let max_z = points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let min_z = points.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        assert!(max_z - min_z > 2.0);
        let two = place("10", true, PIXEL, [0.0, 100.0, 0.0], [0.0, -1.0]);
        assert!(two[0].points.iter().all(|p| p[0] < 0.0));
        assert!(two[1].points.iter().all(|p| p[0] > 0.0));
        // "1" has its flag at the top left: the south row has a pixel left of the stem.
        let south: Vec<_> = points.iter().filter(|p| (p[2] - max_z).abs() < 1e-9).collect();
        let north: Vec<_> = points.iter().filter(|p| (p[2] - min_z).abs() < 1e-9).collect();
        assert!(south.len() < north.len(), "the base of 1 is wider than its top");
    }
}

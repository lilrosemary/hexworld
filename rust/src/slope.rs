//! Reshaping sharp steps of the terrain (cave walls, cliffs) into uneven
//! slopes, the math of the editor's Slope tool.

use godot::classes::Curve;
use godot::classes::curve::TangentMode;
use godot::prelude::*;

use crate::tile;

/// Height differences smaller than this (levels) aren't a step.
const MIN_STEP: i64 = 2;

/// Size of the bulges and hollows made by [`SlopeOptions::variation`], in
/// tiles.
const VARIATION_SIZE: f64 = 3.;

/// Default [`SlopeOptions::curve`]: a 0, 0, 10, 10, 10 step becomes
/// 0, 1, 6, 7, 10 without noise.
const DEFAULT_CURVE: [(f32, f32); 6] = [(0., 0.), (0.2, 0.), (0.4, 0.1), (0.6, 0.6), (0.8, 0.7), (1., 1.)];

/// Options of the Slope tool.
#[derive(Clone, Debug)]
pub struct SlopeOptions {
    /// Number of tiles the slope spans, half of them on each side of the step
    pub width: i64,
    /// How far (tiles) the slope moves back and forth along the wall
    pub variation: f64,
    /// How much (tiles) the single tiles differ from the slope. Up to 0.5
    /// the slope never goes down on the way up.
    pub roughness: f64,
    pub seed: i64,
    /// Height (0 = foot, 1 = top) by the position across the slope (0 to 1)
    pub curve: Option<Gd<Curve>>,
}

impl Default for SlopeOptions {
    fn default() -> Self {
        Self {
            width: 5,
            variation: 1.,
            roughness: 0.4,
            seed: 0,
            curve: None,
        }
    }
}

impl SlopeOptions {
    /// Height the tile at `coord` gets. `height_at` gives heights of the
    /// terrain before it was sloped. Depends only on those, so a wall can be
    /// sloped in several strokes. Tiles outside of a slope keep their height.
    pub fn height(
        &self,
        coord: Vector3i,
        height_at: impl Fn(Vector3i) -> Option<i64>,
        curve: impl Fn(f64) -> f64,
    ) -> i64 {
        let own = height_at(coord).unwrap_or(coord.y as i64);
        let half = self.width as f64 / 2.;
        // a tile this far from the step may still be moved onto the slope
        let range = (half + self.variation.abs() + self.roughness.abs() + 0.5).floor() as i64;
        let around: Vec<(i64, i64)> = (-range..=range)
            .flat_map(|x| (-range..=range).map(move |z| coord + Vector3i::new(x as i32, 0, z as i32)))
            .filter(|other| tile::distance(coord, *other) <= range)
            .filter_map(|other| Some((tile::distance(coord, other), height_at(other)?)))
            .collect();
        let low = around.iter().map(|(_, height)| *height).min().unwrap_or(own);
        let high = around.iter().map(|(_, height)| *height).max().unwrap_or(own);
        if high - low < MIN_STEP {
            return own;
        }
        let is_top = |height: i64| height * 2 > low + high;
        let Some(distance) = around
            .iter()
            .filter(|(_, height)| is_top(*height) != is_top(own))
            .map(|(distance, _)| *distance)
            .min()
        else {
            return own;
        };
        // tiles from the step (the edge between the two sides)
        let from_step = (distance as f64 - 0.5) * if is_top(own) { 1. } else { -1. };
        let noise = self.variation * smooth_noise(coord, self.seed)
            + self.roughness * random(coord.x as i64, coord.z as i64, self.seed ^ 0x5eed);
        let progress = 0.5 + (from_step + noise) / self.width.max(1) as f64;
        if progress <= 0. || progress >= 1. {
            // flat past the slope's ends, but a tile on the other side of
            // the step doesn't stay behind
            return match (progress >= 1., is_top(own)) {
                (true, false) => high,
                (false, true) => low,
                _ => own,
            };
        }
        low + ((high - low) as f64 * curve(progress)).round() as i64
    }
}

pub fn default_curve() -> Gd<Curve> {
    let mut curve = Curve::new_gd();
    reset_curve(&mut curve);
    curve
}

/// Make the curve the default one again.
pub fn reset_curve(curve: &mut Gd<Curve>) {
    curve.clear_points();
    for (x, y) in DEFAULT_CURVE {
        curve
            .add_point_ex(Vector2::new(x, y))
            .left_mode(TangentMode::LINEAR)
            .right_mode(TangentMode::LINEAR)
            .done();
    }
}

/// Noise changing smoothly over [`VARIATION_SIZE`] tiles, -1 to 1.
fn smooth_noise(coord: Vector3i, seed: i64) -> f64 {
    let x = (coord.x as f64 + coord.z as f64 * 0.5) / VARIATION_SIZE;
    let y = coord.z as f64 * 0.75f64.sqrt() / VARIATION_SIZE;
    let (cell_x, cell_y) = (x.floor(), y.floor());
    let smooth = |t: f64| t * t * (3. - 2. * t);
    let (tx, ty) = (smooth(x - cell_x), smooth(y - cell_y));
    let at = |dx: i64, dy: i64| random(cell_x as i64 + dx, cell_y as i64 + dy, seed);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    lerp(lerp(at(0, 0), at(1, 0), tx), lerp(at(0, 1), at(1, 1), tx), ty)
}

/// Random number -1 to 1, always the same for the same arguments.
fn random(x: i64, y: i64, seed: i64) -> f64 {
    let mut hash = seed as u64;
    for value in [x, y] {
        // splitmix64
        hash = (hash ^ value as u64).wrapping_add(0x9e3779b97f4a7c15);
        hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d049bb133111eb);
        hash ^= hash >> 31;
    }
    (hash >> 11) as f64 / (1u64 << 53) as f64 * 2. - 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wall of 10 from x = 2 on
    fn wall(coord: Vector3i) -> Option<i64> {
        Some(if coord.x >= 2 { 10 } else { 0 })
    }

    fn default_curve(x: f64) -> f64 {
        let points = DEFAULT_CURVE.map(|(x, y)| (x as f64, y as f64));
        let pair = points.windows(2).find(|pair| x <= pair[1].0).unwrap();
        let t = (x - pair[0].0) / (pair[1].0 - pair[0].0);
        pair[0].1 + (pair[1].1 - pair[0].1) * t
    }

    fn row(options: &SlopeOptions, z: i32) -> Vec<i64> {
        (-6..10)
            .map(|x| options.height(Vector3i::new(x, 0, z), wall, default_curve))
            .collect()
    }

    #[test]
    fn step_follows_the_curve() {
        let options = SlopeOptions {
            variation: 0.,
            roughness: 0.,
            ..Default::default()
        };
        for z in -5..5 {
            assert_eq!(row(&options, z)[6..11], [0, 1, 6, 7, 10]);
        }
    }

    #[test]
    fn rows_differ_but_rise() {
        let options = SlopeOptions {
            variation: 0.,
            roughness: 0.5,
            ..Default::default()
        };
        let rows: Vec<_> = (-10..10).map(|z| row(&options, z)).collect();
        assert!(rows.iter().all(|row| row.is_sorted()), "{rows:?}");
        assert!(rows.iter().any(|row| *row != rows[0]));
    }

    #[test]
    fn far_tiles_stay() {
        let options = SlopeOptions::default();
        for z in -20..20 {
            let row = row(&options, z);
            assert_eq!(row[..4], [0; 4]);
            assert_eq!(row[12..], [10; 4]);
        }
    }

    #[test]
    fn seed_changes_the_wall() {
        let options = SlopeOptions::default();
        let other = SlopeOptions {
            seed: 1,
            ..Default::default()
        };
        let rows = |options| (-10..10).map(|z| row(options, z)).collect::<Vec<_>>();
        assert_eq!(rows(&options), rows(&options));
        assert_ne!(rows(&options), rows(&other));
    }

    #[test]
    fn low_steps_and_edges_stay() {
        let options = SlopeOptions::default();
        let stairs = |coord: Vector3i| Some(if coord.x >= 2 { 1 } else { 0 });
        assert_eq!(options.height(Vector3i::new(2, 0, 0), stairs, default_curve), 1);
        // no tiles around
        let alone = |coord: Vector3i| (coord == Vector3i::ZERO).then_some(7);
        assert_eq!(options.height(Vector3i::ZERO, alone, default_curve), 7);
    }
}

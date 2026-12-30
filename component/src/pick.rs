//! Picking a sprite by what is drawn, not by its box: a ray that passes through
//! a visibly transparent part of a sprite's image misses it, so the sprite
//! behind (or the empty world) is what a click selects.
//!
//! The image's alpha is read once per file into a bitmap of at most
//! [`MAX_SIDE`] texels a side (a larger image is sampled, not averaged: a
//! click needs a yes or a no) and kept, so a click after the first costs a few
//! lookups per sprite on the clicked object.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pulsar_scenedb::{Entity, World};

use crate::Sprite2DComponent;

/// The longest side of a kept bitmap.
const MAX_SIDE: u32 = 512;
/// The least alpha (of 255) that counts as drawn.
const OPAQUE_ENOUGH: u8 = 13;

/// The alpha of an image, one byte a texel, rows top to bottom.
pub struct AlphaMask {
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

impl AlphaMask {
    /// An image's alpha, sampled down to [`MAX_SIDE`] a side; `None` when the
    /// file cannot be decoded.
    fn load(path: &Path) -> Option<Self> {
        let image = image::open(path).ok()?.into_rgba8();
        let (width, height) = image.dimensions();
        let (kept_w, kept_h) = (width.min(MAX_SIDE), height.min(MAX_SIDE));
        let mut alpha = Vec::with_capacity((kept_w * kept_h) as usize);
        for y in 0..kept_h {
            for x in 0..kept_w {
                let (sx, sy) = (x * width / kept_w, y * height / kept_h);
                alpha.push(image.get_pixel(sx, sy)[3]);
            }
        }
        Some(Self {
            width: kept_w,
            height: kept_h,
            alpha,
        })
    }

    /// Whether the image is drawn at `(u, v)` (`0..1`, `v` down) in the
    /// rectangle `[u0, v0, u1, v1]` of the image the current frame shows.
    pub fn drawn_at(&self, u: f32, v: f32, rect: [f32; 4]) -> bool {
        let su = rect[0] + (rect[2] - rect[0]) * u;
        let sv = rect[1] + (rect[3] - rect[1]) * v;
        if !(0.0..=1.0).contains(&su) || !(0.0..=1.0).contains(&sv) {
            return false;
        }
        let x = ((su * self.width as f32) as u32).min(self.width - 1);
        let y = ((sv * self.height as f32) as u32).min(self.height - 1);
        self.alpha[(y * self.width + x) as usize] >= OPAQUE_ENOUGH
    }
}

/// The bitmaps already read, by image file; `None` is a file that failed (not
/// tried again).
static MASKS: parking_lot::Mutex<Option<HashMap<PathBuf, Option<Arc<AlphaMask>>>>> =
    parking_lot::Mutex::new(None);

fn mask_of(path: &Path) -> Option<Arc<AlphaMask>> {
    let mut held = MASKS.lock();
    held.get_or_insert_with(HashMap::new)
        .entry(path.to_owned())
        .or_insert_with(|| AlphaMask::load(path).map(Arc::new))
        .clone()
}

impl Sprite2DComponent {
    /// The rectangle `[u0, v0, u1, v1]` of the image the current frame shows,
    /// before the flips.
    fn frame_rect(&self) -> [f32; 4] {
        let columns = self.atlas_columns.max(1);
        let rows = self.atlas_rows.max(1);
        let frame = self.atlas_frame.clamp(0, columns * rows - 1);
        let (column, row) = (frame % columns, frame / columns);
        let (du, dv) = (1.0 / columns as f32, 1.0 / rows as f32);
        [
            column as f32 * du,
            row as f32 * dv,
            (column + 1) as f32 * du,
            (row + 1) as f32 * dv,
        ]
    }

    /// Whether the sprite is drawn at `point`, in the sprite's owner's local
    /// space (the plane `z = 0`). `None` while its image is not loaded (the
    /// caller falls back to the box).
    fn drawn_at(&self, point: glam::Vec2) -> Option<bool> {
        let image = self
            .image
            .image_for(helio_component::texture_assets::texture_asset_id_of(
                &self.texture,
            ))?;
        let mask = mask_of(image.source())?;
        let [cx, cy] = self.pivot_offset();
        let (width, height) = (self.width.max(0.0), self.height.max(0.0));
        if !(width > 0.0 && height > 0.0) {
            return Some(false);
        }
        let mut u = (point.x - (cx - width * 0.5)) / width;
        let mut v = 1.0 - (point.y - (cy - height * 0.5)) / height;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return Some(false);
        }
        if self.flip_x {
            u = 1.0 - u;
        }
        if self.flip_y {
            v = 1.0 - v;
        }
        Some(mask.drawn_at(u, v, self.frame_rect()))
    }
}

/// A ray in `object`'s local space against its enabled sprites' drawn pixels:
/// `Some(Some(t))` for the nearest sprite it meets where the image is drawn,
/// `Some(None)` for a miss, `None` when a sprite's image is not loaded yet
/// (picking falls back to the sprite's box).
pub fn sprite2d_hit(
    world: &World,
    object: Entity,
    origin: glam::Vec3,
    direction: glam::Vec3,
) -> Option<Option<f32>> {
    use pulsar_world_registry::pulsar_scene_model::attachments::enabled_components_of;
    if direction.z.abs() < 1e-8 {
        return Some(None);
    }
    let t = -origin.z / direction.z;
    if t < 0.0 {
        return Some(None);
    }
    let point = (origin + direction * t).truncate();
    let mut any = false;
    let mut nearest: Option<f32> = None;
    for (_, sprite) in enabled_components_of::<Sprite2DComponent>(world, object) {
        any = true;
        match sprite.drawn_at(point) {
            Some(true) => {
                // All sprites share the plane, so the draw order stands in
                // for the distance: the one drawn on top is the nearer, and a
                // click selects what it shows.
                let front = (sprite.sort_key() / 20_000.0).tanh() * 0.04;
                let hit = t - front;
                nearest = Some(nearest.map_or(hit, |held: f32| held.min(hit)));
            }
            Some(false) => {}
            None => return None,
        }
    }
    // A tilemap is met where a cell is painted.
    for (_, tilemap) in enabled_components_of::<crate::Tilemap2DComponent>(world, object) {
        any = true;
        let painted = tilemap
            .cell_at(point.x, point.y)
            .is_some_and(|(x, y)| tilemap.map.get(x, y) != 0);
        if painted {
            let front = (tilemap.sort_key() / 20_000.0).tanh() * 0.04;
            let hit = t - front;
            nearest = Some(nearest.map_or(hit, |held: f32| held.min(hit)));
        }
    }
    any.then_some(nearest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask() -> AlphaMask {
        // 2 x 2: opaque on the left column, clear on the right.
        AlphaMask {
            width: 2,
            height: 2,
            alpha: vec![255, 0, 255, 0],
        }
    }

    #[test]
    fn clear_texels_are_not_drawn() {
        let mask = mask();
        let whole = [0.0, 0.0, 1.0, 1.0];
        assert!(mask.drawn_at(0.25, 0.5, whole));
        assert!(!mask.drawn_at(0.75, 0.5, whole));
    }

    #[test]
    fn a_frame_of_a_sheet_reads_its_own_part() {
        let mask = mask();
        // The right half of the image is the frame: all clear.
        assert!(!mask.drawn_at(0.5, 0.5, [0.5, 0.0, 1.0, 1.0]));
        assert!(mask.drawn_at(0.5, 0.5, [0.0, 0.0, 0.5, 1.0]));
    }
}

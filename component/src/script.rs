//! Sprites as scripts see them, beside their properties: playing a sheet and
//! asking whether a point is on a sprite.

use glam::{DVec2, Vec3};
use pulsar_scene_model::attachments::owner_of;
use pulsar_scene_model::hierarchy_transform::world_matrix_of;
use pulsar_scenedb::{Entity, World, component_methods};

use crate::{Sprite2DComponent, SpriteComponent, Tilemap2DComponent, cell_of, tile_of};

/// Whether `point` is on the quad of `size` whose centre lies `offset` from an
/// origin at `origin`, all scaled by `scale` and turned by `roll` radians.
fn on_quad(
    point: DVec2,
    origin: DVec2,
    roll: f64,
    scale: DVec2,
    offset: DVec2,
    size: DVec2,
) -> bool {
    if scale.x == 0.0 || scale.y == 0.0 {
        return false;
    }
    let local = DVec2::from_angle(-roll).rotate(point - origin) / scale;
    (local - offset).abs().cmple(size * 0.5).all()
}

#[component_methods]
impl Sprite2DComponent {
    /// Plays the sheet at `frames_per_second`.
    #[world_method(category = "Sprite")]
    fn play_sheet(world: &mut World, entity: Entity, frames_per_second: f32) -> Result<(), String> {
        let mut sprite = world
            .get_mut::<Sprite2DComponent>(entity)
            .ok_or("Sprite2DComponent is missing")?;
        sprite.frames_per_second = frames_per_second.max(0.0);
        Ok(())
    }

    /// Stops playing and holds `frame` of the sheet, counted row by row from
    /// the top left.
    #[world_method(category = "Sprite")]
    fn show_frame(world: &mut World, entity: Entity, frame: i32) -> Result<(), String> {
        let mut sprite = world
            .get_mut::<Sprite2DComponent>(entity)
            .ok_or("Sprite2DComponent is missing")?;
        sprite.frames_per_second = 0.0;
        sprite.atlas_frame = frame.clamp(0, 65535);
        Ok(())
    }

    /// Whether `point` of the 2D world is on the sprite's quad (its
    /// transparent parts too). Parallax is not taken into account.
    #[world_method(pure, category = "Sprite")]
    fn contains(world: &World, entity: Entity, point: Vec3) -> Result<bool, String> {
        let sprite = world
            .get::<Sprite2DComponent>(entity)
            .ok_or("Sprite2DComponent is missing")?;
        let object = owner_of(world, entity).unwrap_or(entity);
        let at = world_matrix_of(world, object).ok_or("the sprite has no Transform")?;
        let (x, y) = (at.x_axis.truncate(), at.y_axis.truncate());
        Ok(sprite.enabled
            && on_quad(
                point.as_dvec3().truncate(),
                at.w_axis.truncate().truncate(),
                x.y.atan2(x.x),
                DVec2::new(x.length(), y.length()),
                glam::Vec2::from_array(sprite.pivot_offset()).as_dvec2(),
                DVec2::new(f64::from(sprite.width), f64::from(sprite.height)),
            ))
    }
}

#[component_methods]
impl SpriteComponent {
    /// Holds `frame` of the sheet, counted row by row from the top left.
    #[world_method(category = "Sprite")]
    fn show_frame(world: &mut World, entity: Entity, frame: i32) -> Result<(), String> {
        let mut sprite = world
            .get_mut::<SpriteComponent>(entity)
            .ok_or("SpriteComponent is missing")?;
        sprite.atlas_frame = frame.clamp(0, 65535);
        Ok(())
    }

    /// Whether the screen point (pixels from the view's centre, Y up) is on
    /// the sprite's quad.
    #[world_method(pure, category = "Sprite")]
    fn contains_screen_point(
        world: &World,
        entity: Entity,
        x: f32,
        y: f32,
    ) -> Result<bool, String> {
        let sprite = world
            .get::<SpriteComponent>(entity)
            .ok_or("SpriteComponent is missing")?;
        let object = owner_of(world, entity).unwrap_or(entity);
        let at = world_matrix_of(world, object).ok_or("the sprite has no Transform")?;
        let (across, up) = (at.x_axis.truncate(), at.y_axis.truncate());
        Ok(sprite.enabled
            && on_quad(
                DVec2::new(f64::from(x), f64::from(y)),
                at.w_axis.truncate().truncate(),
                across.y.atan2(across.x),
                DVec2::new(across.length(), up.length()),
                DVec2::ZERO,
                DVec2::new(f64::from(sprite.width), f64::from(sprite.height)),
            ))
    }
}

#[component_methods]
impl Tilemap2DComponent {
    /// Paints the cell `(x, y)` with `tile`, numbered from zero; a negative
    /// tile empties it.
    #[world_method(category = "Tilemap")]
    fn set_tile(
        world: &mut World,
        entity: Entity,
        x: i32,
        y: i32,
        tile: i32,
    ) -> Result<(), String> {
        let cell = u32::try_from(tile).map_or(0, |tile| cell_of(tile, false, false));
        let held = world
            .get::<Tilemap2DComponent>(entity)
            .ok_or("Tilemap2DComponent is missing")?
            .map
            .get(x, y);
        // Writing marks the component changed: only when the cell does.
        if held != cell
            && let Some(mut tilemap) = world.get_mut::<Tilemap2DComponent>(entity)
        {
            tilemap.map.set(x, y, cell);
        }
        Ok(())
    }

    /// The tile painted in the cell `(x, y)`, or -1 for an empty one.
    #[world_method(pure, category = "Tilemap")]
    fn tile_at(world: &World, entity: Entity, x: i32, y: i32) -> Result<i32, String> {
        let tilemap = world
            .get::<Tilemap2DComponent>(entity)
            .ok_or("Tilemap2DComponent is missing")?;
        Ok(tile_of(tilemap.map.get(x, y)).map_or(-1, |tile| tile as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_scaled_quad_is_hit_where_it_lies() {
        let on = |x: f64, y: f64| {
            on_quad(
                DVec2::new(x, y),
                DVec2::new(10.0, 0.0),
                std::f64::consts::FRAC_PI_2,
                DVec2::new(2.0, 1.0),
                DVec2::ZERO,
                DVec2::new(4.0, 2.0),
            )
        };
        // Turned a quarter, its long side stands up.
        assert!(on(10.0, 3.9));
        assert!(!on(13.9, 0.0));
    }
}

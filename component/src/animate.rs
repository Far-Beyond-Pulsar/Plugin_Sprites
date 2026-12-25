//! Playing a sprite sheet: the system that steps a [`Sprite2DComponent`]'s
//! `atlas_frame` at its `frames_per_second`, in the editor and in play, so a
//! sheet of frames (a bat, a torch, a coin) moves without a script.

use pulsar_world_registry::{System, SystemContext, systems::COMPONENTS};

use crate::Sprite2DComponent;

/// The animation system, run every frame while the class is registered.
pub const ANIMATE: System = System::new("pulsar.sprites.animate", run).after(&[COMPONENTS]);

/// Seconds since the first frame the system saw: one clock for every sheet, so
/// two bats of one sheet flap together unless their `frame_offset` differs.
static CLOCK: parking_lot::Mutex<f64> = parking_lot::Mutex::new(0.0);

/// The frame a sheet of `count` frames shows `seconds` in, at `fps`, shifted
/// by `offset` frames.
pub fn frame_at(seconds: f64, fps: f32, count: i32, offset: i32) -> i32 {
    let count = count.max(1);
    let step = (seconds * f64::from(fps.max(0.0))).floor() as i64 + i64::from(offset);
    step.rem_euclid(i64::from(count)) as i32
}

fn run(ctx: &mut SystemContext<'_>) {
    let seconds = {
        let mut clock = CLOCK.lock();
        *clock += f64::from(ctx.delta_seconds.max(0.0));
        *clock
    };
    let world = &mut *ctx.world;
    let due: Vec<(pulsar_scenedb::Entity, i32)> = world
        .query::<&Sprite2DComponent>()
        .filter_map(|(entity, sprite)| {
            if !sprite.enabled || sprite.frames_per_second <= 0.0 {
                return None;
            }
            let count = if sprite.frame_count > 0 {
                sprite.frame_count
            } else {
                sprite.atlas_columns.max(1) * sprite.atlas_rows.max(1)
            };
            let frame = frame_at(
                seconds,
                sprite.frames_per_second,
                count,
                sprite.frame_offset,
            );
            (frame != sprite.atlas_frame).then_some((entity, frame))
        })
        .collect();
    for (entity, frame) in due {
        if let Some(mut sprite) = world.get_mut::<Sprite2DComponent>(entity) {
            sprite.atlas_frame = frame;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::frame_at;

    #[test]
    fn a_sheet_loops_at_its_rate() {
        assert_eq!(frame_at(0.0, 10.0, 8, 0), 0);
        assert_eq!(frame_at(0.35, 10.0, 8, 0), 3);
        assert_eq!(frame_at(0.8, 10.0, 8, 0), 0);
    }

    #[test]
    fn the_offset_shifts_the_loop() {
        assert_eq!(frame_at(0.0, 10.0, 8, 3), 3);
        assert_eq!(frame_at(0.0, 10.0, 8, -1), 7);
    }
}

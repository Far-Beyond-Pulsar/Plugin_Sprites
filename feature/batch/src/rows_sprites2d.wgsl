// The 2D world's sprite placement (`helio_scene_join::Placement`): a sprite of
// the 2D world (`Sprite2DComponent`) at its owner's X and Y, turned by its
// roll, its size scaled by its X and Y scale. The row's pivot offset (the
// quad's centre from the owner's origin, unscaled) is scaled and turned with
// it, so a sprite pivots about the owner whatever its roll and scale. The
// owner's Z and other rotations do not apply (the layer and order sort). The
// position is relative to the frame's origin, as the frame camera the world is
// framed by is (`Placement::from_owner`).
fn placement_write(row: u32, output: u32) {
    let t = transforms[owners[row].owner_index];
    let scale = abs(object_scale(t));
    let roll = t.rotation[2] * 0.017453292519943295;
    let position = placed_position(t);
    let offset = vec2<f32>(
        bitcast<f32>(rows_out[output + 6u]),
        bitcast<f32>(rows_out[output + 7u]),
    ) * vec2<f32>(scale.x, scale.y);
    let c = cos(roll);
    let s = sin(roll);
    let placed = vec2<f32>(position.x, position.y)
        + vec2<f32>(offset.x * c - offset.y * s, offset.x * s + offset.y * c);
    rows_out[output] = bitcast<u32>(placed.x);
    rows_out[output + 1u] = bitcast<u32>(placed.y);
    rows_out[output + 2u] = bitcast<u32>(bitcast<f32>(rows_out[output + 2u]) * scale.x);
    rows_out[output + 3u] = bitcast<u32>(bitcast<f32>(rows_out[output + 3u]) * scale.y);
    rows_out[output + 4u] = bitcast<u32>(bitcast<f32>(rows_out[output + 4u]) + roll);
}

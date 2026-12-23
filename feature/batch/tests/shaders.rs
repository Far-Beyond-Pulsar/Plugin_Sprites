//! The batch's and the cull's shaders no other test validates, built as their
//! passes build them (no GPU needed): the selection mask drawer and the sort's
//! prepare step. The draw, cull and simulation shaders are
//! `helio-pass-sprite-cull`'s `sprite_instance_shaders`, the grid `world_grid`,
//! the placements `scene_rows`.

fn validate(name: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|error| panic!("{name}: {error:?}"));
}

#[test]
fn the_selection_mask_shader_validates() {
    let source = helio_core::shader::resolve_with(
        include_str!("../shaders/selection_mask.wgsl"),
        &[
            helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET,
            helio_scene_join::SCENE_JOIN_COMMON_SNIPPET,
        ],
    );
    validate("selection_mask.wgsl", &source);
}

#[test]
fn the_sort_prepare_shader_validates() {
    let source = helio_core::shader::resolve(include_str!("../../cull/shaders/sprite_sort.wgsl"));
    validate("sprite_sort.wgsl", &source);
}

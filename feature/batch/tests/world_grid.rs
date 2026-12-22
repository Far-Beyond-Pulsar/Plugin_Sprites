//! The 2D world's grid shader parses and validates (no GPU needed).

#[test]
fn the_grid_shader_validates() {
    let module =
        naga::front::wgsl::parse_str(include_str!("../shaders/world_grid.wgsl")).expect("parse");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("validate");
}

/// The grid pass reads the level's settings row in the shader, at the layout
/// of `World2DRow`.
#[test]
fn the_grid_shader_reads_the_settings_row() {
    let module =
        naga::front::wgsl::parse_str(include_str!("../shaders/world_grid.wgsl")).expect("parse");
    let row = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some("World2D"))
        .expect("the settings struct")
        .1;
    let naga::TypeInner::Struct { span, .. } = row.inner else {
        panic!("World2D is a struct");
    };
    assert_eq!(
        span as usize,
        std::mem::size_of::<helio_pass_sprite_batch::World2DRow>()
    );
}

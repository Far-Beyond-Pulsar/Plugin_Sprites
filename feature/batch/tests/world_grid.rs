//! The 2D world's grid shader parses and validates (no GPU needed).

#[test]
fn the_grid_shader_validates() {
    let module = naga::front::wgsl::parse_str(include_str!("../shaders/world_grid.wgsl")).expect("parse");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate");
}

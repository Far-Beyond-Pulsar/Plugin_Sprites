//! Where the programs of this crate declare the texture-demand buffer: the
//! feedback pass's group puts it (`MaterialBindingConfig::demand_binding` after
//! the table's own bindings), and the overlay, a shading pass, declares none
//! (a shader with a storage write has side effects, which switches off early
//! depth rejection). Both programs validate in both binding tiers.

use helio_mats::{
    declared_demand_binding, MaterialBindingConfig, MaterialBindingMode, ProgramRole,
};
use helio_pass_sprite_batch::scene_overlay_source;

fn tiers() -> [MaterialBindingConfig; 2] {
    [
        MaterialBindingConfig {
            mode: MaterialBindingMode::BindingArray,
            max_textures: 4,
        },
        MaterialBindingConfig {
            mode: MaterialBindingMode::Expanded,
            max_textures: 4,
        },
    ]
}

fn validate(name: &str, source: &str) -> naga::Module {
    let resolved = helio_core::shader::resolve_with(
        source,
        &[
            helio_pass_sprite_cull::SPRITE_INSTANCE_SNIPPET,
            helio_frame_api::canvas::MASK_WGSL,
        ],
    );
    let module = naga::front::wgsl::parse_str(&resolved)
        .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(&resolved)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|error| panic!("{name}: {error:?}"));
    module
}

#[test]
fn the_feedback_program_declares_the_demand_buffer_where_the_layout_binds_it() {
    let source = include_str!("../shaders/sprite_scene.wgsl");
    let [bindless, expanded] = tiers();
    // As declared (the binding-array form).
    let written = bindless.lower_scene_texture_table(source);
    assert_eq!(
        declared_demand_binding(&written),
        Some((1, bindless.demand_binding(0)))
    );
    // Lowered for the expanded table, the declaration moves with the layout.
    for config in tiers() {
        let program = scene_overlay_source(config, ProgramRole::Feedback);
        assert_eq!(
            declared_demand_binding(&program),
            Some((1, config.demand_binding(0)))
        );
    }
    assert_eq!(expanded.demand_binding(0), expanded.binding_count());
}

#[test]
fn the_overlay_declares_nothing_to_record_with() {
    for config in tiers() {
        let program = scene_overlay_source(config, ProgramRole::Shading);
        assert_eq!(declared_demand_binding(&program), None);
        assert!(!program.contains("atomic<u32>"), "{program}");
        assert!(!program.contains("texture_feedback_depth:"), "{program}");
    }
}

#[test]
fn both_programs_validate_in_both_tiers() {
    for config in tiers() {
        for role in [ProgramRole::Shading, ProgramRole::Feedback] {
            let program = scene_overlay_source(config, role);
            let module = validate(
                &format!("sprite scene {role:?} {:?}", config.mode),
                &program,
            );
            let fragments: Vec<_> = module
                .entry_points
                .iter()
                .filter(|entry| entry.stage == naga::ShaderStage::Fragment)
                .collect();
            // Both entries are in both programs; the feedback one has no output.
            let feedback = fragments.iter().find(|entry| entry.name == "fs_feedback");
            let feedback = feedback.expect("fs_feedback");
            assert!(
                feedback.function.result.is_none(),
                "the feedback entry writes nothing"
            );
            // The lit-mask entry is in both programs too.
            assert!(fragments.iter().any(|entry| entry.name == "fs_lit_mask"));
            let main = fragments.iter().find(|entry| entry.name == "fs_main");
            assert!(main.expect("fs_main").function.result.is_some());
        }
    }
}

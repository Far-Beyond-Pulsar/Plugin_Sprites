//! What the level editor calls this plugin's entries, in the current language (`locales/`).

pub fn level_type_name() -> String {
    rust_i18n::t!("Sprites.Level.TypeName").into_owned()
}

pub fn add_sprite() -> String {
    rust_i18n::t!("Sprites.QuickAdd.Sprite").into_owned()
}

pub fn add_world2d_sprite() -> String {
    rust_i18n::t!("Sprites.QuickAdd.World2DSprite").into_owned()
}

pub fn world2d_title() -> String {
    rust_i18n::t!("Sprites.World2D.Title").into_owned()
}

pub fn world2d_sidebar_missing() -> String {
    rust_i18n::t!("Sprites.World2D.SidebarMissing").into_owned()
}

pub fn world2d_missing_note() -> String {
    rust_i18n::t!("Sprites.World2D.MissingNote").into_owned()
}

pub fn set_world2d() -> String {
    rust_i18n::t!("Sprites.World2D.Create").into_owned()
}

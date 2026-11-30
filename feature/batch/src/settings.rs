//! The sprites' host settings, described once (as `helio_settings`
//! describes the renderer's).

use helio_settings::{choice, pick, Group, Resolved};

/// The sprites' limits. A host lists it with its other settings groups.
pub static SPRITES: Group = Group {
    key: "sprites",
    title: "Sprites",
    description: "How many 2D sprites the overlay draws",
    settings: &[pick(
        "max_visible",
        "Max Visible Sprites",
        "Limits",
        &[
            choice("4096", "4k"),
            choice("16384", "16k"),
            choice("65536", "64k"),
            choice("262144", "256k"),
        ],
        "16384",
        "Most sprites on screen at once; past it the rest are not drawn. Sizes the sort buffers",
    )],
};

/// The sprite overlay's settings in a graph build ([`SPRITES`] describes
/// them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteSettings {
    pub max_visible: u32,
}

impl Default for SpriteSettings {
    fn default() -> Self {
        Self {
            max_visible: crate::feature::MAX_VISIBLE_SPRITES,
        }
    }
}

impl SpriteSettings {
    /// The settings `settings` (of [`SPRITES`]) hold.
    pub fn from_settings(settings: &Resolved) -> Self {
        debug_assert!(std::ptr::eq(settings.group(), &SPRITES));
        Self {
            max_visible: settings
                .text("max_visible")
                .parse()
                .unwrap_or(Self::default().max_visible),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helio_settings::{Kind, Value};

    #[test]
    fn host_defaults_are_the_default_settings() {
        assert_eq!(
            SpriteSettings::from_settings(&SPRITES.defaults()),
            SpriteSettings::default()
        );
    }

    #[test]
    fn every_choice_reaches_the_limit() {
        let Kind::Choice(options) = SPRITES.settings[0].kind else {
            panic!("a choice");
        };
        for option in options {
            let settings = SPRITES.resolve(|_| Some(Value::Text(option.value.into())));
            assert_eq!(
                SpriteSettings::from_settings(&settings)
                    .max_visible
                    .to_string(),
                option.value
            );
        }
    }
}

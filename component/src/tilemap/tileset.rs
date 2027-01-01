//! A tile set file (`.tileset`): an image cut into equal tiles, and which of
//! them are solid, as JSON.
//!
//! A tilemap names one by path. The world loads it on a worker thread with its
//! image and binds the result; every tilemap using the same file shares it. A
//! saved file or image reloads in every scene using it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use helio_component::asset_component::{asset_source, declared_asset_id};
use pulsar_scenedb::{AssetId, AssetPayload, AssetView};
use serde::{Deserialize, Serialize};

/// The SceneDB asset kind of tile sets.
pub const TILE_SET_ASSET_KIND: &str = "pulsar.sprites.tileset";
/// The file extension, without the dot.
pub const TILE_SET_EXTENSION: &str = "tileset";

pulsar_world_registry::asset_path_type! {
    /// A tile set file, project-relative.
    pub TileSetPath,
    empty = "No tile set",
    extensions = ["tileset"]
}

/// What a tile set file holds. Tiles are numbered from zero, row by row from
/// the image's top left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TileSet {
    /// The image, project-relative.
    pub image: String,
    /// A tile's size in texels.
    pub tile_width: u32,
    pub tile_height: u32,
    /// Texels around the whole grid.
    pub margin: u32,
    /// Texels between neighbouring tiles.
    pub spacing: u32,
    /// The tiles bodies rest on.
    pub solid: BTreeSet<u32>,
}

impl Default for TileSet {
    fn default() -> Self {
        Self {
            image: String::new(),
            tile_width: 16,
            tile_height: 16,
            margin: 0,
            spacing: 0,
            solid: BTreeSet::new(),
        }
    }
}

/// The largest tile side, margin or spacing.
const MAX_TEXELS: u32 = 4096;

impl TileSet {
    /// Reads a file's text.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let set: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        set.check()?;
        Ok(set)
    }

    /// Whether the sizes make a grid.
    pub fn check(&self) -> Result<(), String> {
        for (name, value, least) in [
            ("tile_width", self.tile_width, 1),
            ("tile_height", self.tile_height, 1),
            ("margin", self.margin, 0),
            ("spacing", self.spacing, 0),
        ] {
            if !(least..=MAX_TEXELS).contains(&value) {
                return Err(format!("{name} is {value}, out of {least}..={MAX_TEXELS}"));
            }
        }
        Ok(())
    }

    /// The file's text.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|error| error.to_string())
    }

    /// Whole tiles across and down an image of `size` texels.
    pub fn grid(&self, size: [u32; 2]) -> [u32; 2] {
        let along = |length: u32, tile: u32| {
            (length.saturating_sub(2 * self.margin) + self.spacing) / (tile + self.spacing).max(1)
        };
        [
            along(size[0], self.tile_width),
            along(size[1], self.tile_height),
        ]
    }
}

/// The asset of the tile set `path` names, declared so the world loads it;
/// zero for an empty path.
pub fn tile_set_asset_id(path: &str) -> AssetId {
    asset_source(path).map_or(AssetId::ZERO, |source| {
        declared_asset_id(TILE_SET_ASSET_KIND, &source)
    })
}

/// Where the file `path` names is on disk.
pub fn tile_set_file(path: &str) -> PathBuf {
    let root = engine_state::get_project_path().map_or_else(PathBuf::new, PathBuf::from);
    helio_component::subsystems::resolve_asset_path(&root, path)
}

/// Reads the tile set file at `source`, a project-relative path.
pub fn read_tile_set(source: &str) -> Result<TileSet, String> {
    let path = tile_set_file(source);
    let text = engine_fs::virtual_fs::read_to_string(&path)
        .map_err(|error| format!("could not read '{}': {error}", path.display()))?;
    TileSet::from_json(&text).map_err(|error| format!("'{source}': {error}"))
}

/// The tile sets a changed file is.
pub fn sources_for_file(path: &Path) -> Vec<String> {
    asset_source(&path.to_string_lossy()).into_iter().collect()
}

/// Whether the file at `path` is a tile set.
pub fn is_tile_set_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(TILE_SET_EXTENSION))
}

/// A tile set as a world holds it.
pub struct LoadedTileSet {
    pub set: TileSet,
    /// The image and its size in texels; `None` where nothing draws, or when
    /// the image did not load.
    #[cfg(feature = "gpu")]
    pub image: Option<super::rows::TileImage>,
}

/// The kind's loader (on a SceneDB worker thread).
pub fn load(source: &str) -> Result<AssetPayload, String> {
    let set = read_tile_set(source)?;
    Ok(Arc::new(LoadedTileSet {
        set,
        #[cfg(feature = "gpu")]
        image: None,
    }))
}

/// Bytes a loaded tile set holds, for the cache budget (its image is budgeted
/// by its own).
pub fn payload_size(payload: &AssetPayload) -> usize {
    payload
        .downcast_ref::<LoadedTileSet>()
        .map_or(0, |loaded| loaded.set.solid.len() * 4)
}

/// The tile set a tilemap's path names, as the world loaded it.
#[derive(Clone, Default)]
pub struct BoundTileSet(Option<(AssetId, u64, Arc<LoadedTileSet>)>);

impl BoundTileSet {
    /// The tile set, when it is the one `path` names now.
    pub fn for_path(&self, path: &str) -> Option<&Arc<LoadedTileSet>> {
        let (id, _, loaded) = self.0.as_ref()?;
        (*id == tile_set_asset_id(path)).then_some(loaded)
    }

    /// Changes when the bound file does.
    pub fn version(&self) -> u64 {
        self.0.as_ref().map_or(0, |(_, version, _)| *version)
    }

    /// Takes in what loaded for `view`, when it is what `path` names.
    pub fn bind(&mut self, path: &str, view: &AssetView) {
        if view.id.is_zero() || view.id != tile_set_asset_id(path) {
            return;
        }
        self.0 = view
            .payload::<LoadedTileSet>()
            .map(|loaded| (view.id, view.version, loaded));
        if self.0.is_none() {
            tracing::warn!("tile set '{path}' is unavailable ({:?})", view.state);
        }
    }
}

impl std::fmt::Debug for BoundTileSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some((id, version, _)) => write!(f, "BoundTileSet({:032x}, v{version})", id.0),
            None => f.write_str("BoundTileSet(none)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_back_and_bad_sizes_say_why() {
        let set = TileSet {
            image: "tiles.png".into(),
            solid: BTreeSet::from([1, 4]),
            ..Default::default()
        };
        assert_eq!(TileSet::from_json(&set.to_json().unwrap()).unwrap(), set);
        assert!(
            TileSet::from_json(r#"{"tile_width":0}"#)
                .unwrap_err()
                .contains("tile_width")
        );
    }

    #[test]
    fn the_grid_counts_whole_tiles_between_margin_and_spacing() {
        let plain = TileSet::default();
        assert_eq!(plain.grid([64, 40]), [4, 2]);
        let spaced = TileSet {
            margin: 1,
            spacing: 2,
            ..Default::default()
        };
        // 1 + 16 + 2 + 16 + 1.
        assert_eq!(spaced.grid([36, 18]), [2, 1]);
    }
}

#[cfg(test)]
mod damaged_files {
    use super::*;

    #[test]
    fn damaged_copies_of_a_tile_set_never_crash_the_reader() {
        let valid = TileSet {
            image: "tiles.png".into(),
            solid: BTreeSet::from([1, 4]),
            ..Default::default()
        }
        .to_json()
        .unwrap()
        .into_bytes();
        let mut damaged = pulsar_fuzz::json(&valid);
        damaged.extend(pulsar_fuzz::bytes(&valid, 200));
        pulsar_fuzz::survives(&damaged, |file| {
            if let Ok(set) = TileSet::from_json(&String::from_utf8_lossy(file)) {
                let _ = set.to_json();
            }
        });
    }
}

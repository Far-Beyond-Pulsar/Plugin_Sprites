//! The cells of a tilemap: sparse chunks of [`CHUNK`] by [`CHUNK`] cells, and
//! the painting operations over them.
//!
//! A cell is a `u16`: zero is empty, otherwise the tile's number plus one in
//! the low 14 bits and the two flip flags above. Cell `(0, 0)` has its lower
//! left corner at the owner's origin; X goes right and Y up.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Cells along a side of a chunk.
pub const CHUNK: i32 = 32;
/// Cells in a chunk.
pub const CHUNK_CELLS: usize = (CHUNK * CHUNK) as usize;
/// The lowest and highest cell coordinate on either axis.
pub const CELL_RANGE: (i32, i32) = (-4096, 4095);
/// The highest tile number a cell can name.
pub const MAX_TILE: u32 = 0x3FFE;
/// The most cells a flood fill changes.
pub const MAX_FILL: usize = 256 * 256;

const ID_MASK: u16 = 0x3FFF;
/// The cell shows its tile mirrored left to right.
pub const FLIP_X: u16 = 0x8000;
/// The cell shows its tile mirrored top to bottom.
pub const FLIP_Y: u16 = 0x4000;

/// A cell showing `tile`, mirrored as asked. A tile past [`MAX_TILE`] is
/// empty.
pub fn cell_of(tile: u32, flip_x: bool, flip_y: bool) -> u16 {
    if tile > MAX_TILE {
        return 0;
    }
    let mut cell = tile as u16 + 1;
    if flip_x {
        cell |= FLIP_X;
    }
    if flip_y {
        cell |= FLIP_Y;
    }
    cell
}

/// The tile a cell shows; `None` for an empty one.
pub fn tile_of(cell: u16) -> Option<u32> {
    (cell & ID_MASK).checked_sub(1).map(u32::from)
}

/// Whether `(x, y)` is a cell a map can hold.
pub fn in_range(x: i32, y: i32) -> bool {
    let range = CELL_RANGE.0..=CELL_RANGE.1;
    range.contains(&x) && range.contains(&y)
}

fn split(x: i32, y: i32) -> ((i32, i32), usize) {
    (
        (x.div_euclid(CHUNK), y.div_euclid(CHUNK)),
        (y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize,
    )
}

/// A change to one cell, as a stroke keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellWrite {
    pub x: i32,
    pub y: i32,
    pub cell: u16,
}

type Chunk = Arc<[u16; CHUNK_CELLS]>;

/// Every revision is new: two different contents never share one.
fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The sparse cells of a tilemap. Cloning shares the chunks until one side
/// writes.
#[derive(Clone, Debug)]
pub struct TileMap {
    /// By chunk coordinate; a chunk with no cell set is not held.
    chunks: BTreeMap<(i32, i32), Chunk>,
    revision: u64,
}

impl Default for TileMap {
    fn default() -> Self {
        Self {
            chunks: BTreeMap::new(),
            revision: next_revision(),
        }
    }
}

impl PartialEq for TileMap {
    fn eq(&self, other: &Self) -> bool {
        self.chunks == other.chunks
    }
}

impl TileMap {
    /// Changes whenever the cells do.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn get(&self, x: i32, y: i32) -> u16 {
        let (at, index) = split(x, y);
        self.chunks.get(&at).map_or(0, |chunk| chunk[index])
    }

    /// Writes a cell; `false` when nothing changed (or it is out of range).
    pub fn set(&mut self, x: i32, y: i32, cell: u16) -> bool {
        if !in_range(x, y) || self.get(x, y) == cell {
            return false;
        }
        let (at, index) = split(x, y);
        let chunk = self
            .chunks
            .entry(at)
            .or_insert_with(|| Arc::new([0; CHUNK_CELLS]));
        Arc::make_mut(chunk)[index] = cell;
        if cell == 0 && chunk.iter().all(|&held| held == 0) {
            self.chunks.remove(&at);
        }
        self.revision = next_revision();
        true
    }

    /// The set cells as `(x, y, cell)`, in chunk order.
    pub fn cells(&self) -> impl Iterator<Item = (i32, i32, u16)> + '_ {
        self.chunks.iter().flat_map(|(&(cx, cy), chunk)| {
            chunk
                .iter()
                .enumerate()
                .filter(|(_, cell)| **cell != 0)
                .map(move |(index, &cell)| {
                    let index = index as i32;
                    (cx * CHUNK + index % CHUNK, cy * CHUNK + index / CHUNK, cell)
                })
        })
    }

    /// The box of chunks that hold a cell, `(min, max)` inclusive.
    pub fn chunk_bounds(&self) -> Option<((i32, i32), (i32, i32))> {
        let mut keys = self.chunks.keys();
        let &first = keys.next()?;
        Some(keys.fold((first, first), |(min, max), &(x, y)| {
            ((min.0.min(x), min.1.min(y)), (max.0.max(x), max.1.max(y)))
        }))
    }

    pub fn chunk(&self, x: i32, y: i32) -> Option<&[u16; CHUNK_CELLS]> {
        self.chunks.get(&(x, y)).map(|chunk| &**chunk)
    }

    /// The writes that fill the rectangle between two corners (inclusive).
    pub fn rect_writes(&self, a: (i32, i32), b: (i32, i32), cell: u16) -> Vec<CellWrite> {
        let clamp = |v: i32| v.clamp(CELL_RANGE.0, CELL_RANGE.1);
        let (x0, x1) = (clamp(a.0.min(b.0)), clamp(a.0.max(b.0)));
        let (y0, y1) = (clamp(a.1.min(b.1)), clamp(a.1.max(b.1)));
        let mut writes = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if self.get(x, y) != cell {
                    writes.push(CellWrite { x, y, cell });
                }
            }
        }
        writes
    }

    /// The writes of a flood fill from `start`: the connected cells that hold
    /// what `start` holds. Empty space is filled only inside the painted
    /// chunks' box, and no fill passes [`MAX_FILL`] cells.
    pub fn fill_writes(&self, start: (i32, i32), cell: u16) -> Vec<CellWrite> {
        let target = self.get(start.0, start.1);
        if target == cell || !in_range(start.0, start.1) {
            return Vec::new();
        }
        let bounds = self.chunk_bounds().map(|(min, max)| {
            (
                (min.0 * CHUNK, min.1 * CHUNK),
                ((max.0 + 1) * CHUNK - 1, (max.1 + 1) * CHUNK - 1),
            )
        });
        let inside = |x: i32, y: i32| {
            in_range(x, y)
                && (target != 0
                    || bounds.is_some_and(|(min, max)| {
                        x >= min.0 && x <= max.0 && y >= min.1 && y <= max.1
                    }))
        };
        if !inside(start.0, start.1) {
            return Vec::new();
        }
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        let mut writes = Vec::new();
        while let Some((x, y)) = queue.pop_front() {
            writes.push(CellWrite { x, y, cell });
            if writes.len() >= MAX_FILL {
                break;
            }
            for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if inside(next.0, next.1) && self.get(next.0, next.1) == target && seen.insert(next)
                {
                    queue.push_back(next);
                }
            }
        }
        writes
    }

    /// Applies `writes`, returning the ones that put back what was there.
    pub fn apply(&mut self, writes: &[CellWrite]) -> Vec<CellWrite> {
        let mut before = Vec::new();
        for write in writes {
            let held = self.get(write.x, write.y);
            if self.set(write.x, write.y, write.cell) {
                before.push(CellWrite {
                    cell: held,
                    ..*write
                });
            }
        }
        before.reverse();
        before
    }
}

/// The cells of a line from `a` to `b` (inclusive), so a fast drag leaves no
/// gaps.
pub fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = a;
    let (dx, dy) = ((b.0 - x).abs(), -(b.1 - y).abs());
    let (sx, sy) = ((b.0 - x).signum(), (b.1 - y).signum());
    let mut error = dx + dy;
    let mut cells = vec![a];
    while (x, y) != b {
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
        cells.push((x, y));
    }
    cells
}

/// A chunk in a level file: its cells as `(count, cell)` runs.
#[derive(Serialize, Deserialize)]
struct ChunkFile {
    x: i32,
    y: i32,
    runs: Vec<(u16, u16)>,
}

impl Serialize for TileMap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.chunks.iter().map(|(&(x, y), chunk)| {
            let mut runs: Vec<(u16, u16)> = Vec::new();
            for &cell in chunk.iter() {
                match runs.last_mut() {
                    Some((count, held)) if *held == cell => *count += 1,
                    _ => runs.push((1, cell)),
                }
            }
            ChunkFile { x, y, runs }
        }))
    }
}

impl<'de> Deserialize<'de> for TileMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let files = Vec::<ChunkFile>::deserialize(deserializer)?;
        let mut map = TileMap::default();
        for file in files {
            if !in_range(file.x.saturating_mul(CHUNK), file.y.saturating_mul(CHUNK)) {
                return Err(D::Error::custom(format!(
                    "tile chunk ({}, {}) is out of range",
                    file.x, file.y
                )));
            }
            let mut cells = [0u16; CHUNK_CELLS];
            let mut at = 0usize;
            for (count, cell) in file.runs {
                let end = at + usize::from(count);
                cells
                    .get_mut(at..end)
                    .ok_or_else(|| D::Error::custom("a tile chunk has too many cells"))?
                    .fill(cell);
                at = end;
            }
            if cells.iter().any(|&cell| cell != 0) {
                map.chunks.insert((file.x, file.y), Arc::new(cells));
            }
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_keep_their_tile_and_flips() {
        assert_eq!(tile_of(0), None);
        assert_eq!(tile_of(cell_of(0, false, false)), Some(0));
        let cell = cell_of(7, true, true);
        assert_eq!(tile_of(cell), Some(7));
        assert_eq!(cell & (FLIP_X | FLIP_Y), FLIP_X | FLIP_Y);
        assert_eq!(cell_of(MAX_TILE + 1, false, false), 0);
    }

    #[test]
    fn a_map_reads_back_as_it_was_written_across_chunks() {
        let mut map = TileMap::default();
        for (x, y) in [(0, 0), (-1, -1), (31, 32), (-33, 5)] {
            assert!(map.set(x, y, cell_of(3, false, false)));
        }
        assert!(!map.set(0, 0, cell_of(3, false, false)), "no change");
        assert!(!map.set(CELL_RANGE.1 + 1, 0, 1));
        let text = serde_json::to_string(&map).unwrap();
        let read: TileMap = serde_json::from_str(&text).unwrap();
        assert_eq!(read, map);
        assert_eq!(read.cells().count(), 4);
        assert_eq!(map.chunk_bounds(), Some(((-2, -1), (0, 1))));
    }

    #[test]
    fn an_emptied_chunk_is_dropped_and_the_revision_moves() {
        let mut map = TileMap::default();
        map.set(2, 2, 1);
        let held = map.revision();
        map.set(2, 2, 0);
        assert!(map.is_empty());
        assert_ne!(map.revision(), held);
    }

    #[test]
    fn a_stroke_is_put_back_by_what_apply_returns() {
        let mut map = TileMap::default();
        map.set(1, 0, 5);
        let start = map.clone();
        let before = map.apply(&map.rect_writes((0, 0), (2, 0), 9));
        assert_eq!(map.cells().count(), 3);
        map.apply(&before);
        assert_eq!(map, start);
    }

    #[test]
    fn a_fill_stays_inside_its_walls() {
        let mut map = TileMap::default();
        map.apply(&map.rect_writes((0, 0), (4, 4), 1));
        map.apply(&map.rect_writes((1, 1), (3, 3), 0));
        let inside = map.fill_writes((2, 2), 2);
        assert_eq!(inside.len(), 9);
        let walls = map.fill_writes((0, 0), 3);
        assert_eq!(walls.len(), 16);
        assert!(TileMap::default().fill_writes((0, 0), 1).is_empty());
    }

    #[test]
    fn a_line_has_no_gaps() {
        let cells = line((0, 0), (5, 2));
        assert_eq!(cells.first(), Some(&(0, 0)));
        assert_eq!(cells.last(), Some(&(5, 2)));
        for pair in cells.windows(2) {
            assert!((pair[0].0 - pair[1].0).abs() <= 1);
            assert!((pair[0].1 - pair[1].1).abs() <= 1);
        }
    }
}

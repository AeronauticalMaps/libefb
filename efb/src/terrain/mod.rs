// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Joe Pearson
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Terrain elevation of the whole earth, derived from the Copernicus DEM.
//!
//! [`Terrain`] reads a compact terrain file and returns the elevation at
//! any point with two array accesses, fast enough to sample many rays
//! for best glide. `tools/terrain-convert` makes the terrain file.
//!
//! # File Format
//!
//! All integers are little-endian. The file holds three sections:
//!
//! | Section | Size                | Content                               |
//! |---------|---------------------|---------------------------------------|
//! | Header  | variable            | magic `EFBT`, version, attribution    |
//! | Index   | 180 × 360 × 8 bytes | one entry per 1° × 1° block           |
//! | Cells   | variable            | the cells of all blocks               |
//!
//! The version and the attribution are UTF-8, each prefixed by its
//! length as `u16`. The version is a SemVer such as `1.0.0+2023.1`:
//! its major is the layout of the file, its minor a feature of the
//! converter, its patch a fix of the data, and its build metadata the
//! release of the source data.
//!
//! The index runs from south to north, and within a row from west to
//! east. Each entry holds:
//!
//! | Bytes | Type  | Field                                            |
//! |-------|-------|--------------------------------------------------|
//! | 0..4  | `u32` | offset of the block's first cell in the cells    |
//! | 4..6  | `i16` | base elevation in meters                         |
//! | 6     | `u8`  | shift                                            |
//! | 7     | `u8`  | level: the block has 2^level × 2^level cells     |
//!
//! A block of level 0 stores no cells; the whole block lies at its base
//! elevation, as over the ocean. Otherwise its cells run from south to
//! north, and within a row from west to east, one byte each. A cell's
//! elevation is `base + (cell << shift)` meters.
//!
//! Each cell holds the highest elevation within it, rounded up, so the
//! terrain is never lower than the real ground.

use geo::Point;

use crate::error::{Error, Result};
use crate::measurements::Length;

/// The magic bytes a terrain file starts with.
pub const MAGIC: [u8; 4] = *b"EFBT";

/// The major version of the file layout this crate reads.
pub const MAJOR_VERSION: u32 = 1;

const INDEX_ENTRY_LEN: usize = 8;
const LAT_BLOCKS: usize = 180;
const LON_BLOCKS: usize = 360;
const INDEX_LEN: usize = LAT_BLOCKS * LON_BLOCKS * INDEX_ENTRY_LEN;

// 2^12 cells per degree are about 27 m, finer than the 30 m of the
// Copernicus DEM GLO-30.
const MAX_LEVEL: u8 = 12;

// 255 << 7 spans 32 640 m, more than any block on earth.
const MAX_SHIFT: u8 = 7;

/// The terrain elevation of the whole earth.
///
/// `Terrain` borrows the bytes of a terrain file and copies nothing, so
/// the caller decides how the file is loaded: memory-mapped on a device
/// or read into a buffer in the browser.
#[derive(Clone, Copy, Debug)]
pub struct Terrain<'a> {
    version: &'a str,
    attribution: &'a str,
    index: &'a [u8],
    cells: &'a [u8],
}

impl<'a> Terrain<'a> {
    /// Reads the terrain from the bytes of a terrain file.
    ///
    /// The header and every index entry are checked once, so that a
    /// lookup can trust them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidTerrain`] if the bytes are no terrain
    /// file of [`MAJOR_VERSION`], or if a block reaches past the cells.
    ///
    /// # Examples
    ///
    /// ```
    /// use efb::terrain::{Terrain, MAGIC};
    ///
    /// // A terrain file whose blocks all lie at sea level.
    /// let mut bytes = MAGIC.to_vec();
    /// for text in ["1.0.0+20261211", "© DLR e.V. 2010-2014"] {
    ///     bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
    ///     bytes.extend_from_slice(text.as_bytes());
    /// }
    /// bytes.resize(bytes.len() + 180 * 360 * 8, 0);
    ///
    /// let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");
    /// assert_eq!(terrain.version(), "1.0.0+20261211");
    /// assert_eq!(terrain.attribution(), "© DLR e.V. 2010-2014");
    /// ```
    pub fn try_from_bytes(bytes: &'a [u8]) -> Result<Self> {
        let rest = bytes
            .strip_prefix(&MAGIC[..])
            .ok_or_else(|| invalid("file is no terrain file"))?;
        let (version, rest) = split_text(rest)?;
        let (attribution, rest) = split_text(rest)?;

        let major = version.split('.').next().and_then(|major| major.parse().ok());
        if major != Some(MAJOR_VERSION) {
            return Err(invalid("file version is unsupported"));
        }

        let (index, cells) = rest
            .split_at_checked(INDEX_LEN)
            .ok_or_else(|| invalid("file is shorter than its index"))?;

        for i in 0..LAT_BLOCKS * LON_BLOCKS {
            let block = Block::read(index, i);

            if block.level > MAX_LEVEL || block.shift > MAX_SHIFT {
                return Err(invalid("block has an unsupported level or shift"));
            }

            if block.offset + block.cells_len() > cells.len() {
                return Err(invalid("block reaches past the cells"));
            }
        }

        Ok(Self {
            version,
            attribution,
            index,
            cells,
        })
    }

    /// The version of the terrain file, such as `1.0.0+20261211`.
    pub fn version(&self) -> &'a str {
        self.version
    }

    /// The attribution of the sources the terrain is derived from,
    /// which the app shows with the terrain.
    pub fn attribution(&self) -> &'a str {
        self.attribution
    }

    /// Returns the terrain elevation above MSL at the point.
    ///
    /// Returns `None` if the point lies outside of the valid latitude
    /// and longitude.
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::terrain::{Terrain, MAGIC};
    /// use efb::measurements::Length;
    /// use geo::point;
    ///
    /// # let mut bytes = MAGIC.to_vec();
    /// # bytes.extend_from_slice(&[1, 0, b'1', 0, 0]);
    /// # bytes.resize(bytes.len() + 180 * 360 * 8, 0);
    /// let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");
    ///
    /// // Hamburg (EDDH) in a terrain that lies at sea level.
    /// let eddh = point!(x: 9.988, y: 53.630);
    /// assert_eq!(terrain.elevation(&eddh), Some(Length::m(0.0)));
    /// ```
    pub fn elevation(&self, point: &Point<f64>) -> Option<Length> {
        let (lat, lon) = (point.y(), point.x());

        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }

        // The north pole and the antimeridian at +180° belong to the
        // last block of their row or column.
        let block_row = ((lat + 90.0) as usize).min(LAT_BLOCKS - 1);
        let block_col = ((lon + 180.0) as usize).min(LON_BLOCKS - 1);
        let block = Block::read(self.index, block_row * LON_BLOCKS + block_col);

        let cell = if block.level == 0 {
            0
        } else {
            let cells_per_side = 1usize << block.level;
            let row = cell_within_block(lat + 90.0 - block_row as f64, cells_per_side);
            let col = cell_within_block(lon + 180.0 - block_col as f64, cells_per_side);
            self.cells[block.offset + row * cells_per_side + col]
        };

        let elevation = i32::from(block.base) + (i32::from(cell) << block.shift);
        Some(Length::m(elevation as f32))
    }
}

/// An entry of the index, describing one 1° × 1° block.
struct Block {
    offset: usize,
    base: i16,
    shift: u8,
    level: u8,
}

impl Block {
    fn read(index: &[u8], i: usize) -> Self {
        let entry = &index[i * INDEX_ENTRY_LEN..][..INDEX_ENTRY_LEN];

        Self {
            offset: u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize,
            base: i16::from_le_bytes([entry[4], entry[5]]),
            shift: entry[6],
            level: entry[7],
        }
    }

    fn cells_len(&self) -> usize {
        if self.level == 0 {
            0
        } else {
            1usize << (2 * self.level)
        }
    }
}

/// The cell at a fraction from 0 to 1 within the block; the edge at 1
/// belongs to the last cell.
fn cell_within_block(fraction: f64, cells_per_side: usize) -> usize {
    ((fraction * cells_per_side as f64) as usize).min(cells_per_side - 1)
}

/// Splits a text, prefixed by its length as `u16`, off the bytes.
fn split_text(bytes: &[u8]) -> Result<(&str, &[u8])> {
    let (len, rest) = bytes
        .split_at_checked(2)
        .ok_or_else(|| invalid("file ends within its header"))?;
    let (text, rest) = rest
        .split_at_checked(usize::from(u16::from_le_bytes([len[0], len[1]])))
        .ok_or_else(|| invalid("file ends within its header"))?;
    let text = std::str::from_utf8(text).map_err(|_| invalid("header text is no UTF-8"))?;

    Ok((text, rest))
}

fn invalid(reason: &str) -> Error {
    Error::InvalidTerrain(reason.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::point;

    // The block from 47°N to 48°N and 10°E to 11°E, in the Alps.
    const ALPS_BLOCK: usize = (47 + 90) * LON_BLOCKS + (10 + 180);

    const HEADER: &[u8] = b"EFBT\x0e\x001.0.0+20261211\x0a\x00Copernicus";

    fn terrain_file(block: usize, entry: [u8; INDEX_ENTRY_LEN], cells: &[u8]) -> Vec<u8> {
        let mut bytes = HEADER.to_vec();
        bytes.resize(HEADER.len() + INDEX_LEN, 0);

        let at = HEADER.len() + block * INDEX_ENTRY_LEN;
        bytes[at..at + INDEX_ENTRY_LEN].copy_from_slice(&entry);
        bytes.extend_from_slice(cells);
        bytes
    }

    // A 2 × 2 block with a base of 500 m and 16 m steps.
    fn alps_terrain_file() -> Vec<u8> {
        let mut entry = [0; INDEX_ENTRY_LEN];
        entry[4..6].copy_from_slice(&500i16.to_le_bytes());
        entry[6] = 4;
        entry[7] = 1;

        // South-west, south-east, north-west, north-east.
        terrain_file(ALPS_BLOCK, entry, &[10, 20, 30, 40])
    }

    #[test]
    fn looks_up_elevation_of_cell() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let south_west = point!(x: 10.25, y: 47.25);
        let north_east = point!(x: 10.75, y: 47.75);

        assert_eq!(terrain.elevation(&south_west), Some(Length::m(660.0)));
        assert_eq!(terrain.elevation(&north_east), Some(Length::m(1140.0)));
    }

    #[test]
    fn block_without_cells_lies_at_base() {
        let mut entry = [0; INDEX_ENTRY_LEN];
        entry[4..6].copy_from_slice(&(-400i16).to_le_bytes());
        let dead_sea_block = (31 + 90) * LON_BLOCKS + (35 + 180);
        let bytes = terrain_file(dead_sea_block, entry, &[]);
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let dead_sea = point!(x: 35.5, y: 31.5);

        assert_eq!(terrain.elevation(&dead_sea), Some(Length::m(-400.0)));
    }

    #[test]
    fn north_pole_and_antimeridian_have_elevation() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        assert!(terrain.elevation(&point!(x: 180.0, y: 90.0)).is_some());
    }

    #[test]
    fn point_outside_of_earth_has_no_elevation() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        assert_eq!(terrain.elevation(&point!(x: 10.0, y: 91.0)), None);
    }

    #[test]
    fn rejects_block_reaching_past_cells() {
        let mut bytes = alps_terrain_file();
        bytes.pop();

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }

    #[test]
    fn reads_version_and_attribution() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        assert_eq!(terrain.version(), "1.0.0+20261211");
        assert_eq!(terrain.attribution(), "Copernicus");
    }

    #[test]
    fn rejects_other_major_version() {
        let mut bytes = alps_terrain_file();
        bytes[6] = b'2';

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }

    #[test]
    fn rejects_unknown_magic() {
        let mut bytes = alps_terrain_file();
        bytes[0] = b'X';

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }
}

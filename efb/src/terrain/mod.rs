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
//! [`Terrain`] reads a terrain file in the ADLR format and returns the
//! elevation at any point with a few array accesses, fast enough to
//! sample many rays for best glide. `tools/terrain-convert` makes the
//! terrain file.
//!
//! # File Format
//!
//! ADLR, the Adaptive DEM Lookup Raster, reads as *Adler*, German for
//! eagle -- the bird that glides. Like Esri's LERC, it packs each part
//! of the raster with the bits its span needs; unlike LERC, each part
//! also picks its own resolution, and every cell holds the highest
//! elevation within it, so no ridge is ever lower than in reality.
//!
//! All integers are little-endian. The file holds four sections:
//!
//! | Section    | Size                   | Content                            |
//! |------------|------------------------|------------------------------------|
//! | Header     | variable               | magic `ADLR`, version, attribution |
//! | Index      | 180 × 360 × 6 bytes    | one entry per 1° × 1° block        |
//! | Sub-blocks | per land block 1 536 B | 16 × 16 entries of 6 bytes         |
//! | Cells      | variable               | the cells of all sub-blocks        |
//!
//! The version and the attribution are UTF-8, each prefixed by its
//! length as `u16`. The version is a SemVer such as `2.0.0+2023.1`:
//! its major is the layout of the file, its minor a feature of the
//! converter, its patch a fix of the data, and its build metadata the
//! release of the source data.
//!
//! The index and the sub-blocks within a block run from south to north,
//! and within a row from west to east. An index entry holds the number
//! of the block's sub-block table as `u16`, `0xFFFF` for a block in the
//! sea, and the offset of its first cell as `u32`. A sub-block entry
//! holds a `u16` and the offset of its cells from the block's first
//! cell as `u32`. The `u16` packs:
//!
//! | Bits   | Field                                                   |
//! |--------|---------------------------------------------------------|
//! | 0..9   | base elevation in steps of 32 m above -512 m            |
//! | 9..12  | level - 1: the sub-block has 2^level × 2^level cells    |
//! | 12..16 | bit depth of a cell; 0 for a sub-block at its base      |
//!
//! A sub-block spans about 7 km, so its cells span from about 3.5 km at
//! level 1 to 27 m at level 8. They run from south to north, and within
//! a row from west to east, each a value of its bit depth, most
//! significant bit first, starting at a full byte. A cell's elevation
//! is `-512 + base × 32 + value × 16` meters.
//!
//! Each cell holds the highest elevation within it, rounded up, so the
//! terrain is never lower than the real ground.

use geo::Point;

use crate::error::{Error, Result};
use crate::measurements::Length;

/// The magic bytes a terrain file starts with.
pub const MAGIC: [u8; 4] = *b"ADLR";

/// The major version of the file layout this crate reads.
pub const MAJOR_VERSION: u32 = 2;

const LAT_BLOCKS: usize = 180;
const LON_BLOCKS: usize = 360;
const INDEX_ENTRY_LEN: usize = 6;
const INDEX_LEN: usize = LAT_BLOCKS * LON_BLOCKS * INDEX_ENTRY_LEN;
const SUB_BLOCKS_PER_SIDE: usize = 16;
const SUB_BLOCK_ENTRY_LEN: usize = 6;
const SUB_BLOCK_TABLE_LEN: usize = SUB_BLOCKS_PER_SIDE * SUB_BLOCKS_PER_SIDE * SUB_BLOCK_ENTRY_LEN;
const SEA: u16 = 0xFFFF;

// Elevations in meters: a datum below the Dead Sea, and the steps of
// the base and of the cells.
const DATUM: i32 = -512;
const BASE_STEP: i32 = 32;
const STEP: i32 = 16;

// 2^10 steps span 16 384 m, more than any sub-block on earth. A value
// of up to 10 bits never spans more than 2 bytes.
const MAX_BIT_DEPTH: u8 = 10;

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
    sub_blocks: &'a [u8],
    cells: &'a [u8],
}

impl<'a> Terrain<'a> {
    /// Reads the terrain from the bytes of a terrain file.
    ///
    /// The header and every index and sub-block entry are checked once,
    /// so that a lookup can trust them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidTerrain`] if the bytes are no terrain
    /// file of [`MAJOR_VERSION`], or if a sub-block reaches past the
    /// cells.
    ///
    /// # Examples
    ///
    /// ```
    /// use efb::terrain::{Terrain, MAGIC};
    ///
    /// let mut bytes = MAGIC.to_vec();
    /// for text in ["2.0.0+2023.1", "© DLR e.V. 2010-2014"] {
    ///     bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
    ///     bytes.extend_from_slice(text.as_bytes());
    /// }
    /// // Every block lies in the sea.
    /// for _ in 0..180 * 360 {
    ///     bytes.extend_from_slice(&[0xFF, 0xFF, 0, 0, 0, 0]);
    /// }
    ///
    /// let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");
    /// assert_eq!(terrain.version(), "2.0.0+2023.1");
    /// assert_eq!(terrain.attribution(), "© DLR e.V. 2010-2014");
    /// ```
    pub fn try_from_bytes(bytes: &'a [u8]) -> Result<Self> {
        let rest = bytes
            .strip_prefix(&MAGIC[..])
            .ok_or_else(|| invalid("file is no terrain file"))?;
        let (version, rest) = split_text(rest)?;
        let (attribution, rest) = split_text(rest)?;

        let major = version
            .split('.')
            .next()
            .and_then(|major| major.parse().ok());
        if major != Some(MAJOR_VERSION) {
            return Err(invalid("file version is unsupported"));
        }

        let (index, rest) = rest
            .split_at_checked(INDEX_LEN)
            .ok_or_else(|| invalid("file is shorter than its index"))?;
        let blocks = || (0..LAT_BLOCKS * LON_BLOCKS).map(|i| Block::read(index, i));

        let tables = blocks()
            .filter_map(|block| block.table)
            .max()
            .map_or(0, |t| t + 1);
        let (sub_blocks, cells) = rest
            .split_at_checked(tables * SUB_BLOCK_TABLE_LEN)
            .ok_or_else(|| invalid("file is shorter than its sub-blocks"))?;

        for block in blocks() {
            let Some(table) = block.table else { continue };

            for i in 0..SUB_BLOCKS_PER_SIDE * SUB_BLOCKS_PER_SIDE {
                let sub_block = SubBlock::read(sub_blocks, table, i, block.offset);

                if sub_block.bit_depth > MAX_BIT_DEPTH {
                    return Err(invalid("sub-block has an unsupported bit depth"));
                }

                if sub_block.offset + sub_block.cells_len() > cells.len() {
                    return Err(invalid("sub-block reaches past the cells"));
                }
            }
        }

        Ok(Self {
            version,
            attribution,
            index,
            sub_blocks,
            cells,
        })
    }

    /// The version of the terrain file, such as `2.0.0+2023.1`.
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
    /// # bytes.extend_from_slice(&[1, 0, b'2', 0, 0]);
    /// # for _ in 0..180 * 360 {
    /// #     bytes.extend_from_slice(&[0xFF, 0xFF, 0, 0, 0, 0]);
    /// # }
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

        let (block_row, lat) = locate((lat + 90.0) / 180.0, LAT_BLOCKS);
        let (block_col, lon) = locate((lon + 180.0) / 360.0, LON_BLOCKS);
        let block = Block::read(self.index, block_row * LON_BLOCKS + block_col);

        let Some(table) = block.table else {
            return Some(Length::m(0.0));
        };

        let (sub_row, lat) = locate(lat, SUB_BLOCKS_PER_SIDE);
        let (sub_col, lon) = locate(lon, SUB_BLOCKS_PER_SIDE);
        let sub_block = SubBlock::read(
            self.sub_blocks,
            table,
            sub_row * SUB_BLOCKS_PER_SIDE + sub_col,
            block.offset,
        );

        let value = if sub_block.bit_depth == 0 {
            0
        } else {
            let cells_per_side = sub_block.cells_per_side();
            let (row, _) = locate(lat, cells_per_side);
            let (col, _) = locate(lon, cells_per_side);
            self.read_value(&sub_block, row * cells_per_side + col)
        };

        let elevation = DATUM + i32::from(sub_block.base) * BASE_STEP + value * STEP;
        Some(Length::m(elevation as f32))
    }

    /// Reads the value of a cell from the sub-block's bit stream.
    fn read_value(&self, sub_block: &SubBlock, cell: usize) -> i32 {
        let bit = cell * usize::from(sub_block.bit_depth);
        let byte = |i: usize| self.cells.get(sub_block.offset + bit / 8 + i).copied();

        let window = u16::from_be_bytes([byte(0).unwrap_or(0), byte(1).unwrap_or(0)]);
        let value = window << (bit % 8) >> (16 - sub_block.bit_depth);
        i32::from(value)
    }
}

/// An entry of the index, describing one 1° × 1° block.
struct Block {
    table: Option<usize>,
    offset: usize,
}

impl Block {
    fn read(index: &[u8], i: usize) -> Self {
        let entry = &index[i * INDEX_ENTRY_LEN..][..INDEX_ENTRY_LEN];
        let table = u16::from_le_bytes([entry[0], entry[1]]);

        Self {
            table: (table != SEA).then_some(usize::from(table)),
            offset: u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]) as usize,
        }
    }
}

/// An entry of a sub-block table, describing 1/16° × 1/16° of a block.
struct SubBlock {
    base: u16,
    level: u8,
    bit_depth: u8,
    offset: usize,
}

impl SubBlock {
    fn read(sub_blocks: &[u8], table: usize, i: usize, block_offset: usize) -> Self {
        let at = table * SUB_BLOCK_TABLE_LEN + i * SUB_BLOCK_ENTRY_LEN;
        let entry = &sub_blocks[at..][..SUB_BLOCK_ENTRY_LEN];
        let packed = u16::from_le_bytes([entry[0], entry[1]]);
        let offset = u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]);

        Self {
            base: packed & 0x1FF,
            level: (packed >> 9 & 0b111) as u8 + 1,
            bit_depth: (packed >> 12) as u8,
            offset: block_offset + offset as usize,
        }
    }

    fn cells_per_side(&self) -> usize {
        1 << self.level
    }

    fn cells_len(&self) -> usize {
        (self.cells_per_side().pow(2) * usize::from(self.bit_depth)).div_ceil(8)
    }
}

/// The part of `parts` a fraction from 0 to 1 falls into, and the
/// fraction within that part; the edge at 1 belongs to the last part.
fn locate(fraction: f64, parts: usize) -> (usize, f64) {
    let scaled = fraction * parts as f64;
    let part = (scaled as usize).min(parts - 1);
    (part, scaled - part as f64)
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

    const HEADER: &[u8] = b"ADLR\x0c\x002.0.0+2023.1\x0a\x00Copernicus";

    // The base of a sub-block at 0 m: (0 - DATUM) / BASE_STEP.
    const SEA_LEVEL: u16 = 16;

    // The block from 47°N to 48°N and 10°E to 11°E, in the Alps.
    const ALPS_BLOCK: usize = (47 + 90) * LON_BLOCKS + (10 + 180);

    fn sub_block(base: u16, level: u16, bit_depth: u16, offset: u32) -> [u8; 6] {
        let packed = base | (level - 1) << 9 | bit_depth << 12;
        let [a, b] = packed.to_le_bytes();
        let [c, d, e, f] = offset.to_le_bytes();
        [a, b, c, d, e, f]
    }

    // A terrain file with one land block, whose sub-blocks lie at sea
    // level but those given.
    fn terrain_file(block: usize, sub_blocks: &[(usize, [u8; 6])], cells: &[u8]) -> Vec<u8> {
        let mut bytes = HEADER.to_vec();
        for i in 0..LAT_BLOCKS * LON_BLOCKS {
            let table = if i == block { 0 } else { SEA };
            bytes.extend_from_slice(&table.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
        }

        let mut table = [sub_block(SEA_LEVEL, 1, 0, 0); 256];
        for &(i, entry) in sub_blocks {
            table[i] = entry;
        }
        bytes.extend(table.iter().flatten());
        bytes.extend_from_slice(cells);
        bytes
    }

    // The south-west sub-block of the Alps block with 2 × 2 cells of
    // 4 bits on a base of 480 m: 1, 2, 3 and 15 steps.
    fn alps_terrain_file() -> Vec<u8> {
        terrain_file(ALPS_BLOCK, &[(0, sub_block(31, 1, 4, 0))], &[0x12, 0x3F])
    }

    #[test]
    fn looks_up_elevation_of_cell() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let south_west = point!(x: 10.015, y: 47.015);
        let north_east = point!(x: 10.045, y: 47.045);

        assert_eq!(terrain.elevation(&south_west), Some(Length::m(496.0)));
        assert_eq!(terrain.elevation(&north_east), Some(Length::m(720.0)));
    }

    #[test]
    fn reads_value_across_bytes() {
        // 10 bit cells of 1, 1000, 3 and 4 steps above sea level.
        let cells = [0x00, 0x7E, 0x80, 0x0C, 0x04];
        let bytes = terrain_file(ALPS_BLOCK, &[(0, sub_block(SEA_LEVEL, 1, 10, 0))], &cells);
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let south_east = point!(x: 10.045, y: 47.015);

        assert_eq!(terrain.elevation(&south_east), Some(Length::m(16_000.0)));
    }

    #[test]
    fn looks_up_cell_of_finest_level() {
        // 256 × 256 cells of 1 bit, of which only the north-east one is
        // a step above sea level.
        let mut cells = vec![0; 256 * 256 / 8];
        cells[256 * 256 / 8 - 1] = 0x01;
        let bytes = terrain_file(ALPS_BLOCK, &[(0, sub_block(SEA_LEVEL, 8, 1, 0))], &cells);
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let north_east = point!(x: 10.06249, y: 47.06249);

        assert_eq!(terrain.elevation(&north_east), Some(Length::m(16.0)));
    }

    #[test]
    fn sub_block_without_cells_lies_at_base() {
        let dead_sea_block = (31 + 90) * LON_BLOCKS + (35 + 180);
        let bytes = terrain_file(dead_sea_block, &[(0, sub_block(3, 1, 0, 0))], &[]);
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let dead_sea = point!(x: 35.01, y: 31.01);

        assert_eq!(terrain.elevation(&dead_sea), Some(Length::m(-416.0)));
    }

    #[test]
    fn block_in_sea_lies_at_sea_level() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        let north_sea = point!(x: 3.0, y: 55.0);

        assert_eq!(terrain.elevation(&north_sea), Some(Length::m(0.0)));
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
    fn rejects_sub_block_reaching_past_cells() {
        let mut bytes = alps_terrain_file();
        bytes.pop();

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }

    #[test]
    fn rejects_unsupported_bit_depth() {
        let bytes = terrain_file(ALPS_BLOCK, &[(0, sub_block(0, 1, 11, 0))], &[0; 6]);

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }

    #[test]
    fn reads_version_and_attribution() {
        let bytes = alps_terrain_file();
        let terrain = Terrain::try_from_bytes(&bytes).expect("terrain should be valid");

        assert_eq!(terrain.version(), "2.0.0+2023.1");
        assert_eq!(terrain.attribution(), "Copernicus");
    }

    #[test]
    fn rejects_other_major_version() {
        let mut bytes = alps_terrain_file();
        bytes[6] = b'1';

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }

    #[test]
    fn rejects_unknown_magic() {
        let mut bytes = alps_terrain_file();
        bytes[0] = b'X';

        assert!(Terrain::try_from_bytes(&bytes).is_err());
    }
}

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

//! Converts the Copernicus DEM into an ADLR terrain file of `efb::terrain`.
//!
//! ```text
//! terrain-convert <DEM> <OUTPUT> <PATCH> <RELEASE> <ATTRIBUTION>
//! ```
//!
//! `DEM` is any raster GDAL reads in EPSG:4326, such as the VRT of the
//! GLO-90 tiles Kartograf builds. Each 1/16° sub-block gets the
//! coarsest level at which no cell lies more than `TOLERANCE` above the
//! highest terrain at `MAX_LEVEL`.
//!
//! The file's version takes its major and minor from the converter's
//! own, its patch from `PATCH` and the DEM's `RELEASE` as build
//! metadata: `2.0.0+2023.1`. `ATTRIBUTION` credits the DEM's sources.

use std::error::Error;
use std::fs;
use std::ops::Range;

use efb::terrain::MAGIC;
use gdal::raster::RasterBand;
use gdal::Dataset;

/// Meters a cell may lie above the highest terrain at `MAX_LEVEL`.
const TOLERANCE: f32 = 60.0;

// Level 4 cells of a 1/16° sub-block are about 430 m.
const MAX_LEVEL: u32 = 4;

// The layout `efb::terrain` documents.
const SUB_BLOCKS: usize = 16;
const DATUM: f32 = -512.0;
const BASE_STEP: f32 = 32.0;
const STEP: f32 = 16.0;
const SEA: u16 = 0xFFFF;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, dem, output, patch, release, attribution] = args.as_slice() else {
        return Err("usage: terrain-convert <DEM> <OUTPUT> <PATCH> <RELEASE> <ATTRIBUTION>".into());
    };
    let (major, minor) = (
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
    );
    let version = format!("{major}.{minor}.{}+{release}", patch.parse::<u32>()?);

    let dataset = Dataset::open(dem)?;
    let band = dataset.rasterband(1)?;
    let (mut index, mut tables, mut cells) = (Vec::new(), Vec::new(), Vec::new());
    let mut table = 0u16;

    for lat in -90..90 {
        for lon in -180..180 {
            let sub_blocks = fit_sub_blocks(&read_block(&dataset, &band, lat, lon)?);
            let offset = cells.len();

            if sub_blocks.iter().all(SubBlock::is_sea_level) {
                index.extend_from_slice(&SEA.to_le_bytes());
                index.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
                continue;
            }

            index.extend_from_slice(&table.to_le_bytes());
            index.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
            table += 1;

            for sub_block in sub_blocks {
                let level = sub_block.level.max(1) - 1;
                let packed = sub_block.base | (level as u16) << 9 | sub_block.bit_depth << 12;
                tables.extend_from_slice(&packed.to_le_bytes());
                tables.extend_from_slice(&u32::try_from(cells.len() - offset)?.to_le_bytes());
                cells.extend_from_slice(&sub_block.cells);
            }
        }
        eprintln!(
            "[terrain-convert] {lat}°: {} MB",
            (tables.len() + cells.len()) / 1_000_000
        );
    }

    let header = [&MAGIC[..], &text(&version)?, &text(attribution)?].concat();
    fs::write(output, [header, index, tables, cells].concat())?;
    Ok(())
}

/// The text as `efb::terrain` reads it: UTF-8, prefixed by its length.
fn text(text: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let len = u16::try_from(text.len())?;
    Ok([&len.to_le_bytes()[..], text.as_bytes()].concat())
}

/////////////////////////////////////////////////////////////////////////////
// DEM
/////////////////////////////////////////////////////////////////////////////

/// The heights of a block in meters, row by row from the north.
struct Heights {
    values: Vec<f32>,
    width: usize,
    height: usize,
}

/// The highest height of each cell of a block, row by row from the
/// south, as `efb::terrain` stores them.
struct Grid {
    cells_per_side: usize,
    highest: Vec<f32>,
}

/// Reads the block from `lat`, `lon` to a degree north and east in
/// full resolution, since GDAL's overviews average the summits away.
fn read_block(
    dataset: &Dataset,
    band: &RasterBand,
    lat: i32,
    lon: i32,
) -> gdal::errors::Result<Heights> {
    let [x0, dx, _, y0, _, dy] = dataset.geo_transform()?;
    let (columns, rows) = dataset.raster_size();
    let (columns, rows) = (columns as f64, rows as f64);

    // The pixels the block covers, also those its edges cut through.
    let left = ((f64::from(lon) - x0) / dx).floor().clamp(0.0, columns) as usize;
    let right = ((f64::from(lon + 1) - x0) / dx).ceil().clamp(0.0, columns) as usize;
    let top = ((f64::from(lat + 1) - y0) / dy).floor().clamp(0.0, rows) as usize;
    let bottom = ((f64::from(lat) - y0) / dy).ceil().clamp(0.0, rows) as usize;
    let (width, height) = (right - left, bottom - top);

    // Outside of the DEM lies sea level.
    if width == 0 || height == 0 {
        return Ok(Heights {
            values: vec![0.0],
            width: 1,
            height: 1,
        });
    }

    let size = (width, height);
    let buffer = band.read_as::<f32>((left as isize, top as isize), size, size, None)?;

    // Open ocean has no tile and reads as no data, which is sea level.
    let no_data = band.no_data_value().map(|value| value as f32);
    let values = buffer
        .data()
        .iter()
        .map(|&h| if Some(h) == no_data { 0.0 } else { h });

    Ok(Heights {
        values: values.collect(),
        width,
        height,
    })
}

impl Heights {
    fn grid(&self, cells_per_side: usize) -> Grid {
        let mut highest = Vec::with_capacity(cells_per_side * cells_per_side);

        for cell_row in (0..cells_per_side).rev() {
            let rows = pixels_of_cell(cell_row, cells_per_side, self.height);

            for cell_column in 0..cells_per_side {
                let columns = pixels_of_cell(cell_column, cells_per_side, self.width);
                let heights = rows
                    .clone()
                    .flat_map(|row| &self.values[row * self.width..][columns.clone()]);

                highest.push(heights.copied().fold(f32::NEG_INFINITY, f32::max));
            }
        }
        Grid {
            cells_per_side,
            highest,
        }
    }
}

impl Grid {
    fn at(&self, row: usize, column: usize) -> f32 {
        self.highest[row * self.cells_per_side + column]
    }
}

/// The pixels a cell covers, counted from the north or west. A pixel of
/// margin covers those the cell's edges cut through, as the DEM's grid
/// is offset by up to a pixel against the cells.
fn pixels_of_cell(cell: usize, n: usize, pixels: usize) -> Range<usize> {
    let start = cell * pixels / n;
    let end = ((cell + 1) * pixels).div_ceil(n);
    start.saturating_sub(1)..(end + 1).min(pixels)
}

/////////////////////////////////////////////////////////////////////////////
// Sub-Block
/////////////////////////////////////////////////////////////////////////////

struct SubBlock {
    base: u16,
    level: u32,
    bit_depth: u16,
    cells: Vec<u8>,
    elevations: Vec<f32>,
}

/// Fits each of the block's 16 × 16 sub-blocks, row by row from the
/// south, at the coarsest level within the tolerance.
fn fit_sub_blocks(heights: &Heights) -> Vec<SubBlock> {
    let grids: Vec<Grid> = (0..=MAX_LEVEL)
        .map(|level| heights.grid(SUB_BLOCKS << level))
        .collect();
    let finest = &grids[MAX_LEVEL as usize];

    (0..SUB_BLOCKS * SUB_BLOCKS)
        .map(|i| {
            let (row, column) = (i / SUB_BLOCKS, i % SUB_BLOCKS);
            (0..=MAX_LEVEL)
                .map(|level| SubBlock::encode(&grids[level as usize], row, column, level))
                .find(|sub_block| sub_block.overestimate(finest, row, column) <= TOLERANCE)
                .expect("the finest level should lie within the tolerance")
        })
        .collect()
}

impl SubBlock {
    /// Encodes the sub-block at `row`, `column` from the grid of its
    /// level, rounding each cell up. Level 0 lies at its base.
    fn encode(grid: &Grid, row: usize, column: usize, level: u32) -> SubBlock {
        let n = 1 << level;
        let heights: Vec<f32> = (0..n * n)
            .map(|i| grid.at(row * n + i / n, column * n + i % n))
            .collect();
        let lowest = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let highest = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);

        if level == 0 {
            let base = ((highest - DATUM) / BASE_STEP).ceil();
            return SubBlock {
                base: base as u16,
                level,
                bit_depth: 0,
                cells: Vec::new(),
                elevations: vec![DATUM + base * BASE_STEP],
            };
        }

        let base = ((lowest - DATUM) / BASE_STEP).floor();
        let values: Vec<u32> = heights
            .iter()
            .map(|h| ((h - DATUM - base * BASE_STEP) / STEP).ceil() as u32)
            .collect();
        let bit_depth = 32 - values.iter().max().copied().unwrap_or(0).leading_zeros();

        SubBlock {
            base: base as u16,
            level,
            bit_depth: bit_depth as u16,
            cells: pack(&values, bit_depth),
            elevations: values
                .iter()
                .map(|&v| DATUM + base * BASE_STEP + v as f32 * STEP)
                .collect(),
        }
    }

    /// How far the sub-block lies above the highest terrain at the
    /// finest level.
    fn overestimate(&self, finest: &Grid, row: usize, column: usize) -> f32 {
        let n = 1 << MAX_LEVEL;
        let cells_per_cell = 1 << (MAX_LEVEL - self.level);
        let cells_per_side = 1 << self.level;

        (0..n * n)
            .map(|i| {
                let (r, c) = (i / n, i % n);
                let elevation =
                    self.elevations[r / cells_per_cell * cells_per_side + c / cells_per_cell];
                elevation - finest.at(row * n + r, column * n + c)
            })
            .fold(0.0, f32::max)
    }

    fn is_sea_level(&self) -> bool {
        self.bit_depth == 0 && DATUM + f32::from(self.base) * BASE_STEP == 0.0
    }
}

/// Packs the values with `bit_depth` bits each, most significant bit
/// first.
fn pack(values: &[u32], bit_depth: u32) -> Vec<u8> {
    let mut bytes = vec![0; (values.len() * bit_depth as usize).div_ceil(8)];

    for (i, value) in values.iter().enumerate() {
        for bit in 0..bit_depth {
            if value >> (bit_depth - 1 - bit) & 1 == 1 {
                let at = i * bit_depth as usize + bit as usize;
                bytes[at / 8] |= 0x80 >> (at % 8);
            }
        }
    }
    bytes
}

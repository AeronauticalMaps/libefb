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

//! Converts the Copernicus DEM into a terrain file of the `efb` crate.
//!
//! ```text
//! terrain-convert <DEM> <OUTPUT> [TOLERANCE]
//! ```
//!
//! `DEM` is any raster GDAL reads in EPSG:4326, in meters, such as the
//! VRT of the GLO-90 tiles Kartograf builds. Each 1° × 1° block gets
//! the coarsest level at which no cell lies more than `TOLERANCE`
//! meters, 30 by default, above the terrain it covers. The file format
//! is documented in `efb::terrain`.

use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::{env, iter};

use efb::terrain::{MAGIC, VERSION};
use gdal::raster::RasterBand;
use gdal::Dataset;

const DEFAULT_TOLERANCE: f32 = 30.0;

// 2^11 cells per degree are the first level finer than the 1 200
// pixels per degree of GLO-90, so a cell covers at most one pixel.
const MAX_LEVEL: u8 = 11;

// The largest shift `efb::terrain` accepts.
const MAX_SHIFT: u8 = 7;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    let [_, dem, output, rest @ ..] = args.as_slice() else {
        return Err("usage: terrain-convert <DEM> <OUTPUT> [TOLERANCE]".into());
    };
    let tolerance = match rest.first() {
        Some(tolerance) => tolerance.parse()?,
        None => DEFAULT_TOLERANCE,
    };

    let dataset = Dataset::open(dem)?;
    let dem = Dem {
        band: dataset.rasterband(1)?,
        transform: dataset.geo_transform()?,
        size: dataset.raster_size(),
    };

    let mut index = Vec::with_capacity(180 * 360 * 8);
    let mut cells = Vec::new();

    // The index runs from south to north, and within a row from west
    // to east.
    for lat in -90..90 {
        for lon in -180..180 {
            let block = match dem.read_block(lat, lon)? {
                Some(heights) => Block::fit(&heights, tolerance),
                None => Block::SEA_LEVEL,
            };

            index.extend_from_slice(&u32::try_from(cells.len())?.to_le_bytes());
            index.extend_from_slice(&block.base.to_le_bytes());
            index.extend_from_slice(&[block.shift, block.level]);
            cells.extend_from_slice(&block.cells);
        }

        eprintln!("[terrain-convert] {lat}°: {} MB of cells", cells.len() / 1_000_000);
    }

    let mut file = BufWriter::new(File::create(output)?);
    file.write_all(&MAGIC)?;
    file.write_all(&VERSION.to_le_bytes())?;
    file.write_all(&index)?;
    file.write_all(&cells)?;
    file.flush()?;

    Ok(())
}

/////////////////////////////////////////////////////////////////////////////
// DEM
/////////////////////////////////////////////////////////////////////////////

struct Dem<'a> {
    band: RasterBand<'a>,
    transform: [f64; 6],
    size: (usize, usize),
}

/// The heights of a block in meters, row by row from the north.
struct Heights {
    values: Vec<f32>,
    width: usize,
    height: usize,
}

impl Dem<'_> {
    /// Reads the block from `lat`, `lon` to a degree north and east in
    /// full resolution, or `None` where it lies outside of the DEM.
    fn read_block(&self, lat: i32, lon: i32) -> gdal::errors::Result<Option<Heights>> {
        let (left, right) = (self.column(lon), self.column(lon + 1));
        let (top, bottom) = (self.row(lat + 1), self.row(lat));
        let (width, height) = (right - left, bottom - top);

        if width == 0 || height == 0 {
            return Ok(None);
        }

        let window = (left as isize, top as isize);
        let buffer = self
            .band
            .read_as::<f32>(window, (width, height), (width, height), None)?;

        // Open ocean has no tile and reads as no data, which is sea
        // level.
        let no_data = self.band.no_data_value().map(|value| value as f32);
        let values = buffer
            .data()
            .iter()
            .map(|&value| if Some(value) == no_data { 0.0 } else { value })
            .collect();

        Ok(Some(Heights {
            values,
            width,
            height,
        }))
    }

    fn column(&self, lon: i32) -> usize {
        let column = (f64::from(lon) - self.transform[0]) / self.transform[1];
        column.round().clamp(0.0, self.size.0 as f64) as usize
    }

    fn row(&self, lat: i32) -> usize {
        let row = (f64::from(lat) - self.transform[3]) / self.transform[5];
        row.round().clamp(0.0, self.size.1 as f64) as usize
    }
}

impl Heights {
    /// The lowest and highest height within each cell of a
    /// 2^level × 2^level grid, row by row from the south.
    fn extremes(&self, level: u8) -> Vec<(f32, f32)> {
        let cells_per_side = 1usize << level;
        let mut extremes = Vec::with_capacity(cells_per_side * cells_per_side);

        for cell_row in (0..cells_per_side).rev() {
            let rows = pixels_of_cell(cell_row, cells_per_side, self.height);

            for cell_column in 0..cells_per_side {
                let columns = pixels_of_cell(cell_column, cells_per_side, self.width);

                let heights = rows.clone().flat_map(|row| {
                    let start = row * self.width;
                    self.values[start + columns.start..start + columns.end].iter()
                });
                let (lowest, highest) = heights.fold(
                    (f32::INFINITY, f32::NEG_INFINITY),
                    |(lowest, highest), &h| (lowest.min(h), highest.max(h)),
                );

                extremes.push((lowest, highest));
            }
        }

        extremes
    }
}

/// The pixels the cell covers, counted from the north or west; at
/// least one, where a cell is smaller than a pixel.
fn pixels_of_cell(cell: usize, cells_per_side: usize, pixels: usize) -> Range<usize> {
    let start = cell * pixels / cells_per_side;
    let end = ((cell + 1) * pixels).div_ceil(cells_per_side);
    start..end.max(start + 1)
}

/////////////////////////////////////////////////////////////////////////////
// Block
/////////////////////////////////////////////////////////////////////////////

struct Block {
    base: i16,
    shift: u8,
    level: u8,
    cells: Vec<u8>,
}

impl Block {
    const SEA_LEVEL: Block = Block {
        base: 0,
        shift: 0,
        level: 0,
        cells: Vec::new(),
    };

    /// The coarsest block whose cells lie no more than `tolerance`
    /// meters above the heights they cover.
    fn fit(heights: &Heights, tolerance: f32) -> Block {
        for level in 0..MAX_LEVEL {
            let extremes = heights.extremes(level);
            let block = Block::encode(level, &extremes);

            if block.overestimate(&extremes) <= tolerance {
                return block;
            }
        }

        // At the finest level, only the rounding to the shift's steps
        // lies above the heights.
        Block::encode(MAX_LEVEL, &heights.extremes(MAX_LEVEL))
    }

    /// Encodes the highest height of each cell, rounded up, so the
    /// block never lies below the terrain.
    fn encode(level: u8, extremes: &[(f32, f32)]) -> Block {
        let highest = extremes
            .iter()
            .map(|&(_, highest)| highest)
            .fold(f32::NEG_INFINITY, f32::max);

        if level == 0 {
            return Block {
                base: highest.ceil() as i16,
                shift: 0,
                level,
                cells: Vec::new(),
            };
        }

        let base = extremes
            .iter()
            .map(|&(_, highest)| highest)
            .fold(f32::INFINITY, f32::min)
            .floor();
        let span = highest.ceil() - base;
        let shift = (0..=MAX_SHIFT)
            .find(|&shift| span <= (255u32 << shift) as f32)
            .expect("span of a block should fit the largest shift");
        let step = (1u32 << shift) as f32;

        let cells = extremes
            .iter()
            .map(|&(_, highest)| ((highest - base) / step).ceil() as u8)
            .collect();

        Block {
            base: base as i16,
            shift,
            level,
            cells,
        }
    }

    /// How far the block lies above the lowest height of any cell.
    fn overestimate(&self, extremes: &[(f32, f32)]) -> f32 {
        let elevations = self
            .cells
            .iter()
            .map(|&cell| f32::from(self.base) + f32::from(cell) * (1u32 << self.shift) as f32)
            .chain(iter::repeat(f32::from(self.base)));

        elevations
            .zip(extremes)
            .map(|(elevation, &(lowest, _))| elevation - lowest)
            .fold(0.0, f32::max)
    }
}

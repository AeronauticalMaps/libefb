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

//! Converts the Copernicus DEM into a terrain file of `efb::terrain`.
//!
//! ```text
//! terrain-convert <DEM> <OUTPUT> <PATCH> <RELEASE> <ATTRIBUTION>
//! ```
//!
//! `DEM` is any raster GDAL reads in EPSG:4326, such as the VRT of the
//! GLO-90 tiles Kartograf builds. Each 1° block gets the coarsest level
//! at which no cell lies more than `TOLERANCE` above its terrain.
//!
//! The file's version takes its major and minor from the converter's
//! own, its patch from `PATCH` and the DEM's `RELEASE` as build
//! metadata: `1.0.0+2023.1`. `ATTRIBUTION` credits the DEM's sources.

use std::error::Error;
use std::fs;
use std::ops::Range;

use efb::terrain::MAGIC;
use gdal::raster::RasterBand;
use gdal::Dataset;

/// Meters a cell may lie above the terrain it covers.
const TOLERANCE: f32 = 30.0;

// 2^11 cells per degree are finer than GLO-90's 1 200 pixels.
const MAX_LEVEL: u8 = 11;

// The largest shift `efb::terrain` accepts.
const MAX_SHIFT: u8 = 7;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, dem, output, patch, release, attribution] = args.as_slice() else {
        return Err("usage: terrain-convert <DEM> <OUTPUT> <PATCH> <RELEASE> <ATTRIBUTION>".into());
    };
    let (major, minor) = (env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"));
    let version = format!("{major}.{minor}.{}+{release}", patch.parse::<u32>()?);

    let dataset = Dataset::open(dem)?;
    let band = dataset.rasterband(1)?;
    let mut index = Vec::new();
    let mut cells = Vec::new();

    for lat in -90..90 {
        for lon in -180..180 {
            let block = Block::fit(&read_block(&dataset, &band, lat, lon)?);

            index.extend_from_slice(&u32::try_from(cells.len())?.to_le_bytes());
            index.extend_from_slice(&block.base.to_le_bytes());
            index.extend_from_slice(&[block.shift, block.level]);
            cells.extend_from_slice(&block.cells);
        }
        eprintln!("[terrain-convert] {lat}°: {} MB", cells.len() / 1_000_000);
    }

    let header = [&MAGIC[..], &text(&version)?, &text(attribution)?].concat();
    fs::write(output, [header, index, cells].concat())?;
    Ok(())
}

/// The text as `efb::terrain` reads it: UTF-8, prefixed by its length.
fn text(text: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let len = u16::try_from(text.len())?;
    Ok([&len.to_le_bytes()[..], text.as_bytes()].concat())
}

/// The heights of a block in meters, row by row from the north.
struct Heights {
    values: Vec<f32>,
    width: usize,
    height: usize,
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
    let column = |lon: i32| ((f64::from(lon) - x0) / dx).round().clamp(0.0, columns as f64) as usize;
    let row = |lat: i32| ((f64::from(lat) - y0) / dy).round().clamp(0.0, rows as f64) as usize;

    let (left, top) = (column(lon), row(lat + 1));
    let (width, height) = (column(lon + 1) - left, row(lat) - top);

    // Outside of the DEM lies sea level.
    if width == 0 || height == 0 {
        return Ok(Heights { values: vec![0.0], width: 1, height: 1 });
    }

    let size = (width, height);
    let buffer = band.read_as::<f32>((left as isize, top as isize), size, size, None)?;

    // Open ocean has no tile and reads as no data, which is sea level.
    let no_data = band.no_data_value().map(|value| value as f32);
    let values = buffer.data().iter().map(|&h| if Some(h) == no_data { 0.0 } else { h });

    Ok(Heights { values: values.collect(), width, height })
}

impl Heights {
    /// The lowest and highest height of each cell of a 2^level grid,
    /// row by row from the south, as `efb::terrain` stores them.
    fn extremes(&self, level: u8) -> Vec<(f32, f32)> {
        let n = 1usize << level;
        let mut extremes = Vec::with_capacity(n * n);

        for cell_row in (0..n).rev() {
            for cell_column in 0..n {
                let columns = pixels_of_cell(cell_column, n, self.width);
                let heights = pixels_of_cell(cell_row, n, self.height)
                    .flat_map(|row| &self.values[row * self.width..][columns.clone()]);

                extremes.push(heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &h| {
                    (lo.min(h), hi.max(h))
                }));
            }
        }
        extremes
    }
}

/// The pixels a cell covers; at least one where a cell is smaller.
fn pixels_of_cell(cell: usize, n: usize, pixels: usize) -> Range<usize> {
    let start = cell * pixels / n;
    start..((cell + 1) * pixels).div_ceil(n).max(start + 1)
}

struct Block {
    base: i16,
    shift: u8,
    level: u8,
    cells: Vec<u8>,
}

impl Block {
    /// The coarsest block within the tolerance, or the finest.
    fn fit(heights: &Heights) -> Block {
        for level in 0..=MAX_LEVEL {
            let extremes = heights.extremes(level);
            let block = Block::encode(level, &extremes);

            if level == MAX_LEVEL || block.overestimate(&extremes) <= TOLERANCE {
                return block;
            }
        }
        unreachable!("the finest level should always fit");
    }

    /// Encodes the highest height of each cell, rounded up, so the
    /// block never lies below the terrain. Level 0 has no cells and
    /// lies at its base.
    fn encode(level: u8, extremes: &[(f32, f32)]) -> Block {
        let highest = extremes.iter().map(|e| e.1).fold(f32::NEG_INFINITY, f32::max).ceil();
        if level == 0 {
            return Block { base: highest as i16, shift: 0, level, cells: Vec::new() };
        }

        let base = extremes.iter().map(|e| e.1).fold(f32::INFINITY, f32::min).floor();
        let shift = (0..=MAX_SHIFT)
            .find(|&shift| highest - base <= f32::from(255u16 << shift))
            .expect("span of a block should fit the largest shift");
        let step = f32::from(1u8 << shift);
        let cells = extremes.iter().map(|e| ((e.1 - base) / step).ceil() as u8).collect();

        Block { base: base as i16, shift, level, cells }
    }

    /// How far the block lies above the lowest height of a cell.
    fn overestimate(&self, extremes: &[(f32, f32)]) -> f32 {
        let step = f32::from(1u8 << self.shift);
        let elevation = |cell: usize| {
            f32::from(self.base) + self.cells.get(cell).map_or(0.0, |&c| f32::from(c) * step)
        };

        (0..extremes.len()).map(|cell| elevation(cell) - extremes[cell].0).fold(0.0, f32::max)
    }
}

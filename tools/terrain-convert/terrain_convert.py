# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Joe Pearson
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""Converts a DEM into an ADLR terrain file of `efb::terrain`.

Each 1° block splits into 16 x 16 sub-blocks, and each sub-block takes
the coarsest level at which no cell lies more than TOLERANCE above the
highest terrain at MAX_LEVEL. The file format is specified in
`efb/src/terrain/ADLR.md`.
"""

import argparse
import math
import struct
import sys

import numpy as np
from osgeo import gdal

# The major and minor of the files this converter writes; the major is
# the layout `efb::terrain` reads.
VERSION = "2.0"

TOLERANCE = 60  # m a cell may lie above the highest terrain at MAX_LEVEL
MAX_LEVEL = 4  # cells of about 430 m

# The layout `efb/src/terrain/ADLR.md` specifies.
MAGIC = b"ADLR"
SUB_BLOCKS = 16
DATUM, BASE_STEP, STEP = -512, 32, 16
SEA = 0xFFFF


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dem", help="a raster GDAL reads, in EPSG:4326, in meters")
    parser.add_argument("output", help="the ADLR file to write")
    parser.add_argument("--release", required=True, help="the DEM's release, such as 2023.1")
    parser.add_argument("--attribution", required=True, help="the credit of the DEM's sources")
    parser.add_argument("--patch", type=int, default=0, help="the patch of a fix of the data")
    args = parser.parse_args()

    gdal.UseExceptions()
    dem = gdal.Open(args.dem)
    index, tables, cells = bytearray(), bytearray(), bytearray()

    for lat in range(-90, 90):
        for lon in range(-180, 180):
            block = read_block(dem, lat, lon)
            sub_blocks = fit_sub_blocks(block) if block else []
            offset = len(cells)

            if all(base == -DATUM // BASE_STEP and not packed for base, _, _, packed in sub_blocks):
                index += struct.pack("<HI", SEA, offset)
                continue

            index += struct.pack("<HI", len(tables) // (SUB_BLOCKS**2 * 6), offset)
            for base, level, bit_depth, packed in sub_blocks:
                entry = base | (max(level, 1) - 1) << 9 | bit_depth << 12
                tables += struct.pack("<HI", entry, len(cells) - offset)
                cells += packed

        print(f"[terrain-convert] {lat}°: {(len(tables) + len(cells)) // 10**6} MB", file=sys.stderr)

    version = f"{VERSION}.{args.patch}+{args.release}"
    with open(args.output, "wb") as file:
        file.write(MAGIC + text(version) + text(args.attribution) + index + tables + cells)


def text(text):
    """The text as `efb::terrain` reads it: UTF-8, prefixed by its length."""
    data = text.encode()
    return struct.pack("<H", len(data)) + data


def read_block(dem, lat, lon):
    """The heights of the block from lat, lon to a degree north and east
    in full resolution, since GDAL's overviews average the summits away,
    with the fractional pixel at which the block starts and its span in
    pixels, (row, column) each."""
    x0, dx, _, y0, _, dy = dem.GetGeoTransform()
    north, west = (lat + 1 - y0) / dy, (lon - x0) / dx
    south, east = (lat - y0) / dy, (lon + 1 - x0) / dx

    # The pixels the block covers, also those its edges cut through.
    top, left = max(math.floor(north), 0), max(math.floor(west), 0)
    bottom, right = min(math.ceil(south), dem.RasterYSize), min(math.ceil(east), dem.RasterXSize)

    # Outside of the DEM lies sea level.
    if bottom <= top or right <= left:
        return None

    band = dem.GetRasterBand(1)
    heights = band.ReadAsArray(left, top, right - left, bottom - top).astype(np.float32)

    # Open ocean has no tile and reads as no data, which is sea level.
    if band.GetNoDataValue() is not None:
        heights[heights == band.GetNoDataValue()] = 0

    return heights, (north - top, west - left), (south - north, east - west)


def fit_sub_blocks(block):
    """Fits each of the block's 16 x 16 sub-blocks, row by row from the
    south, at the coarsest level within the tolerance, as (base, level,
    bit depth, packed cells)."""
    grids = [highest(*block, SUB_BLOCKS << level) for level in range(MAX_LEVEL + 1)]
    finest_side = 1 << MAX_LEVEL

    def fit(row, column):
        finest = sub_block(grids[MAX_LEVEL], row, column, finest_side)

        for level in range(MAX_LEVEL + 1):
            side = 1 << level
            base, values = encode(sub_block(grids[level], row, column, side), level)
            elevations = DATUM + base * BASE_STEP + values * STEP
            scale = finest_side // side

            # At MAX_LEVEL only the rounding to STEP lies above the terrain.
            if (np.kron(elevations, np.ones((scale, scale))) - finest).max() <= TOLERANCE:
                bit_depth = int(values.max()).bit_length() if level else 0
                return base, level, bit_depth, pack(values, bit_depth)

    return [fit(row, column) for row in range(SUB_BLOCKS) for column in range(SUB_BLOCKS)]


def highest(heights, start, span, cells_per_side):
    """The highest height of each cell of a grid over the block, row by
    row from the south, as `efb::terrain` stores them."""
    # A pixel the edge of a cell cuts through counts for both cells, so
    # each pixel first takes the highest of its neighbours.
    padded = np.pad(heights, 1, mode="edge")
    rows = np.maximum(np.maximum(padded[:-2], padded[1:-1]), padded[2:])
    dilated = np.maximum(np.maximum(rows[:, :-2], rows[:, 1:-1]), rows[:, 2:])

    def edges(axis):
        cells = np.arange(cells_per_side) * span[axis] / cells_per_side
        return np.floor(start[axis] + cells).astype(int).clip(0, heights.shape[axis] - 1)

    grid = np.maximum.reduceat(dilated, edges(0), axis=0)
    return np.maximum.reduceat(grid, edges(1), axis=1)[::-1]


def sub_block(grid, row, column, side):
    return grid[row * side : (row + 1) * side, column * side : (column + 1) * side]


def encode(heights, level):
    """The base of the sub-block and the value of each cell, rounded up
    so the sub-block never lies below the terrain. Level 0 has no cells
    and lies at its base."""
    if level == 0:
        return math.ceil((heights.max() - DATUM) / BASE_STEP), np.zeros((1, 1), dtype=int)

    base = math.floor((heights.min() - DATUM) / BASE_STEP)
    return base, np.ceil((heights - DATUM - base * BASE_STEP) / STEP).astype(int)


def pack(values, bit_depth):
    """The values with bit_depth bits each, most significant bit first."""
    bits = values.ravel()[:, None] >> np.arange(bit_depth - 1, -1, -1) & 1
    return np.packbits(bits.astype(np.uint8)).tobytes()


if __name__ == "__main__":
    main()

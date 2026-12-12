# ADLR -- Adaptive DEM Lookup Raster

ADLR stores the terrain elevation of the whole earth, or of a region,
in a single file, from which any point's elevation is read with a few
array accesses. It reads as *Adler*, German for eagle -- the bird that
glides -- as it is built for best glide: rays sampled every second
around the aircraft.

This document specifies the major version 2.

## Properties

- **Conservative.** Each cell holds the highest elevation within it,
  rounded up. A lookup never lies below the source DEM, so no ridge is
  ever lower than in the source.
- **Adaptive.** The earth is split into 1° × 1° blocks of 16 × 16
  sub-blocks. Each sub-block picks its own resolution and stores its
  cells with the bits its span needs, so flat land and the sea cost
  almost nothing while mountains keep their detail.
- **Random access.** A lookup reads an index entry, a sub-block entry
  and up to 2 bytes of cells. A reader can borrow the file as it is,
  for example memory-mapped, without decoding or copying it.

Like Esri's LERC (Limited Error Raster Compression), ADLR packs the
values of a block with the bits its span needs. Unlike LERC, a
sub-block also picks its own resolution, the error is one-sided, and
any single cell can be read without decoding its block.

## Conventions

- All integers are little-endian and unsigned unless stated otherwise.
- Coordinates are WGS 84 latitude and longitude in degrees.
- Elevations are meters above the source DEM's vertical datum, EGM2008
  for the Copernicus DEM.
- Rows run from south to north, and within a row from west to east.
- A range `a..b` includes `a` and excludes `b`.

## Layout

| Section          | Size                       | Content                              |
|------------------|----------------------------|--------------------------------------|
| Header           | variable                   | magic, version, attribution          |
| Index            | 180 × 360 × 6 bytes        | one entry per block                  |
| Sub-block tables | 16 × 16 × 6 bytes each     | one table per block on land          |
| Cells            | variable                   | the cells of all sub-blocks          |

### Header

| Field       | Type          | Content                                            |
|-------------|---------------|----------------------------------------------------|
| magic       | 4 bytes       | `ADLR`                                             |
| version     | text          | SemVer of the file, such as `2.0.0+2023.1`         |
| attribution | text          | credit of the source DEM, shown with the terrain   |

A text is its length in bytes as `u16`, followed by that many bytes of
UTF-8.

The version's major is the layout this document specifies; a reader
rejects any other major. Its minor counts a feature of the writer and
its patch a fix of the data. Its build metadata names the release of
the source DEM, such as `2023.1` for the Copernicus DEM 2023_1. Two
files of the same version hold the same data.

### Index

The index holds 180 × 360 entries, one per block. The block from
latitude `lat` to `lat + 1` and longitude `lon` to `lon + 1` has the
entry `(lat + 90) × 360 + (lon + 180)`.

| Bytes | Type  | Field                                                        |
|-------|-------|--------------------------------------------------------------|
| 0..2  | `u16` | number of the block's sub-block table; `0xFFFF` for the sea  |
| 2..6  | `u32` | offset of the block's first cell in the cells section        |

A block in the sea lies at 0 m everywhere and has no sub-block table.
The tables are numbered from 0 in the order they follow the index, so
the section holds as many tables as the highest number plus one.

### Sub-Block Tables

A table holds 16 × 16 entries, one per sub-block of 1/16° × 1/16°,
about 7 km. The sub-block in row `r` and column `c` of its block has
the entry `r × 16 + c`.

| Bytes | Type  | Field                                                        |
|-------|-------|--------------------------------------------------------------|
| 0..2  | `u16` | base, level and bit depth, packed as below                   |
| 2..6  | `u32` | offset of the sub-block's cells from the block's first cell  |

| Bits   | Field     | Content                                                 |
|--------|-----------|---------------------------------------------------------|
| 0..9   | base      | lowest elevation of the sub-block in steps of 32 m      |
| 9..12  | level - 1 | the sub-block has 2^level × 2^level cells, level 1..=8  |
| 12..16 | bit depth | bits per cell, 0..=10; 0 for a sub-block at its base    |

| Level | Cells per side | Cell size |
|-------|----------------|-----------|
| 1     | 2              | 3.5 km    |
| 2     | 4              | 1.7 km    |
| 3     | 8              | 870 m     |
| 4     | 16             | 430 m     |
| 5     | 32             | 220 m     |
| 6     | 64             | 110 m     |
| 7     | 128            | 54 m      |
| 8     | 256            | 27 m      |

A sub-block of bit depth 0 has no cells and lies at its base
everywhere; its level is meaningless.

### Cells

The cells of a sub-block are a bit stream starting at a full byte:
2^level × 2^level values of its bit depth, most significant bit first,
row by row. Its length is `ceil(cells × bit depth / 8)` bytes.

## Elevation

The elevation of a cell with the value `v` in a sub-block with the
base `b` is:

```text
elevation = -512 + b × 32 + v × 16   meters
```

The datum of -512 m lies below the Dead Sea; a 9-bit base reaches
15 840 m and a 10-bit value spans 16 368 m, more than any sub-block on
earth.

## Lookup

To read the elevation at latitude `lat` and longitude `lon`:

1. Reject a point outside of -90..=90 and -180..=180.
2. Find the block: row `floor(lat + 90)`, column `floor(lon + 180)`.
   The north pole belongs to the last row and the antimeridian at
   +180° to the last column.
3. Read the index entry. A block in the sea lies at 0 m.
4. Find the sub-block from the fraction of the point within its block,
   `floor(fraction × 16)` along each axis, and read its entry.
5. A sub-block of bit depth 0 lies at its base.
6. Find the cell from the fraction within the sub-block,
   `floor(fraction × 2^level)` along each axis; the edge at 1 belongs to
   the last cell.
7. Read the value at bit `cell × bit depth` of the sub-block's cells:
   it spans at most 2 bytes.

## Validation

Before its first lookup, a reader checks:

- the magic and the version's major;
- that the index and the sub-block tables lie within the file;
- that no sub-block has a bit depth above 10;
- that no sub-block's cells reach past the end of the file.

A lookup can then trust every entry.

## Writing

A writer guarantees that a lookup never lies below the source DEM:

- A cell's value is the highest elevation of every source pixel its
  area touches, including those its edges cut through, rounded up to
  the next step of 16 m above its base.
- A sub-block at its base takes the highest elevation of its area,
  rounded up to the next step of 32 m.
- A sub-block's base is the lowest cell elevation, rounded down to a
  step of 32 m.

Within that guarantee, the writer picks each sub-block's level, and
marks a block as sea if all its sub-blocks have bit depth 0 and lie at
0 m. The
converter in `tools/terrain-convert` takes the coarsest level at which
no cell lies more than 60 m above the highest terrain at level 4.

## Limits

- An offset is 32 bits, so the cells of a file reach at most 4 GiB.
- A file holds at most 65 535 blocks on land, more than the 26 475 of
  the Copernicus DEM.

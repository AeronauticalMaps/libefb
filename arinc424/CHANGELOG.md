# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.0] - 2026-12-28

### Added

- Serialize errors with the `serde` feature
- Header records 1 and 2, and the additional header records
- `Version` of the specification that a record is written in: ARINC
  424-17, 424-18 or 424-23
- RNAV usage of a waypoint, which is part of the record before ARINC 424-23
- VFR checkpoint flag of an airport and a waypoint since ARINC 424-23

### Changed

- An error points to the columns of the record at which it occurred;
  its kind is the `ErrorKind`
- A field is parsed with `from_bytes(bytes, start, version)` at its byte
  offset
- `Records::new` takes the version of the data and yields `RawRecord`s
- A record is converted from a `RawRecord`, which holds the bytes and their
  version, instead of the bytes only
- The runway gradient is decoded when the runway is parsed, so
  `RwyGrad::as_decimal` can't fail anymore
- The UAV field of an airspace is optional and `None` before ARINC 424-23

### Fixed

- Read the first data record after a header record
- Read the five characters long runway gradient of ARINC 424-17 and 424-18
- Ignore the columns of the UAV field and the threshold source before ARINC
  424-23
- Accept `T` as source only since ARINC 424-23
- Accept the restrictive airspace type `L` only since ARINC 424-23 and `N`
  only after 424-17
- Accept the controlled airspace types `U` and `V` only since ARINC 424-23
- Accept the name format indicator `V` only since ARINC 424-23
- Accept the time codes `P` and `U` only after ARINC 424-17
- Read the datums of ARINC 424 that were missing, by the version that
  defines them

## [0.4.1] - 2026-11-13

### Added

- Displaced threshold distance of the runway record

### Fixed

- Read the magnetic variation in degrees and tenths

## [0.4.0] - 2026-02-23

### Added

- EuroNav 7 compatibility for controlled and restrictive airspace types
- Restrictive airspace record

## [0.3.0] - 2026-01-28

### Added

- Controlled airspace record
- Record iterator (`Records`) for streaming raw ARINC 424 data
- Derive macro for generating record parsers with less boilerplate
- Benchmarks for record parsing performance

### Changed

- Refactored fields and records module structure
- Enhanced error handling with more descriptive error types
- Optimized parsing performance using byte-based parsing

## [0.2.0] - 2025-11-10

### Added

- Location indicator (ICAO code) field for records
- AIRAC cycle field for tracking data currency

### Fixed

- AIRAC field naming consistency

## [0.1.2] - 2025-06-15

### Fixed

- Range check validation for latitude coordinates

## [0.1.1] - 2025-05-25

### Added

- Runway record parsing

### Changed

- Updated package metadata for crates.io publishing

### Fixed

- Clippy warnings

## [0.1.0] - 2024-09-02

### Added

- ARINC 424-23 format parser
- Airport record parsing
- Waypoint record parsing
- Field types for coordinates, identifiers, and navigation data

[0.5.0]: https://github.com/AeronauticalMaps/libefb/compare/arinc424-v0.4.1...arinc424-v0.5.0
[0.4.1]: https://github.com/AeronauticalMaps/libefb/compare/arinc424-v0.4.0...arinc424-v0.4.1
[0.4.0]: https://github.com/AeronauticalMaps/libefb/compare/arinc424-v0.3.0...arinc424-v0.4.0
[0.3.0]: https://github.com/AeronauticalMaps/libefb/releases/tag/arinc424-v0.3.0

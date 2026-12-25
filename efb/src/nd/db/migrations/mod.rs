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

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};

use crate::error::{Error, Result};

const INITIAL: &str = include_str!("V001__Initial_navigation_data.sql");
const OPTIONAL_RUNWAY_DATA: &str = include_str!("V002__Optional_runway_data.sql");
const TERRITORY_LETTERS: &str = include_str!("V003__Territory_letters.sql");
const ALERT_AREAS: &str = include_str!("V004__Alert_areas.sql");
const ANY_SOURCE_FORMAT: &str = include_str!("V005__Any_source_format.sql");
const ERRORS: &str = include_str!("V006__Errors.sql");
const DROP_SOURCE_NAME: &str = include_str!("V007__Drop_source_name.sql");
const METADATA: &str = include_str!("V008__Metadata.sql");

#[allow(unused)]
pub(super) const SCHEMA_VERSION: u32 = 8;

/// Brings the database up to [`SCHEMA_VERSION`].
///
/// Also turns on `PRAGMA foreign_keys` for this connection so the
/// `ON DELETE CASCADE` behaviour we rely on is actually honoured.
/// Foreign keys are a per-connection pragma in SQLite and libefb
/// doesn't own the connection, so we flip it here where we know
/// we're about to touch the schema.
pub(super) fn migrate(conn: &mut Connection) -> Result<()> {
    // the foreign keys can't be switched within a transaction
    if !conn.is_autocommit() {
        return Err(Error::Database(
            "migrate() should not be called inside an active transaction".into(),
        ));
    }

    // a migration that rebuilds a table drops it, which would cascade
    // with the foreign keys on, so they are off while the migrations run
    // ("Making Other Kinds Of Table Schema Changes" of SQLite's ALTER
    // TABLE)
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    migrations().to_latest(conn)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;

    let foreign_keys_enabled: i64 =
        conn.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;

    if foreign_keys_enabled == 1 {
        Ok(())
    } else {
        Err(Error::Database(
            "failed to enable SQLite foreign keys".into(),
        ))
    }
}

fn migrations() -> Migrations<'static> {
    // Adding a future migration: append a new `M::up(...)`, bump
    // `SCHEMA_VERSION`, and drop the matching `XXX.sql` file in this module.
    Migrations::new(vec![
        M::up(INITIAL),
        M::up(OPTIONAL_RUNWAY_DATA),
        M::up(TERRITORY_LETTERS),
        M::up(ALERT_AREAS),
        M::up(ANY_SOURCE_FORMAT).foreign_key_check(),
        M::up(ERRORS),
        M::up(DROP_SOURCE_NAME),
        M::up(METADATA),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        migrations().validate().expect("migrations should be valid");
    }

    #[test]
    fn fresh_database_runs_migrations() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION as i64);
    }

    #[test]
    fn alert_areas_clear_stored_airspaces() {
        let mut conn = Connection::open_in_memory().expect("database should open");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("foreign keys should be enabled");
        migrations()
            .to_version(&mut conn, 3)
            .expect("schema 3 should be created");

        conn.execute_batch(
            "INSERT INTO partitions (id, source_format) VALUES ('ed', 'aixm');
             INSERT INTO airspaces (partition_id, name, airspace_type, ceiling_kind,
                                    floor_kind, min_lat, min_lon, max_lat, max_lon)
             VALUES ('ed', 'KOELN/BONN', 'ctr', 'msl', 'gnd', 50.7, 6.9, 51.0, 7.4);
             INSERT INTO airspace_vertices (airspace_id, ring, ordinal, lat, lon)
             VALUES (1, 0, 0, 51.0, 7.0);",
        )
        .expect("airspace should be stored in schema 3");

        migrate(&mut conn).expect("schema 4 should be migrated to");

        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("table should be counted")
        };
        assert_eq!(count("airspaces"), 0);
        assert_eq!(count("airspace_vertices"), 0);
        assert_eq!(count("airspaces_rtree"), 0);

        conn.execute(
            "INSERT INTO airspaces (partition_id, name, airspace_type, ceiling_kind,
                                    floor_kind, min_lat, min_lon, max_lat, max_lon)
             VALUES ('ed', 'ITZEHOE', 'alert', 'fl', 'gnd', 53.9, 9.5, 54.1, 9.7)",
            [],
        )
        .expect("alert area should be stored");
        assert_eq!(count("airspaces_rtree"), 1);
    }

    #[test]
    fn any_source_format_keeps_stored_navigation_data() {
        let mut conn = Connection::open_in_memory().expect("database should open");
        migrations()
            .to_version(&mut conn, 4)
            .expect("schema 4 should be created");

        conn.execute_batch(
            "INSERT INTO partitions (id, source_format) VALUES ('ed', 'aixm');
             INSERT INTO airspaces (partition_id, name, airspace_type, ceiling_kind,
                                    floor_kind, min_lat, min_lon, max_lat, max_lon)
             VALUES ('ed', 'KOELN/BONN', 'ctr', 'msl', 'gnd', 50.7, 6.9, 51.0, 7.4);",
        )
        .expect("airspace should be stored in schema 4");

        migrate(&mut conn).expect("schema 5 should be migrated to");

        conn.execute(
            "INSERT INTO partitions (id, source_format) VALUES ('ek', 'ofmx')",
            [],
        )
        .expect("partition of any source format should be stored");

        let airspaces: i64 = conn
            .query_row("SELECT count(*) FROM airspaces", [], |row| row.get(0))
            .expect("airspaces should be counted");
        assert_eq!(airspaces, 1);

        // the airspaces still reference the partitions, and are deleted
        // with them
        conn.execute("DELETE FROM partitions WHERE id = 'ed'", [])
            .expect("partition should be deleted");
        let airspaces: i64 = conn
            .query_row("SELECT count(*) FROM airspaces", [], |row| row.get(0))
            .expect("airspaces should be counted");
        assert_eq!(airspaces, 0);
    }

    #[test]
    fn running_twice_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        migrate(&mut conn).unwrap();
    }
}

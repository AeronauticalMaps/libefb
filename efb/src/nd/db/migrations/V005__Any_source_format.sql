-- SPDX-License-Identifier: Apache-2.0
-- Copyright 2026 Joe Pearson
--
-- Licensed under the Apache License, Version 2.0 (the "License");
-- you may not use this file except in compliance with the License.
-- You may obtain a copy of the License at
--
--     http://www.apache.org/licenses/LICENSE-2.0
--
-- Unless required by applicable law or agreed to in writing, software
-- distributed under the License is distributed on an "AS IS" BASIS,
-- WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
-- See the License for the specific language governing permissions and
-- limitations under the License.

-- The source format is checked when it's read, so a new format needs no
-- migration. SQLite can't drop a CHECK constraint, so the table is
-- rebuilt. The foreign keys are off during the migrations, so dropping
-- the partitions cascades to nothing, and the references to them hold
-- once the new table takes their name.
CREATE TABLE partitions_new (
    id              TEXT PRIMARY KEY NOT NULL,
    source_format   TEXT NOT NULL,
    source_name     TEXT,
    airac_cycle     INTEGER,    -- YYNN, e.g. 2510 for AIRAC 25/10
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

INSERT INTO partitions_new (id, source_format, source_name, airac_cycle, created_at)
SELECT id, source_format, source_name, airac_cycle, created_at
FROM partitions;

DROP TABLE partitions;

ALTER TABLE partitions_new RENAME TO partitions;

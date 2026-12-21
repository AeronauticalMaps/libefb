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

-- Errors of the records that were skipped when the partition was read.
CREATE TABLE errors (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    partition_id    TEXT NOT NULL
                    REFERENCES partitions(id) ON DELETE CASCADE,
    error           BLOB NOT NULL   -- the serialized error as JSONB
) STRICT;

CREATE INDEX idx_errors_partition ON errors(partition_id);

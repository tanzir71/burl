---
name: migrate-postgres
description: Back up a PostgreSQL database, rehearse additive schema changes on a restored copy and ask before applying the reviewed SQL.
---

# Back up and migrate PostgreSQL

Use a trusted database you own with matching PostgreSQL client tools on PATH and an account that can create databases. Configure libpq authentication beforehand. Never enter a password in the run sheet. Pause writes during the migration.

1. Supply a destination like `owner@localhost:5432/store`, the relative path to a UTF-8 SQL file and an HTTP or HTTPS app health URL. Remote hosts require TLS certificate verification.
2. Review the destination. Burl records the schema and counts each table, writes a timestamped custom archive outside the project and verifies the archive lists tables.
3. Approve a restore into a new check database. The schema and counts must match. Burl rehearses the SQL in a single transaction and checks the result.
4. Review the exact SQL and database again before applying. Burl checks the source file, archive, schema and counts for changes. It compares the original database with the rehearsal and checks the app.
5. For undo, stop clients and approve restoring to a separate database and switching names. Changes since backup disappear from the active database. The migrated database stays available under the displayed name.

Use simple CREATE TABLE, ALTER TABLE ADD COLUMN or CREATE INDEX statements with ordinary names, common column types and literal defaults. Scripts with client commands or transaction control are refused. This flow is for a single owner. Check copies and renamed databases contain real data and remain on the server. Protect the local backup and remove copies yourself when no longer needed.

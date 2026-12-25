//! Rehearse a local SQL file against a checked restore before approving
//! a write to the requested database. Only libpq handles authentication.
use super::*;
use regex::Regex;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

static RULES: LazyLock<V> = LazyLock::new(|| {
    serde_json::to_value(
        toml::from_str::<toml::Value>(include_str!("../../../../rules/postgres.toml"))
            .expect("PostgreSQL rules"),
    )
    .unwrap()
});
static DDL: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let rules = &RULES["ddl"];
    rules["statements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pattern| {
            let mut raw = pattern.as_str().unwrap().to_owned();
            for token in ["column", "kind", "table", "name"] {
                raw = raw.replace(&format!("<{token}>"), string(rules, token));
            }
            Regex::new(&format!("(?i-u)^(?:{raw})$")).expect("DDL grammar")
        })
        .collect()
});

fn validate_sql(sql: &str) -> Result<()> {
    ensure!(
        sql.is_ascii() && !sql.contains(['\\', '\0']) && sql.len() <= 65536,
        "Use a short, plain SQL file without client commands"
    );
    let scrubbed = sql
        .lines()
        .filter(|l| !l.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut count = 0;
    for item in scrubbed.split(';').map(str::trim).filter(|v| !v.is_empty()) {
        ensure!(
            DDL.iter().any(|p| p.is_match(item)),
            "Use supported CREATE TABLE, ADD COLUMN or CREATE INDEX statements without expressions"
        );
        count += 1;
    }
    ensure!(count > 0, "The migration contains no statements");
    ensure!(
        burl_core::answers::mask(sql, "").1.is_empty(),
        "The SQL file contains sensitive text. Review it locally first."
    );
    Ok(())
}

fn read_migration(root: &Path, name: &str) -> Result<String> {
    let mut path = root.to_owned();
    ensure!(name.ends_with(".sql"), "Use a project .sql file");
    for part in name.replace('\\', "/").split('/') {
        ensure!(
            deploy::word(part),
            "Use a relative file path inside the project"
        );
        path.push(part);
        ensure!(!path.is_symlink(), "Migration path contains a link");
    }
    ensure!(
        path.canonicalize()?.starts_with(root.canonicalize()?)
            && path.is_file()
            && path.metadata()?.len() <= 65536,
        "Use a small project SQL file"
    );
    let sql = fs::read_to_string(path)?;
    validate_sql(&sql)?;
    Ok(sql)
}

fn destination(address: &str) -> Result<V> {
    let (role, rest) = address
        .split_once('@')
        .context("Use role@host:port/database")?;
    let (host, rest) = rest.split_once(':').context("Supply the database port")?;
    let (port, db) = rest.split_once('/').context("Supply the database name")?;
    let port = port.parse::<u16>()?;
    let identifier = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    ensure!(
        identifier(role)
            && role.len() <= 63
            && deploy::word(host)
            && port != 0
            && identifier(db)
            && db.len() <= 35
            && !matches!(db, "postgres" | "template0" | "template1"),
        "Use a simple application database name and role without credentials"
    );
    let mut nonce = [0; 6];
    getrandom::fill(&mut nonce)
        .map_err(|_| anyhow::anyhow!("Could not allocate a database name"))?;
    let tag = burl_core::release::hex(&nonce);
    Ok(
        json!({"address":address,"role":role,"host":host,"port":port,"name":db,
        "trial":format!("{db}_check_{tag}"),"restored":format!("{db}_restored_{tag}"),"kept":format!("{db}_kept_{tag}")}),
    )
}

fn counts(raw: &str) -> Result<V> {
    let mut rows = BTreeMap::new();
    for line in raw.lines() {
        let (name, n): (String, u64) = serde_json::from_str(line)?;
        ensure!(
            !name.is_empty() && rows.insert(name, n).is_none(),
            "Invalid table count"
        );
    }
    ensure!(
        !rows.is_empty(),
        "Expected a database with application tables"
    );
    Ok(serde_json::to_value(rows)?)
}

fn signature(raw: &str) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    ensure!(!raw.trim().is_empty(), "No schema returned");
    for line in raw.lines() {
        if !line.starts_with("\\restrict ") && !line.starts_with("\\unrestrict ") {
            digest.update(line);
            digest.update(b"\n");
        }
    }
    Ok(burl_core::release::hex(&digest.finalize()))
}

fn client_line(db: &V, op: &str, database: &str, mode: Mode) -> Result<String> {
    let mut b = Bindings::new(db.clone());
    b.vars["database"] = database.into();
    b.fill(
        RULES["commands"][op]
            .as_str()
            .context("Unknown database operation")?,
        mode,
    )
}

impl Worker {
    fn database_setup(&mut self) -> Result<V> {
        let addr = self.ask_value(
            "Which PostgreSQL database?".into(),
            "role@host:port/database · Use libpq authentication. Never type a password here."
                .into(),
        )?;
        let mut db = destination(&addr)?;
        let file = self.ask_value(
            "Which migration file?".into(),
            "Relative project path, for example migrations/2026.sql".into(),
        )?;
        let sql = read_migration(&self.cwd, &file)?;
        let health = deploy::health_address(&self.ask_value(
            "Which app health URL should return HTTP 200?".into(),
            "Use an HTTP or HTTPS URL without credentials".into(),
        )?)?;
        let base = self
            .backups
            .root
            .clone()
            .unwrap_or_else(|| self.home.join(".burl/backups"));
        fs::create_dir_all(&base)?;
        ensure!(
            !base.canonicalize()?.starts_with(self.cwd.canonicalize()?),
            "Keep database backups outside the project"
        );
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let prefix = format!("postgres-{time}-");
        let dir = tempfile::Builder::new().prefix(&prefix).tempdir_in(base)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
        }
        let archive = dir
            .keep()
            .join(format!("{}-{time}.dump", string(&db, "name")));
        db["backup"] = json!(archive);
        db["file"] = file.into();
        db["sql"] = sql.into();
        db["health"] = health.into();
        Ok(db)
    }

    fn database_ops(&self, s: &V) -> Result<Vec<(&'static str, &'static str)>> {
        let risk = Risk::declared(s);
        ensure!(
            risk.level == Level::H && risk.network && s["always"] != true,
            "Review database access first"
        );
        let ops = if self.undoing {
            vec![
                ("schema", "name"),
                ("list", "name"),
                ("create", "restored"),
                ("restore", "restored"),
                ("counts", "restored"),
                ("schema", "restored"),
                ("rename", "name"),
                ("counts", "name"),
            ]
        } else {
            match string(s, "id") {
                "backup" => vec![
                    ("counts", "name"),
                    ("schema", "name"),
                    ("dump", "name"),
                    ("list", "name"),
                ],
                "rehearse" => vec![
                    ("create", "trial"),
                    ("restore", "trial"),
                    ("counts", "trial"),
                    ("schema", "trial"),
                    ("apply", "trial"),
                ],
                "apply" => vec![("schema", "name"), ("counts", "name"), ("apply", "name")],
                "check" => vec![("counts", "name"), ("schema", "name")],
                _ => bail!("Unknown database operation"),
            }
        };
        Ok(ops)
    }

    pub(super) fn database_review(&self, s: &V) -> Result<String> {
        let db = &self.b.vars["db"];
        let mut lines = vec![self.b.raw("{db.address}\nBackup · {db.backup}")?];
        for (op, which) in self.database_ops(s)? {
            let line = client_line(db, op, string(db, which), self.mode())?;
            let risk = self.risk(&line);
            ensure!(!risk.blocked() && !risk.admin, "Refused database command");
            lines.push(line);
        }
        if self.undoing {
            lines.push(self.swap_sql()?);
        } else if matches!(string(s, "id"), "rehearse" | "apply") {
            lines.push(self.b.raw("{db.file}\n{db.sql}")?);
        }
        if self.undoing || s["id"] == "check" {
            lines.push(self.b.raw("Health check · {db.health}")?);
        }
        Ok(lines.join("\n"))
    }

    fn swap_sql(&self) -> Result<String> {
        Bindings::new(self.b.vars["db"].clone()).raw(string(&RULES["sql"], "swap"))
    }

    fn pg(&mut self, s: &V, op: &str, which: &str) -> Result<String> {
        ensure!(
            self.database_ops(s)?.contains(&(op, which)),
            "Database operation was not reviewed"
        );
        let db = &self.b.vars["db"];
        let line = client_line(db, op, string(db, which), self.mode())?;
        let risk = self.risk(&line);
        ensure!(!risk.blocked() && !risk.admin, "Refused database command");
        let root = self._temp.path().to_owned();
        match op {
            "counts" => fs::write(root.join("counts.sql"), string(&RULES["sql"], "counts"))?,
            "rename" => fs::write(root.join("swap.sql"), self.swap_sql()?)?,
            "apply" => {
                let sql = read_migration(&self.cwd, string(db, "file"))?;
                ensure!(sql == db["sql"], "Migration SQL changed after review");
                fs::write(root.join("migration.sql"), sql)?;
            }
            _ => {}
        }
        let mut env = self.env.clone();
        for key in ["PGSERVICE", "PGHOSTADDR", "PGOPTIONS"] {
            ensure!(
                std::env::var_os(key).is_none_or(|v| v.is_empty()),
                "Remove {key} before running a migration"
            );
        }
        let local = matches!(string(db, "host"), "127.0.0.1" | "localhost");
        if !local {
            env.insert("PGSSLMODE".into(), "verify-full".into());
        }
        env.insert("PGCONNECT_TIMEOUT".into(), "5".into());
        env.insert("PGCLIENTENCODING".into(), "UTF8".into());
        env.insert("PGOPTIONS".into(), "-c lock_timeout=5000".into());
        let result = process::run(
            &root,
            &env,
            &line,
            seconds(s, "timeout_s", 600),
            false,
            |_| self.poll(),
        )?;
        if result.code != 0 {
            let detail = burl_core::answers::mask(&result.err, &self.home.to_string_lossy()).0;
            bail!(
                "Database operation {op} failed · exit {} · {}",
                result.code,
                detail.chars().take(500).collect::<String>()
            );
        }
        Ok(result.out)
    }

    fn snapshot_database(&mut self, s: &V, which: &str) -> Result<V> {
        let rows = counts(&self.pg(s, "counts", which)?)?;
        let schema = signature(&self.pg(s, "schema", which)?)?;
        Ok(json!({"schema":schema,"rows":rows}))
    }
    fn verify_snapshot(&mut self, s: &V, which: &str, expected: &str) -> Result<()> {
        let observed = self.snapshot_database(s, which)?;
        ensure!(
            observed == self.b.vars[expected],
            "The schema or table row counts differ from {expected}"
        );
        Ok(())
    }
    fn verify_archive(&self) -> Result<()> {
        let path = PathBuf::from(self.b.raw("{db.backup}")?);
        ensure!(
            release::artifact(&path)? == self.b.vars["archive"],
            "Backup changed after creation"
        );
        Ok(())
    }
    fn inspect_dump(&mut self, s: &V) -> Result<()> {
        let listing = self.pg(s, "list", "name")?;
        ensure!(
            listing.lines().any(|l| l
                .split_once(';')
                .is_some_and(|(_, v)| v.split_whitespace().nth(2) == Some("TABLE"))),
            "Backup has no tables"
        );
        Ok(())
    }
    fn restore_database(&mut self, s: &V, which: &str) -> Result<()> {
        self.verify_archive()?;
        self.pg(s, "create", which)?;
        self.pg(s, "restore", which)?;
        self.verify_snapshot(s, which, "original")
    }

    pub(super) fn database_step(&mut self, s: &V) -> Result<V> {
        if self.undoing {
            ensure!(
                signature(&self.pg(s, "schema", "name")?)? == self.b.vars["expected"]["schema"],
                "The schema changed since migration. Stopped before restoring."
            );
            self.verify_archive()?;
            self.inspect_dump(s)?;
            self.restore_database(s, "restored")?;
            self.ready()?;
            self.pg(s, "rename", "name")?;
            self.sheet.output = self
                .b
                .raw("Database restored. Migrated data remains in {db.kept}.")?;
            self.verify_snapshot(s, "name", "original")?;
            self.verify_health(s, &self.b.raw("{db.health}")?)?;
            return Ok(V::Null);
        }
        match string(s, "id") {
            "setup" => self.database_setup(),
            "backup" => {
                let path = PathBuf::from(self.b.raw("{db.backup}")?);
                ensure!(
                    !path.try_exists()? && !path.is_symlink(),
                    "Backup file already exists"
                );
                let before = self.snapshot_database(s, "name")?;
                self.pg(s, "dump", "name")?;
                self.inspect_dump(s)?;
                self.b.vars["archive"] = release::artifact(&path)?.into();
                self.sheet.output = self.b.raw("Backup saved · {db.backup}")?;
                Ok(before)
            }
            "rehearse" => {
                self.restore_database(s, "trial")?;
                self.pg(s, "apply", "trial")?;
                let after = self.snapshot_database(s, "trial")?;
                let before = &self.b.vars["original"];
                ensure!(
                    after["schema"] != before["schema"],
                    "The rehearsal did not change the schema"
                );
                ensure!(
                    before["rows"]
                        .as_object()
                        .context("Missing original counts")?
                        .iter()
                        .all(|(name, count)| after["rows"][name] == *count),
                    "The migration changed row counts. The original was left alone."
                );
                Ok(after)
            }
            "apply" => {
                self.verify_archive()?;
                self.verify_snapshot(s, "name", "original")?;
                self.pg(s, "apply", "name")?;
                // Even an unsuccessful follow-up health check needs an undo.
                self.undo_after_error = Some(". The migration committed. Undo is available.");
                Ok(true.into())
            }
            "check" => {
                self.verify_snapshot(s, "name", "expected")?;
                self.verify_health(s, &self.b.raw("{db.health}")?)?;
                Ok(true.into())
            }
            _ => bail!("Unknown database operation"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrations_are_local_additive_ddl() {
        for sql in [
            "-- first\nALTER TABLE app.users ADD COLUMN age integer NOT NULL DEFAULT 0;",
            "CREATE TABLE users (id bigserial PRIMARY KEY, name varchar(40), active boolean default TRUE);",
            "create unique index by_name on users (name, id);",
        ] {
            validate_sql(sql).unwrap();
        }
        for sql in [
            "",
            "-- empty",
            r"\connect another",
            "ALTER TABLE users DROP COLUMN x;",
            "create table t(id int); commit;",
            "BEGIN; CREATE TABLE x(id int);",
            "CREATE TABLE x(a int DEFAULT run());",
            "DROP DATABASE store;",
            r"CREATE TABLE t(a int); \! echo",
        ] {
            assert!(validate_sql(sql).is_err(), "{sql}");
        }
        for addr in [
            "owner:pass@host:5432/db",
            "postgres://other",
            "role@-h:42/data",
            "x@host:2/postgres",
            "a@host:0/db",
            "r@host:1/db;alter",
        ] {
            assert!(destination(addr).is_err());
        }
        assert!(destination("owner@127.0.0.1:5432/store").is_ok());
    }
    #[test]
    fn counts_and_dump_salts_must_not_hide_schema_changes() {
        let a = r#"["public.products",120]"#;
        assert!(counts("").is_err());
        assert!(counts(&format!("{a}\n{a}")).is_err());
        assert_eq!(counts(a).unwrap()["public.products"], 120);
        let schema = |key: &str, ddl: &str| {
            signature(&format!("\\restrict {key}\n{ddl}\n\\unrestrict {key}")).unwrap()
        };
        assert_eq!(schema("one", "same"), schema("two", "same"));
        assert_ne!(schema("one", "first"), schema("one", "second"));
    }
}

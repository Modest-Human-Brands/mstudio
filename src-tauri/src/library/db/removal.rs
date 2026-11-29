//! What must survive a crash during a removal: the confirmed list, what became
//! of each copy, and the files renamed just before they are deleted. The text
//! columns are the removal's own records, which the database does not read.

use rusqlite::{OptionalExtension, params};

use super::Index;

/// One copy on the saved list.
#[derive(Debug, PartialEq)]
pub struct SavedItem {
    pub id: i64,
    /// Its group, as a number in the list of jobs.
    pub job: i64,
    pub target: String,
    /// Why it was skipped. None while it has not been reached.
    pub reason: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct SavedRemoval {
    pub totals: String,
    pub jobs: Vec<(i64, String)>,
    /// Copies not finished: not reached, or skipped.
    pub items: Vec<SavedItem>,
}

/// A file that waits under another name.
#[derive(Clone, Debug, PartialEq)]
pub struct Renamed {
    pub original: String,
    pub aside: String,
    /// The drive's own ID, or empty.
    pub volume: String,
}

impl Index {
    /// Runs writes that must be on disk before anything else happens, so they
    /// survive a power cut.
    fn durably<T>(
        &mut self,
        write: impl FnOnce(&rusqlite::Transaction) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        self.conn.pragma_update(None, "synchronous", "FULL")?;
        let result = (|| {
            let transaction = self.conn.transaction()?;
            let value = write(&transaction)?;
            transaction.commit()?;
            Ok(value)
        })();
        self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        result
    }

    /// Replaces the saved list.
    pub fn save_removal(&mut self, removal: &SavedRemoval) -> rusqlite::Result<()> {
        self.durably(|db| {
            db.execute_batch("DELETE FROM removal_jobs; DELETE FROM removal_items;")?;
            db.execute(
                "INSERT OR REPLACE INTO removal_run (id, totals) VALUES (1, ?1)",
                [&removal.totals],
            )?;
            let mut job = db.prepare("INSERT INTO removal_jobs (id, job) VALUES (?1, ?2)")?;
            for (id, text) in &removal.jobs {
                job.execute(params![id, text])?;
            }
            let mut item = db.prepare(
                "INSERT INTO removal_items (id, job, target, reason) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for saved in &removal.items {
                item.execute(params![saved.id, saved.job, saved.target, saved.reason])?;
            }
            Ok(())
        })
    }

    /// Records what became of one copy: gone from the list, or skipped.
    pub fn finish_removal_item(
        &mut self,
        id: i64,
        reason: Option<&str>,
        totals: &str,
    ) -> rusqlite::Result<()> {
        let transaction = self.conn.transaction()?;
        match reason {
            None => transaction.execute("DELETE FROM removal_items WHERE id = ?1", [id])?,
            Some(reason) => transaction.execute(
                "UPDATE removal_items SET reason = ?2 WHERE id = ?1",
                params![id, reason],
            )?,
        };
        transaction.execute("UPDATE removal_run SET totals = ?1", [totals])?;
        transaction.commit()
    }

    pub fn set_removal_totals(&mut self, totals: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("UPDATE removal_run SET totals = ?1", [totals])
            .map(drop)
    }

    pub fn saved_removal(&self) -> rusqlite::Result<Option<SavedRemoval>> {
        let totals: Option<String> = self
            .conn
            .query_row("SELECT totals FROM removal_run", [], |row| row.get(0))
            .optional()?;
        let Some(totals) = totals else {
            return Ok(None);
        };
        let mut jobs = self
            .conn
            .prepare("SELECT id, job FROM removal_jobs ORDER BY id")?;
        let jobs = jobs
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut items = self
            .conn
            .prepare("SELECT id, job, target, reason FROM removal_items ORDER BY id")?;
        let items = items
            .query_map([], |row| {
                Ok(SavedItem {
                    id: row.get(0)?,
                    job: row.get(1)?,
                    target: row.get(2)?,
                    reason: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(SavedRemoval {
            totals,
            jobs,
            items,
        }))
    }

    /// Forgets the list. Renamed files stay on record until they are settled.
    pub fn clear_removal(&mut self) -> rusqlite::Result<()> {
        self.conn.execute_batch(
            "BEGIN; DELETE FROM removal_run; DELETE FROM removal_jobs;
             DELETE FROM removal_items; COMMIT;",
        )
    }

    /// Records files before they are renamed.
    pub fn note_renames(&mut self, files: &[Renamed]) -> rusqlite::Result<()> {
        self.durably(|db| {
            let mut statement = db.prepare(
                "INSERT OR REPLACE INTO removal_renamed (original, aside, volume)
                 VALUES (?1, ?2, ?3)",
            )?;
            for file in files {
                statement.execute([&file.original, &file.aside, &file.volume])?;
            }
            Ok(())
        })
    }

    /// Drops files that are deleted or have their names back.
    pub fn settle_renames(&mut self, originals: &[String]) -> rusqlite::Result<()> {
        let transaction = self.conn.transaction()?;
        {
            let mut statement =
                transaction.prepare("DELETE FROM removal_renamed WHERE original = ?1")?;
            for original in originals {
                statement.execute([original])?;
            }
        }
        transaction.commit()
    }

    pub fn renames(&self) -> rusqlite::Result<Vec<Renamed>> {
        let mut statement = self
            .conn
            .prepare("SELECT original, aside, volume FROM removal_renamed ORDER BY original")?;
        statement
            .query_map([], |row| {
                Ok(Renamed {
                    original: row.get(0)?,
                    aside: row.get(1)?,
                    volume: row.get(2)?,
                })
            })?
            .collect()
    }
}
//! Explicitly enabled local SQLite history with time-based retention.
use crate::model::Sample;
use rusqlite::{params, Connection};
use std::path::Path;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct Archive {
    conn: Connection,
    retention_ms: u64,
}
impl Archive {
    pub fn open(path: &Path, hours: u64) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS samples (
                timestamp_ms INTEGER PRIMARY KEY, payload TEXT NOT NULL
            );")?;
        Ok(Self { conn, retention_ms: hours.saturating_mul(3_600_000) })
    }
    pub fn write(&mut self, sample: &Sample) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("INSERT OR REPLACE INTO samples VALUES (?1, ?2)",
            params![sample.timestamp_ms, serde_json::to_string(sample)?])?;
        tx.execute("DELETE FROM samples WHERE timestamp_ms < ?1",
            [sample.timestamp_ms.saturating_sub(self.retention_ms)])?;
        tx.commit()?;
        Ok(())
    }
    pub fn latest(&self, limit: u32) -> Result<Vec<Sample>> {
        let mut stmt = self.conn.prepare("SELECT payload FROM samples ORDER BY timestamp_ms DESC LIMIT ?1")?;
        let rows = stmt.query_map([limit.clamp(1, 3600)], |r| r.get::<_, String>(0))?;
        let mut samples = Vec::new();
        for row in rows { samples.push(serde_json::from_str(&row?)?); }
        samples.reverse();
        Ok(samples)
    }
    pub fn count(&self) -> Result<u64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collector::Collector;
    #[test] fn archive_order_retention_and_duplicate_timestamp() {
        let mut a = Archive::open(Path::new(":memory:"), 1).unwrap();
        let mut s = Collector::new(1).sample();
        s.timestamp_ms = 1;
        a.write(&s).unwrap();
        s.timestamp_ms = 3_600_002;
        a.write(&s).unwrap();
        a.write(&s).unwrap();
        assert_eq!(a.count().unwrap(), 1);
        assert_eq!(a.latest(10).unwrap(), vec![s.clone()]);
        s.timestamp_ms += 1;
        a.write(&s).unwrap();
        assert_eq!(a.latest(1).unwrap(), vec![s]);
        assert_eq!(a.count().unwrap(), 2);
    }
}

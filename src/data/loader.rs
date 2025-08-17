use anyhow::{bail, Context, Result};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use redb::{Database, TableDefinition, ReadableTableMetadata, MultimapTableHandle, ReadableTable, TableHandle, ReadTransaction};

use crate::app::TableItem;
use crate::util::ensure_file_exists;

fn open_read_txn_with_snapshot(db_path: &PathBuf, force_snapshot: bool) -> Result<(ReadTransaction, Option<PathBuf>)> {
    // First try normal open (read transaction) unless forced snapshot
    if !force_snapshot {
        if let Ok(db) = Database::open(db_path) {
            if let Ok(txn) = db.begin_read() {
                return Ok((txn, None));
            }
        }
    }

    // Fallback: create a snapshot copy and open it
    let tmpdir = std::env::temp_dir().join("redber_snapshots");
    std::fs::create_dir_all(&tmpdir).ok();
    let fname = db_path
        .file_name()
        .unwrap_or_else(|| OsStr::new("db.redb"))
        .to_string_lossy();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let snap_name = format!("{}.snap-{}-{}.redb", fname, std::process::id(), stamp);
    let snap_path = tmpdir.join(snap_name);
    std::fs::copy(db_path, &snap_path)
        .with_context(|| format!("Failed to copy snapshot to {}", snap_path.display()))?;

    // Open snapshot and begin a read transaction
    let db = Database::open(&snap_path)
        .with_context(|| format!("Failed to open snapshot {}", snap_path.display()))?;
    let txn = db.begin_read().context("Failed to begin read transaction (snapshot)")?;
    Ok((txn, Some(snap_path)))
}

pub fn reload_tables(state: &mut crate::app::AppState) -> Result<()> {
    ensure_file_exists(&state.db_path)?;
    let (txn, snap) = open_read_txn_with_snapshot(&state.db_path, state.snapshot_force)
        .with_context(|| format!("Failed to open redb file: {}", state.db_path.display()))?;

    let mut tables = Vec::new();
    // normal tables
    for handle in txn.list_tables().context("list_tables() failed")? {
        let name = handle.name().to_string();
        let t = txn
            .open_untyped_table(handle)
            .with_context(|| format!("open_untyped_table({name})"))?;
        let len = t.len().unwrap_or(0);
        tables.push(TableItem { name, rows: len, multimap: false });
    }
    // multimap tables
    if let Ok(mm_iter) = txn.list_multimap_tables() {
        for handle in mm_iter {
            let name = handle.name().to_string();
            tables.push(TableItem { name, rows: 0, multimap: true });
        }
    }

    tables.sort_by(|a, b| a.name.cmp(&b.name));
    state.tables = tables;
    state.selected = 0.min(state.tables.len().saturating_sub(1));
    state.page = 0;
    // Update snapshot state for UI
    state.snapshot_active = snap.is_some();
    state.snapshot_path = snap;
    if state.snapshot_active {
        state.status = String::from("Viewing snapshot (source file locked). Press 'o' to choose another DB.");
    }
    Ok(())
}

pub fn read_rows_page(db_path: &PathBuf, snapshot_path: Option<&PathBuf>, force_snapshot: bool, table: &str, offset: usize, limit: usize) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    // Prefer provided snapshot path to avoid re-copying
    let txn: ReadTransaction;
    if let Some(snap) = snapshot_path {
        let db = Database::open(snap)
            .with_context(|| format!("Failed to open snapshot {}", snap.display()))?;
        txn = db.begin_read().context("Failed to begin read transaction (snapshot)")?;
    } else {
        let (t, _snap) = open_read_txn_with_snapshot(db_path, force_snapshot)
            .with_context(|| format!("Failed to open redb file: {}", db_path.display()))?;
        txn = t;
    }

    // Helper to consume an iterator with skip/limit and map
    fn take_iter<I, K, V>(mut iter: I, mut offset: usize, limit: usize, mut to_kv: impl FnMut(K, V) -> (Vec<u8>, Vec<u8>)) -> Result<Vec<(Vec<u8>, Vec<u8>)>>
    where
        I: Iterator<Item = redb::Result<(K, V)>>,
    {
        while offset > 0 {
            match iter.next() {
                None => return Ok(Vec::new()),
                Some(res) => { res.context("iter skip")?; offset -= 1; }
            }
        }
        let mut out = Vec::new();
        for _ in 0..limit {
            match iter.next() {
                None => break,
                Some(res) => {
                    let (k, v) = res.context("iter read")?;
                    out.push(to_kv(k, v));
                }
            }
        }
        Ok(out)
    }

    // Try &[u8] -> &[u8]
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], &[u8]>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_vec(), v.value().to_vec()));
    }
    // &str -> &[u8]
    if let Ok(t) = txn.open_table(TableDefinition::<&str, &[u8]>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().as_bytes().to_vec(), v.value().to_vec()));
    }
    // &[u8] -> &str
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], &str>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_vec(), v.value().as_bytes().to_vec()));
    }
    // &str -> &str
    if let Ok(t) = txn.open_table(TableDefinition::<&str, &str>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().as_bytes().to_vec(), v.value().as_bytes().to_vec()));
    }

    // ---- Numeric combinations (common cases) ----
    // u64 key/value variations
    if let Ok(t) = txn.open_table(TableDefinition::<u64, u64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_string().into_bytes()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<u64, &[u8]>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_vec()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<u64, &str>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().as_bytes().to_vec()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], u64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_vec(), v.value().to_string().into_bytes()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<&str, u64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().as_bytes().to_vec(), v.value().to_string().into_bytes()));
    }

    // i64 key/value variations
    if let Ok(t) = txn.open_table(TableDefinition::<i64, i64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_string().into_bytes()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<i64, &[u8]>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_vec()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<i64, &str>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().as_bytes().to_vec()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], i64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_vec(), v.value().to_string().into_bytes()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<&str, i64>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().as_bytes().to_vec(), v.value().to_string().into_bytes()));
    }

    // u32/i32 key/value variations (lighter coverage)
    if let Ok(t) = txn.open_table(TableDefinition::<u32, u32>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_string().into_bytes()));
    }
    if let Ok(t) = txn.open_table(TableDefinition::<i32, i32>::new(table)) {
        let iter = t.iter().context("iter() failed")?;
        return take_iter(iter, offset, limit, |k, v| (k.value().to_string().into_bytes(), v.value().to_string().into_bytes()));
    }

    bail!("Cannot open table '{}' with common typed combinations", table)
}

use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{ArgAction, Parser};
use redb::{Database, ReadTransaction, TableHandle, MultimapTableHandle, ReadableTableMetadata, TableDefinition, ReadableTable};

/// Minimal redb viewer (read-only)
#[derive(Parser, Debug)]
#[command(name = "redber", version, about = "Minimal redb viewer (read-only)")]
struct Cli {
    /// Path to redb file
    #[arg(short, long, value_name = "FILE", default_value = "/Users/Loocor/.mcpmate/cache/capability.redb")]
    path: PathBuf,

    /// Table name to open. If omitted, lists all tables with counts
    #[arg(short, long)]
    table: Option<String>,

    /// Max rows to display when showing a table
    #[arg(short = 'n', long, default_value_t = 50)]
    limit: usize,

    /// Show bytes strictly as hex (do not attempt UTF-8)
    #[arg(long, action = ArgAction::SetTrue)]
    hex: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    ensure_file_exists(&cli.path)?;
    let db = Database::open(&cli.path)
        .with_context(|| format!("Failed to open redb file: {}", cli.path.display()))?;
    let txn = db
        .begin_read()
        .context("Failed to begin read transaction")?;

    match cli.table {
        None => list_tables(&txn)?,
        Some(name) => show_table(&txn, &name, cli.limit, cli.hex)?,
    }

    Ok(())
}

fn ensure_file_exists(path: &PathBuf) -> Result<()> {
    if !path.exists() {
        bail!("File not found: {}", path.display());
    }
    let md = fs::metadata(path).with_context(|| format!("metadata: {}", path.display()))?;
    if !md.is_file() {
        bail!("Not a regular file: {}", path.display());
    }
    Ok(())
}

fn list_tables(txn: &ReadTransaction) -> Result<()> {
    println!("Tables:");
    for handle in txn.list_tables().context("list_tables() failed")? {
        let name = handle.name().to_string();
        let t = txn
            .open_untyped_table(handle)
            .with_context(|| format!("open_untyped_table({name})"))?;
        let len = t.len().unwrap_or(0);
        println!("- {} ({} rows)", name, len);
    }

    // Also list multimap tables, if any
    let mm_res = txn.list_multimap_tables();
    if let Ok(mm_iter) = mm_res {
        let mut any = false;
        for handle in mm_iter {
            if !any {
                println!("\nMultimap Tables:");
                any = true;
            }
            let name = handle.name().to_string();
            println!("- {} (multimap)", name);
        }
    } else {
        // Ignore error silently for now
    }
    Ok(())
}

fn show_table(txn: &ReadTransaction, table: &str, limit: usize, hex_only: bool) -> Result<()> {
    // Find handle by name for existence + row count
    let mut handle_opt = None;
    for handle in txn.list_tables().context("list_tables() failed")? {
        if handle.name() == table {
            handle_opt = Some(handle);
            break;
        }
    }
    let handle = handle_opt.ok_or_else(|| anyhow::anyhow!("Table not found: {table}"))?;

    // Row count from untyped
    let untyped = txn
        .open_untyped_table(handle.clone())
        .with_context(|| format!("open_untyped_table({table})"))?;
    println!("Table: {} ({} rows)", table, untyped.len().unwrap_or(0));
    println!("Showing up to {} rows\n", limit);

    // Try common typed combinations to iterate rows
    // 1) &[u8] -> &[u8]
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], &[u8]>::new(table)) {
        let mut count = 0usize;
        let mut iter = t.iter().context("iter() failed")?;
        while count < limit {
            match iter.next() {
                None => break,
                Some(res) => {
                    let (k, v) = res.context("read kv from iterator")?;
                    let kb = k.value();
                    let vb = v.value();
                    println!(
                        "[{:#06}] key: {}\n         val: {}\n",
                        count,
                        fmt_bytes(kb, hex_only),
                        fmt_bytes(vb, hex_only)
                    );
                    count += 1;
                }
            }
        }
        if count == 0 { println!("(no rows)"); }
        return Ok(());
    }

    // 2) &str -> &[u8]
    if let Ok(t) = txn.open_table(TableDefinition::<&str, &[u8]>::new(table)) {
        let mut count = 0usize;
        let mut iter = t.iter().context("iter() failed")?;
        while count < limit {
            match iter.next() {
                None => break,
                Some(res) => {
                    let (k, v) = res.context("read kv from iterator")?;
                    let kb = k.value().as_bytes();
                    let vb = v.value();
                    println!(
                        "[{:#06}] key: {}\n         val: {}\n",
                        count,
                        fmt_bytes(kb, hex_only),
                        fmt_bytes(vb, hex_only)
                    );
                    count += 1;
                }
            }
        }
        if count == 0 { println!("(no rows)"); }
        return Ok(());
    }

    // 3) &[u8] -> &str
    if let Ok(t) = txn.open_table(TableDefinition::<&[u8], &str>::new(table)) {
        let mut count = 0usize;
        let mut iter = t.iter().context("iter() failed")?;
        while count < limit {
            match iter.next() {
                None => break,
                Some(res) => {
                    let (k, v) = res.context("read kv from iterator")?;
                    let kb = k.value();
                    let vb = v.value().as_bytes();
                    println!(
                        "[{:#06}] key: {}\n         val: {}\n",
                        count,
                        fmt_bytes(kb, hex_only),
                        fmt_bytes(vb, hex_only)
                    );
                    count += 1;
                }
            }
        }
        if count == 0 { println!("(no rows)"); }
        return Ok(());
    }

    // 4) &str -> &str
    if let Ok(t) = txn.open_table(TableDefinition::<&str, &str>::new(table)) {
        let mut count = 0usize;
        let mut iter = t.iter().context("iter() failed")?;
        while count < limit {
            match iter.next() {
                None => break,
                Some(res) => {
                    let (k, v) = res.context("read kv from iterator")?;
                    let kb = k.value().as_bytes();
                    let vb = v.value().as_bytes();
                    println!(
                        "[{:#06}] key: {}\n         val: {}\n",
                        count,
                        fmt_bytes(kb, hex_only),
                        fmt_bytes(vb, hex_only)
                    );
                    count += 1;
                }
            }
        }
        if count == 0 { println!("(no rows)"); }
        return Ok(());
    }

    // Fallback: cannot iterate untyped
    println!("无法以常见类型组合打开该表进行遍历（尝试了 &[u8]/&str 组合）\n目前 redb 未类型化表不提供公开迭代 API，先仅显示行数。");
    Ok(())
}

fn fmt_bytes(bytes: &[u8], hex_only: bool) -> String {
    if bytes.is_empty() {
        return "<empty>".to_string();
    }

    if !hex_only {
        if let Ok(s) = std::str::from_utf8(bytes) {
            if is_mostly_printable(s) {
                return format!("\"{}\"", escape_control(s));
            }
        }
    }

    // fallback to hex
    let h = hex::encode(bytes);
    if bytes.len() > 64 {
        format!("0x{}.. ({} bytes)", &h[..64], bytes.len())
    } else {
        format!("0x{} ({} bytes)", h, bytes.len())
    }
}

fn is_mostly_printable(s: &str) -> bool {
    let total = s.chars().count().max(1);
    let printable = s
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .count();
    printable * 100 / total >= 90
}

fn escape_control(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '\\' => Some("\\\\".to_string()),
            '"' => Some("\\\"".to_string()),
            '\n' => Some("\\n".to_string()),
            '\r' => Some("\\r".to_string()),
            '\t' => Some("\\t".to_string()),
            c if c.is_control() => Some(format!("\\u{{{:x}}}", c as u32)),
            c => Some(c.to_string()),
        })
        .collect()
}

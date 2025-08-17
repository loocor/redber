use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{ArgAction, Parser};
use redb::{Database, ReadTransaction, TableHandle, MultimapTableHandle, ReadableTableMetadata, TableDefinition, ReadableTable};
use std::io;
use std::time::Duration;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::execute;
// ratatui types are used via fully-qualified paths in run_tui()
mod util;
use util::fmt_bytes;
use util::ensure_file_exists;
mod app;
use app::{AppState, InputMode, Overlay, Focus, ViewerState};
mod data;
use data::reload_tables;
mod ui;
use ui::{draw_ui, handle_picker_input, init_file_picker};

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

    /// Run in CLI mode (non-TUI). By default the app launches the TUI.
    #[arg(long, action = ArgAction::SetTrue)]
    cli: bool,

    /// Force snapshot mode (copy DB to temp before reading)
    #[arg(long, action = ArgAction::SetTrue)]
    snapshot: bool,
}

// File picker and TUI drawing moved to ui/ module

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Default to TUI unless --cli is provided
    if !cli.cli {
        return run_tui(&cli);
    }

    ensure_file_exists(&cli.path)?;
    // Try normal open; if --snapshot or open fails, copy to temp and open snapshot
    let txn: ReadTransaction = if !cli.snapshot {
        match Database::open(&cli.path) {
            Ok(db) => db.begin_read().context("Failed to begin read transaction")?,
            Err(_) => {
                let tmpdir = std::env::temp_dir().join("redber_snapshots");
                std::fs::create_dir_all(&tmpdir).ok();
                let fname = cli.path.file_name().unwrap_or_default().to_string_lossy();
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let snap_path = tmpdir.join(format!("{}.snap-{}-{}.redb", fname, std::process::id(), stamp));
                std::fs::copy(&cli.path, &snap_path).with_context(|| format!("Failed to copy snapshot to {}", snap_path.display()))?;
                let db = Database::open(&snap_path).with_context(|| format!("Failed to open snapshot {}", snap_path.display()))?;
                db.begin_read().context("Failed to begin read transaction (snapshot)")?
            }
        }
    } else {
        let tmpdir = std::env::temp_dir().join("redber_snapshots");
        std::fs::create_dir_all(&tmpdir).ok();
        let fname = cli.path.file_name().unwrap_or_default().to_string_lossy();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let snap_path = tmpdir.join(format!("{}.snap-{}-{}.redb", fname, std::process::id(), stamp));
        std::fs::copy(&cli.path, &snap_path).with_context(|| format!("Failed to copy snapshot to {}", snap_path.display()))?;
        let db = Database::open(&snap_path).with_context(|| format!("Failed to open snapshot {}", snap_path.display()))?;
        db.begin_read().context("Failed to begin read transaction (snapshot)")?
    };

    match cli.table {
        None => list_tables(&txn)?,
        Some(name) => show_table(&txn, &name, cli.limit, cli.hex)?,
    }

    Ok(())
}

// ensure_file_exists moved to util.rs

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

// fmt_bytes and helpers moved to util.rs

// ===== TUI (inline minimal) =====

fn run_tui(cli: &Cli) -> Result<()> {
    // Terminal setup
    enable_raw_mode().context("enable_raw_mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).context("enter alt screen")?;
    let backend = ratatui::backend::CrosstermBackend::new(stdout);
    let mut terminal = ratatui::Terminal::new(backend).context("terminal new")?;

    // Initial state (path from CLI, can be changed by pressing 'o')
    let mut state = AppState {
        db_path: cli.path.clone(),
        tables: Vec::new(),
        selected: 0,
        page: 0,
        page_size: cli.limit.max(1),
        hex_only: cli.hex,
        status: String::from("Press 'o' to open DB path, arrows to navigate, PgUp/PgDn to page, 'h' hex, 'q' quit"),
        input_mode: InputMode::Normal,
        input_buffer: String::new(),
        left_width_pct: 30,
        overlay: Overlay::None,
        picker: None,
        snapshot_active: false,
        snapshot_path: None,
        snapshot_force: cli.snapshot,
        focus: Focus::Tables,
        row_selected: 0,
        current_rows: Vec::new(),
        viewer: None,
    };

    // Try load tables from initial path (ignore error, allow user to press 'o')
    if let Err(e) = reload_tables(&mut state) {
        state.status = format!("Open failed: {}. Press 'o' to choose a file.", e);
    }

    // Main loop
    let res = loop {
        terminal.draw(|f| draw_ui(f, &mut state)).ok();

        // Event handling
        if event::poll(Duration::from_millis(200)).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(key)) => {
                    if state.overlay != Overlay::None {
                        match state.overlay {
                            Overlay::FilePicker => {
                                if let Err(e) = handle_picker_input(&mut state, key) { state.status = e.to_string(); }
                            }
                            Overlay::Viewer => {
                                if let Err(e) = ui::handle_viewer_input(&mut state, key) { state.status = e.to_string(); }
                            }
                            Overlay::None => {}
                        }
                    } else if state.input_mode == InputMode::EditingPath {
                        if let Err(e) = handle_path_input(&mut state, key) { state.status = e.to_string(); }
                    } else {
                        match handle_normal_input(&mut state, key) {
                            Ok(quit) if quit => break Ok(()),
                            Ok(_) => {},
                            Err(e) => state.status = e.to_string(),
                        }
                    }
                }
                _ => {}
            }
        }
    };

    // Restore terminal
    disable_raw_mode().ok();
    let mut stdout = io::stdout();
    execute!(stdout, LeaveAlternateScreen).ok();
    res
}

fn handle_normal_input(state: &mut AppState, key: crossterm::event::KeyEvent) -> Result<bool> {
    match key.code {
        KeyCode::Char('q') => return Ok(true),
        KeyCode::Char('h') => {
            state.hex_only = !state.hex_only;
        }
        KeyCode::Char('o') => {
            // Open file picker overlay
            init_file_picker(state)?;
            state.overlay = Overlay::FilePicker;
            state.status = String::from("File Picker: ↑/↓, Enter open, Backspace up, '.' toggle hidden, Esc cancel");
        }
        KeyCode::Tab => {
            state.focus = match state.focus { Focus::Tables => Focus::Rows, Focus::Rows => Focus::Tables };
        }
        KeyCode::Up => {
            match state.focus {
                Focus::Tables => { if state.selected > 0 { state.selected -= 1; state.page = 0; state.row_selected = 0; } }
                Focus::Rows => {
                    if state.row_selected > 0 { state.row_selected -= 1; }
                }
            }
        }
        KeyCode::Down => {
            match state.focus {
                Focus::Tables => { if state.selected + 1 < state.tables.len() { state.selected += 1; state.page = 0; state.row_selected = 0; } }
                Focus::Rows => {
                    if let Some(t) = state.tables.get(state.selected) {
                        let total = t.rows as usize;
                        if total > 0 {
                            let start = state.page * state.page_size;
                            let remaining = total.saturating_sub(start);
                            let page_count = remaining.min(state.page_size);
                            if state.row_selected + 1 < page_count { state.row_selected += 1; }
                        }
                    }
                }
            }
        }
        KeyCode::PageUp => {
            if state.page > 0 { state.page -= 1; state.row_selected = 0; }
        }
        KeyCode::PageDown => {
            state.page = state.page.saturating_add(1);
            if let Some(t) = state.tables.get(state.selected) {
                let total = t.rows as usize;
                if total > 0 {
                    let last = (total + state.page_size - 1) / state.page_size - 1;
                    if state.page > last { state.page = last; }
                }
            }
            state.row_selected = 0;
        }
        KeyCode::Left => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if state.left_width_pct > 15 { state.left_width_pct -= 5; }
            } else {
                // switch focus
                state.focus = Focus::Tables;
            }
        }
        KeyCode::Right => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if state.left_width_pct < 85 { state.left_width_pct += 5; }
            } else {
                // switch focus
                state.focus = Focus::Rows;
            }
        }
        KeyCode::Enter => {
            if state.focus == Focus::Rows {
                // Load current page rows and open viewer for the selected row
                if let Some(t) = state.tables.get(state.selected) {
                    let res = data::read_rows_page(&state.db_path, state.snapshot_path.as_ref(), state.snapshot_force, &t.name, state.page * state.page_size, state.page_size);
                    match res {
                        Ok(rows) => {
                            let total_on_page = rows.len();
                            if total_on_page == 0 { return Ok(false); }
                            let idx = state.row_selected.min(total_on_page.saturating_sub(1));
                            let (kb, vb) = &rows[idx];
                            let content = format!("Key:\n{}\n\nValue:\n{}", fmt_bytes(kb, state.hex_only), fmt_bytes(vb, state.hex_only));
                            state.viewer = Some(ViewerState { title: format!("{} [{}]", t.name, state.page * state.page_size + idx), content, scroll: 0 });
                            state.overlay = Overlay::Viewer;
                        }
                        Err(e) => { state.status = e.to_string(); }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(false)
}

fn handle_path_input(state: &mut AppState, key: crossterm::event::KeyEvent) -> Result<()> {
    match key.code {
        KeyCode::Esc => {
            state.input_mode = InputMode::Normal;
            state.status = String::from("Canceled. Press 'o' to open another DB.");
        }
        KeyCode::Enter => {
            let new_path = PathBuf::from(state.input_buffer.trim());
            state.db_path = new_path;
            match reload_tables(state) {
                Ok(_) => {
                    state.input_mode = InputMode::Normal;
                    state.status = format!("Opened {}", state.db_path.display());
                }
                Err(e) => {
                    state.status = format!("Open failed: {}", e);
                }
            }
        }
        KeyCode::Backspace => {
            state.input_buffer.pop();
        }
        KeyCode::Char(c) => {
            if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT {
                state.input_buffer.push(c);
            }
        }
        _ => {}
    }
    Ok(())
}


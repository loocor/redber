use anyhow::{Context, Result};
use crossterm::event::KeyCode;
use ratatui::prelude::*;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Table as TuiTable, Row as TuiRow, Cell, Clear, Wrap};
use std::fs;
use std::path::{Path, PathBuf};

use crate::app::{AppState, Overlay, FilePickerState, DirEntryInfo, InputMode, Focus};
use crate::data::{reload_tables, read_rows_page};
use crate::util::fmt_bytes;

// ===== File Picker Overlay =====
pub fn init_file_picker(state: &mut AppState) -> Result<()> {
    let start_dir = if state.db_path.is_dir() {
        state.db_path.clone()
    } else if state.db_path.exists() {
        state.db_path.parent().unwrap_or(Path::new("/")).to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    };
    let mut picker = FilePickerState {
        cwd: start_dir,
        entries: Vec::new(),
        selected: 0,
        show_hidden: false,
    };
    refresh_picker_entries(&mut picker)?;
    state.picker = Some(picker);
    Ok(())
}

// ===== Viewer Overlay =====
pub fn handle_viewer_input(state: &mut AppState, key: crossterm::event::KeyEvent) -> Result<()> {
    match key.code {
        KeyCode::Esc | KeyCode::Enter => { state.overlay = Overlay::None; state.viewer = None; }
        KeyCode::Up => {
            if let Some(v) = state.viewer.as_mut() { v.scroll = v.scroll.saturating_sub(1); }
        }
        KeyCode::Down => {
            if let Some(v) = state.viewer.as_mut() { v.scroll = v.scroll.saturating_add(1); }
        }
        KeyCode::PageUp => {
            if let Some(v) = state.viewer.as_mut() { v.scroll = v.scroll.saturating_sub(8); }
        }
        KeyCode::PageDown => {
            if let Some(v) = state.viewer.as_mut() { v.scroll = v.scroll.saturating_add(8); }
        }
        _ => {}
    }
    Ok(())
}

fn draw_viewer_popup(f: &mut ratatui::Frame, size: Rect, state: &mut AppState) {
    let area = centered_rect(80, 80, size);
    f.render_widget(Clear, area);
    let (title, content, scroll) = match state.viewer.as_ref() {
        Some(v) => (v.title.clone(), v.content.clone(), v.scroll),
        None => (String::from("Viewer"), String::from("(no content)"), 0),
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta))
        .style(Style::default().bg(Color::Black));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    let p = Paragraph::new(content)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    f.render_widget(p, inner);
}

fn refresh_picker_entries(picker: &mut FilePickerState) -> Result<()> {
    let mut entries: Vec<DirEntryInfo> = vec![DirEntryInfo { name: "..".into(), is_dir: true }];
    for e in fs::read_dir(&picker.cwd).with_context(|| format!("read_dir {}", picker.cwd.display()))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        let is_hidden = name.starts_with('.') && name != "." && name != "..";
        if is_hidden && !picker.show_hidden { continue; }
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        entries.push(DirEntryInfo { name, is_dir });
    }
    // Sort: dirs first, then files, by name
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    // keep ".." at top
    if let Some(pos) = entries.iter().position(|e| e.name == "..") {
        let top = entries.remove(pos);
        entries.insert(0, top);
    }
    picker.entries = entries;
    picker.selected = picker.selected.min(picker.entries.len().saturating_sub(1));
    Ok(())
}

pub fn handle_picker_input(state: &mut AppState, key: crossterm::event::KeyEvent) -> Result<()> {
    let picker = match state.picker.as_mut() { Some(p) => p, None => return Ok(()) };
    match key.code {
        KeyCode::Esc => { state.overlay = Overlay::None; state.picker = None; }
        KeyCode::Up => { if picker.selected > 0 { picker.selected -= 1; } }
        KeyCode::Down => { if picker.selected + 1 < picker.entries.len() { picker.selected += 1; } }
        KeyCode::PageUp => {
            picker.selected = picker.selected.saturating_sub(10);
        }
        KeyCode::PageDown => {
            picker.selected = (picker.selected + 10).min(picker.entries.len().saturating_sub(1));
        }
        KeyCode::Char('.') => {
            picker.show_hidden = !picker.show_hidden;
            refresh_picker_entries(picker)?;
        }
        KeyCode::Backspace => {
            if let Some(parent) = picker.cwd.parent() { picker.cwd = parent.to_path_buf(); refresh_picker_entries(picker)?; }
        }
        KeyCode::Enter => {
            if let Some(ent) = picker.entries.get(picker.selected).cloned() {
                if ent.name == ".." {
                    if let Some(parent) = picker.cwd.parent() { picker.cwd = parent.to_path_buf(); refresh_picker_entries(picker)?; }
                } else {
                    let path = picker.cwd.join(&ent.name);
                    if ent.is_dir {
                        picker.cwd = path;
                        refresh_picker_entries(picker)?;
                    } else {
                        // only accept .redb files
                        if path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("redb")).unwrap_or(false) {
                            state.db_path = path;
                            reload_tables(state)?;
                            state.overlay = Overlay::None;
                            state.picker = None;
                            state.status = format!("Opened {}", state.db_path.display());
                        } else {
                            state.status = String::from("Please select a .redb file");
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn draw_ui(f: &mut ratatui::Frame, state: &mut AppState) {
    let size = f.size();
    let chunks_v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)].as_ref())
        .split(size);

    let chunks_h = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(state.left_width_pct),
            Constraint::Percentage(100 - state.left_width_pct),
        ].as_ref())
        .split(chunks_v[0]);

    // Left: tables
    let items: Vec<ListItem> = state
        .tables
        .iter()
        .map(|t| {
            let tag = if t.multimap { " (mm)" } else { "" };
            ListItem::new(format!("{}{} ({} rows)", t.name, tag, t.rows))
        })
        .collect();
    let list_block = Block::default()
        .title("Tables")
        .borders(Borders::ALL)
        .border_style(if state.focus == Focus::Tables { Style::default().fg(Color::Cyan) } else { Style::default() });
    let list = List::new(items)
        .block(list_block)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut list_state = tui_list_state(state);
    f.render_stateful_widget(list, chunks_h[0], &mut list_state);

    // Right: rows
    let rows_area = chunks_h[1];
    draw_rows_panel(f, rows_area, state);

    // Bottom: status or input
    let bottom = if state.input_mode == InputMode::EditingPath {
        format!("Open path: {}", state.input_buffer)
    } else {
        let tbl = state.tables.get(state.selected);
        let info = tbl.map(|t| format!("{} ({} rows)", t.name, t.rows)).unwrap_or_default();
        let snap_tag = if state.snapshot_active { if state.snapshot_force { " | [SNAPSHOT:FORCED]" } else { " | [SNAPSHOT]" } } else { "" };
        format!(
            "Path: {}{} | {} | Page: {} | PageSize: {} | Hex: {} | Focus: {} | Keys: Tab/←→ switch, Enter view, PgUp/PgDn page",
            state.db_path.display(),
            snap_tag,
            info,
            state.page + 1,
            state.page_size,
            if state.hex_only { "ON" } else { "OFF" },
            match state.focus { Focus::Tables => "Tables", Focus::Rows => "Rows" }
        )
    };
    let p = Paragraph::new(bottom).block(Block::default().borders(Borders::TOP));
    f.render_widget(p, chunks_v[1]);

    // Overlay drawers
    match state.overlay {
        Overlay::FilePicker => draw_file_picker(f, size, state),
        Overlay::Viewer => draw_viewer_popup(f, size, state),
        Overlay::None => {}
    }
}

fn tui_list_state(state: &AppState) -> ratatui::widgets::ListState {
    let mut s = ratatui::widgets::ListState::default();
    if !state.tables.is_empty() {
        s.select(Some(state.selected));
    }
    s
}

fn draw_rows_panel(f: &mut ratatui::Frame, area: Rect, state: &mut AppState) {
    let block = Block::default()
        .title("Rows")
        .borders(Borders::ALL)
        .border_style(if state.focus == Focus::Rows { Style::default().fg(Color::Cyan) } else { Style::default() });
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut cells_rows: Vec<TuiRow> = Vec::new();
    if let Some(t) = state.tables.get(state.selected) {
        if t.multimap {
            let msg = vec![TuiRow::new(vec![Cell::from("(multimap not yet supported)"), Cell::from("")])];
            cells_rows = msg;
            state.current_rows.clear();
        } else if t.rows == 0 {
            cells_rows = vec![TuiRow::new(vec![Cell::from("(no rows)"), Cell::from("")])];
            state.current_rows.clear();
        } else {
            match read_rows_page(
                &state.db_path,
                state.snapshot_path.as_ref(),
                state.snapshot_force,
                &t.name,
                state.page * state.page_size,
                state.page_size,
            ) {
                Ok(data) => {
                    state.current_rows = data.clone();
                    for (kb, vb) in data.into_iter() {
                        let key_s = fmt_bytes(&kb, state.hex_only);
                        let val_s = fmt_bytes(&vb, state.hex_only);
                        cells_rows.push(TuiRow::new(vec![Cell::from(key_s), Cell::from(val_s)]));
                    }
                }
                Err(e) => {
                    cells_rows = vec![TuiRow::new(vec![Cell::from(format!("Error: {}", e)), Cell::from("")])];
                    state.current_rows.clear();
                }
            }
        }
    } else {
        cells_rows = vec![TuiRow::new(vec![Cell::from("(no table)"), Cell::from("")])];
        state.current_rows.clear();
    }

    let table = TuiTable::new(
        cells_rows,
        [Constraint::Percentage(40), Constraint::Percentage(60)],
    )
    .column_spacing(1)
    .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut tstate = ratatui::widgets::TableState::default();
    if !state.current_rows.is_empty() { tstate.select(Some(state.row_selected.min(state.current_rows.len().saturating_sub(1)))); }
    f.render_stateful_widget(table, inner, &mut tstate);
}

fn draw_file_picker(f: &mut ratatui::Frame, size: Rect, state: &AppState) {
    let area = centered_rect(70, 70, size);
    // Clear popup area first to avoid underlying UI bleeding through
    f.render_widget(Clear, area);
    let block = Block::default()
        .title("Open redb file")
        .borders(Borders::ALL)
        .style(Style::default().bg(Color::Black));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);

    let Some(picker) = state.picker.as_ref() else { return };
    let items: Vec<ListItem> = picker.entries.iter().map(|e| {
        let mut name = e.name.clone();
        if e.is_dir && name != ".." { name.push('/'); }
        ListItem::new(name)
    }).collect();
    let list = List::new(items)
        .block(Block::default())
        .style(Style::default().bg(Color::Black))
        .highlight_style(Style::default().bg(Color::Blue).fg(Color::White));
    let mut st = ratatui::widgets::ListState::default();
    if !picker.entries.is_empty() { st.select(Some(picker.selected)); }
    f.render_stateful_widget(list, inner, &mut st);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ].as_ref())
        .split(r);
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ].as_ref())
        .split(popup_layout[1]);
    horizontal[1]
}

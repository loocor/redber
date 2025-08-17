use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct TableItem {
    pub name: String,
    pub rows: u64,
    pub multimap: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    EditingPath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Tables,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    FilePicker,
    Viewer,
}

#[derive(Clone, Debug)]
pub struct DirEntryInfo {
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug)]
pub struct FilePickerState {
    pub cwd: PathBuf,
    pub entries: Vec<DirEntryInfo>,
    pub selected: usize,
    pub show_hidden: bool,
}

#[derive(Debug)]
pub struct AppState {
    pub db_path: PathBuf,
    pub tables: Vec<TableItem>,
    pub selected: usize,
    pub page: usize,
    pub page_size: usize,
    pub hex_only: bool,
    pub status: String,
    pub input_mode: InputMode,
    pub input_buffer: String,
    pub left_width_pct: u16,
    pub overlay: Overlay,
    pub picker: Option<FilePickerState>,
    // Snapshot viewing state
    pub snapshot_active: bool,
    pub snapshot_path: Option<PathBuf>,
    pub snapshot_force: bool,
    // UI focus & rows state
    pub focus: Focus,
    pub row_selected: usize,
    pub current_rows: Vec<(Vec<u8>, Vec<u8>)>,
    // Viewer overlay state
    pub viewer: Option<ViewerState>,
}

#[derive(Debug, Clone)]
pub struct ViewerState {
    pub title: String,
    pub content: String,
    pub scroll: u16,
}

# ReDBer — A developer-focused TUI redb viewer

ReDBer is a fast, read-oriented terminal user interface (TUI) viewer for the redb embedded key-value store. It aims to give developers a productive browsing experience over redb databases without requiring a GUI.

> Status: active development. TUI is the default entry. CLI mode remains available with a flag.

## Vision
- Provide a robust, cross-platform TUI for developers to inspect redb files.
- Focus on high-signal browsing: table discovery, schema intuition, and quick value inspection.
- Keep operations safe by default (read-first). Allow targeted data reset (clear) operations on demand, but no general-purpose editing.

## Current Features
- Default TUI startup; opt-in CLI via `--cli`.
- File picker overlay for choosing a redb file.
- Tables list with row counts; multimap tables are labeled `(mm)`.
- Rows panel with pagination.
- Smart bytes display: UTF-8 when printable, otherwise hex summary.
- Toggle hex-only display.
- Adjustable left pane width (keyboard).

## Roadmap (Phased)

### Phase 1 — Solid TUI foundation (done/ongoing)
- TUI by default; CLI fallback with `--cli`.
- File picker UX (navigate, show hidden files, open, cancel).
- Tables list + rows panel with pagination.
- Bytes formatting (printable text vs hex fallback).
- Data loading moduleization (`data/`), UI separation (`ui/`), app state in `app.rs`.
- Extend typed table coverage (common numeric + bytes/string combos).

### Phase 2 — Deepen data inspection (in progress)
- Multimap expanded view: keys list + values panel, focus switching via Tab.
- Wrapping/truncation strategies and configurable row height.
- Adjustable pane and column widths.
- Untyped fallback reading for unknown schemas to avoid type-guess failures.

### Phase 3 — Targeted data reset (planned)
- Safe, opt-in reset (clear) actions:
  - Clear a single table.
  - Clear all values for a selected multimap key, or clear an entire multimap table.
  - Optionally: clear all user tables (bulk), with strong confirmation.
- Strong safety:
  - Disabled by default in TUI; require explicit enable (e.g. startup flag `--allow-reset`) and in-app confirmation dialog.
  - Dry-run previews (counts) before executing reset.
- No general edit capability (no arbitrary insert/update/delete). Only scoped resets as above.

## Usage

### Run
- TUI (default):
  ```bash
  cargo run
  ```
- CLI mode (non-TUI):
  ```bash
  cargo run -- --cli
  ```

### Common CLI options
- `--path <FILE>`: redb file path
- `--table <NAME>`: table to show in CLI mode
- `-n, --limit <N>`: max rows in CLI print (default 50)
- `--hex`: force hex-only display

## Keybindings (TUI)
- `q`: Quit
- `o`: Open file picker
- `Esc`: Close overlay / cancel picker
- `↑/↓/PgUp/PgDn`: Navigate lists/pagination
- `Backspace`: Go to parent directory (picker)
- `.`: Toggle hidden files (picker)
- `Enter`: Open selected file (picker)
- `h`: Toggle hex-only display
- `Ctrl+←/Ctrl+→`: Adjust left pane width
- (Planned) `Tab`: Switch focus between panels (e.g. multimap keys/values)
- (Planned, guarded by `--allow-reset`) reset-related shortcuts with confirmation

## Architecture Overview
- `src/main.rs`: CLI/TUI entry, args, bootstrapping.
- `src/app.rs`: `AppState`, input modes, overlays, shared state.
- `src/data/loader.rs`: database + table discovery, typed rows loading; planned untyped fallback.
- `src/ui/mod.rs`: draw loop, file picker, event handling (to be split into `tables.rs`, `rows.rs`, `status.rs`, `file_picker.rs`).
- `src/util.rs`: helpers (file checks, bytes formatting, etc.).

## Known Limitations
- Some tables may not render if their key/value schema is outside current typed combinations. Phase 2 will introduce an untyped fallback to display raw bytes for any schema.
- Multimap tables currently render as a single entry count; expanded view is planned.
- No general edit capability by design.

## Data Reset Policy (Scope & Safety)
- Goal: allow targeted, on-demand resets to aid development workflows.
- Scope (planned): clear table, clear multimap (per key or full), optional bulk clear.
- Safety:
  - Feature gated behind `--allow-reset` at startup.
  - Always require explicit, in-app confirmation with clear row counts.
  - No arbitrary edits beyond the above reset actions.

## Contributing
- PRs welcome. Please keep changes modular and avoid feature creep.
- If adding new table type coverage, prefer generic/untyped fallbacks over exploding typed combinations.

## License
MIT

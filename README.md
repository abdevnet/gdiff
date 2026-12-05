# gdiff

Native git diff viewer. Side-by-side or inline, stage/unstage/discard, commit & push from the UI, syntax highlighting, 326 bundled themes.

No browser. No Electron. One binary.

![gdiff screenshot](gdiff.jpg)

## Quick start

```bash
cargo run --release -- /path/to/repo
# or after install:
gdiff                          # current directory
gdiff /path/to/repo            # any worktree; resolves to the git root
gdiff --repo=/path/to/repo     # same, for launchers that swallow a bare path
```

Requires `git` on `PATH`.

## Features

- Native window (egui), not a Chrome `--app` wrapper
- Side-by-side (draggable split divider, double-click to reset) or inline diff with syntax highlighting and overview ruler
- Stage / unstage / discard from the file list (supports `Cmd`/`Ctrl`-click and `Shift`-click multi-select)
- Commit & push from the sidebar (`Cmd`/`Ctrl+Enter` to commit, ahead/behind counts, prompts to stage all when nothing is staged)
- File explorer sidebar
- Auto-refresh — watches the worktree and `.git`
- Keyboard: arrows to browse files, `[`/`]` or `F7`/`Shift+F7` to jump between hunks, `Z` open in editor, `R` refresh
- Type or drag-drop a folder to switch repo
- Searchable theme picker — Ghostty Purple, GitHub Dark, plus 326 JetBrains/rainglow schemes
- Configurable editor for `Z` (Zed on macOS, Notepad on Windows, `xdg-open` on Linux)
- Worktree-friendly

## Install

```bash
cargo install --path .
```

### Prebuilt targets

| OS | Arch | Target triple |
|----|------|----------------|
| macOS | arm64 | `aarch64-apple-darwin` |
| Windows | amd64 | `x86_64-pc-windows-msvc` |

```bash
# macOS Apple Silicon
cargo build --release --target aarch64-apple-darwin

# Windows x64 (on Windows, or via the GitHub Actions workflow)
cargo build --release --target x86_64-pc-windows-msvc
```

CI (`.github/workflows/build.yml`) builds both and uploads the binaries as artifacts. Linking `x86_64-pc-windows-msvc` from macOS is not supported; use the Windows job.

### macOS app bundle

```bash
scripts/bundle-macos.sh             # target/release/gdiff.app
scripts/bundle-macos.sh --install   # also copies it to ~/Applications
open -na gdiff --args /path/to/repo   # by name once installed; otherwise pass the .app path
```

Finder and `open` start the app in `/` with no arguments, so it reopens the last repo. A folder passed as a document (`open -a gdiff /path`, or dropped on the Dock icon) is ignored; use `--args` or drop the folder on the window.

[terminal-app](https://github.com/frkcn/terminal-app) also sends a bare path as a document, so pass the flag: `terminal-app open gdiff -- --repo=/path/to/repo`.

## Configuration

User settings live in `~/.gdiff-viewer.json` — same file as the old JS app.

```json
{
  "theme": "absent",
  "editorCommand": "code {file}",
  "sideBySide": true,
  "splitRatio": 0.5
}
```

| Key | Default | Notes |
|-----|---------|-------|
| `theme` | `default` | Built-ins: `default`, `github-dark`. JetBrains ids are the XML filename (e.g. `absent`). |
| `editorCommand` | platform default below | `{file}` is replaced with the absolute path. |
| `sideBySide` | `true` | Last side-by-side / inline choice. |
| `splitRatio` | `0.5` | Side-by-side pane split ratio (clamped to `0.2`–`0.8`). |
| `lastRepo` | none | Written by the app. Opened when no path is given and the current directory is not in a repo. |

Default `editorCommand`:

| Platform | Command |
|----------|---------|
| macOS | `open -a Zed {file}` |
| Windows | `notepad.exe {file}` |
| Linux | `xdg-open {file}` |

## Architecture

| Path | Purpose |
|------|---------|
| `src/main.rs` | CLI + native window |
| `src/app.rs` | UI, keyboard, worker jobs |
| `src/git.rs` | `git` porcelain: status, diff, stage, unstage, discard, commit, push, tree |
| `src/diff_view.rs` | Virtualized side-by-side / inline view, overview ruler, hunk navigation |
| `src/highlight.rs` | syntect token coloring |
| `src/theme.rs` | Built-in + bundled rainglow chrome |
| `src/watcher.rs` | `notify` + debounce |
| `src/config.rs` | `~/.gdiff-viewer.json` |
| `themes.json` | 326 pre-extracted JetBrains color schemes |

Git is invoked as argv (not a shell string). Errors from `git show` still come back empty so new/deleted files work.

## License

MIT for the app. Bundled JetBrains color schemes are MIT — see `THEMES_LICENSE`.

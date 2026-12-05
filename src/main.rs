mod app;
mod config;
mod diff_view;
mod git;
mod highlight;
mod theme;
mod watcher;

use app::GdiffApp;
use eframe::egui::{IconData, Vec2, ViewportBuilder};
use std::env;
use std::path::PathBuf;
use std::process;

fn main() -> eframe::Result {
    let repo = match startup_repo(repo_arg(env::args().skip(1))) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Error: {e}");
            process::exit(1);
        }
    };
    config::set_last_repo(&repo);

    let name = repo
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo.display().to_string());

    let icon = load_icon();
    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(Vec2::new(1400.0, 900.0))
            .with_min_inner_size(Vec2::new(800.0, 500.0))
            .with_title(format!("Git Diff Viewer — {name}"))
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "gdiff",
        native_options,
        Box::new(move |cc| Ok(Box::new(GdiffApp::new(cc, repo)))),
    )
}

// `--repo=PATH` exists because launchers such as `open` and terminal-app turn a bare
// path into an open-document event, which never reaches argv.
fn repo_arg(mut args: impl Iterator<Item = String>) -> Option<PathBuf> {
    let first = args.next()?;
    if let Some(path) = first.strip_prefix("--repo=") {
        return Some(PathBuf::from(path));
    }
    if first == "--repo" {
        return args.next().map(PathBuf::from);
    }
    Some(PathBuf::from(first))
}

fn startup_repo(arg: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = arg {
        return git::resolve_repo(&path);
    }
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    git::resolve_repo(&cwd).or_else(|err| {
        // Finder and `open` start the app bundle in `/` with no arguments.
        match config::load().last_repo {
            Some(last) => git::resolve_repo(&last),
            None => Err(err),
        }
    })
}

fn load_icon() -> IconData {
    let bytes = include_bytes!("../favicon.png");
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let img = img.into_rgba8();
            let (width, height) = img.dimensions();
            IconData {
                rgba: img.into_raw(),
                width,
                height,
            }
        }
        Err(_) => IconData::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<PathBuf> {
        repo_arg(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn repo_arg_accepts_path_and_flag_forms() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["/a/b"]), Some(PathBuf::from("/a/b")));
        assert_eq!(parse(&["--repo=/a/b"]), Some(PathBuf::from("/a/b")));
        assert_eq!(parse(&["--repo", "/a/b"]), Some(PathBuf::from("/a/b")));
        assert_eq!(parse(&["--repo"]), None);
    }
}

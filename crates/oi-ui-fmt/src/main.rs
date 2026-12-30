//! `oi-fmt` formats every Rust file in a folder, `ui!` included. See `HELP`.
use oi_ui_fmt::{Config, Formatted, format};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Mutex,
    thread,
};

const HELP: &str = "\
Formats Rust, and the markup in `ui!` as Prettier does JSX.

    oi-fmt             every file in this folder
    oi-fmt PATH..      these files and folders
    oi-fmt --check     changes nothing, and fails if there's something to change
    oi-fmt --stdin     from an editor: takes a file in and gives it back formatted

It goes by `rustfmt.toml`, and needs rustfmt: `rustup component add rustfmt`.";

fn main() -> ExitCode {
    let (options, paths): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with('-'));
    let mut check = false;
    for option in &options {
        match option.as_str() {
            "--check" => check = true,
            "--stdin" => return from_stdin(),
            "--help" | "-h" => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            // Editors add what rustfmt would want to know.
            _ => {
                eprintln!("there's no `{option}`\n\n{HELP}");
                return ExitCode::FAILURE;
            }
        }
    }
    let mut files = Vec::new();
    let paths = if paths.is_empty() { vec![".".into()] } else { paths };
    for path in &paths {
        if let Err(e) = collect(Path::new(path), &mut files) {
            eprintln!("{path}: {e}");
            return ExitCode::FAILURE;
        }
    }
    files.sort();
    if format_all(files, check) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn from_stdin() -> ExitCode {
    let mut source = String::new();
    let done = io::stdin()
        .read_to_string(&mut source)
        .and_then(|_| format(&source, Path::new(".")));
    match done {
        Ok(Formatted { text, left }) => {
            print!("{text}");
            left.iter().for_each(|(line, why)| eprintln!("line {line}: {why}"));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Every Rust file in a folder, but for what's built or hidden, and where `rustfmt.toml` says not to.
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    if path.is_file() {
        out.push(path.into());
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                collect(&path, out)?
            }
        } else if name.ends_with(".rs") {
            out.push(path)
        }
    }
    Ok(())
}

/// Says what it did, and whether all is well.
fn format_all(files: Vec<PathBuf>, check: bool) -> bool {
    let (files, well) = (Mutex::new(files.into_iter()), Mutex::new(true));
    let work = || {
        loop {
            let Some(file) = files.lock().expect("no thread stops while it has this").next() else {
                return;
            };
            let fine = format_file(&file, check).unwrap_or_else(|e| {
                eprintln!("{}: {e}", file.display());
                false
            });
            *well.lock().expect("no thread stops while it has this") &= fine
        }
    };
    thread::scope(|s| {
        for _ in 0..thread::available_parallelism().map_or(1, |n| n.get()) {
            s.spawn(work);
        }
    });
    well.into_inner().expect("no thread stops while it has this")
}
fn format_file(file: &Path, check: bool) -> io::Result<bool> {
    let folder = file
        .parent()
        .filter(|f| !f.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if Config::near(folder).off {
        return Ok(true);
    }
    let source = fs::read_to_string(file)?;
    let Formatted { text, left } = format(&source, folder)?;
    for (line, why) in &left {
        eprintln!("{}:{line}: {why}", file.display())
    }
    if text != source {
        println!("{}{}", if check { "needs formatting: " } else { "" }, file.display());
        if check {
            return Ok(false);
        }
        fs::write(file, text)?
    }
    Ok(left.is_empty())
}

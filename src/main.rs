//! Coil, a package manager for the Rattle programming language.

mod commands;
mod graph;
mod manifest;
mod toml;

use std::path::Path;
use std::process::ExitCode;

use commands::AddOptions;
use manifest::Kind;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
coil, a package manager for the Rattle programming language

usage: coil COMMAND [OPTIONS]

commands:
  init [NAME] [--lib]     create coil.toml and a starter source file in this folder
  add PACKAGE             add a dependency and fetch it; PACKAGE is
                            github:OWNER/REPO[/DIR][@TAG]
                          or a NAME with one of
                            --git URL [--dir DIR] [--tag T | --branch B | --rev HASH]
                            --path DIR
                          (--name NAME sets the package's name if it can't be guessed)
  remove NAME             remove a dependency
  install                 fetch every dependency into rattle_modules/, at the commits in coil.lock
  update                  move each dependency to the newest commit of its branch or tag
  tree                    print the dependency graph
  build [--release] [--dry-run]
                          compile the binary to target/NAME with `rattle build --unproved`;
                          --dry-run prints the compiler's command and doesn't need Rattle
  run [--release] [-- ARGS]
                          build, then run the binary
  bazel                   write BUILD.bazel files from the manifests, for proved builds
  help, version

environment:
  RATTLE_HOME             the `rattle/` folder of a Rattle checkout, with the compiler in
                          build/rattle and the standard library built under bazel-bin/
  RATTLE                  the compiler to run, if it isn't $RATTLE_HOME/build/rattle
";

/// Takes `--flag VALUE` out of the arguments.
fn take_value(arguments: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    match arguments.iter().position(|argument| argument == flag) {
        Some(index) => {
            if index + 1 >= arguments.len() {
                return Err(format!("{} needs a value", flag));
            }
            let value = arguments.remove(index + 1);
            arguments.remove(index);
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

/// Takes `--flag` out of the arguments.
fn take_flag(arguments: &mut Vec<String>, flag: &str) -> bool {
    match arguments.iter().position(|argument| argument == flag) {
        Some(index) => {
            arguments.remove(index);
            true
        }
        None => false,
    }
}

fn at_most(arguments: &[String], count: usize) -> Result<(), String> {
    match arguments.iter().find(|argument| argument.starts_with('-')) {
        Some(unknown) => Err(format!("unknown option `{}`", unknown)),
        None if arguments.len() > count => Err(format!("unexpected argument `{}`", arguments[count])),
        None => Ok(()),
    }
}

fn dispatch(mut arguments: Vec<String>) -> Result<i32, String> {
    if arguments.is_empty() {
        print!("{}", USAGE);
        return Ok(0);
    }
    let command = arguments.remove(0);
    let project = Path::new(".");
    match command.as_str() {
        "help" | "--help" | "-h" => print!("{}", USAGE),
        "version" | "--version" | "-V" => println!("coil {}", VERSION),
        "init" => {
            let kind = if take_flag(&mut arguments, "--lib") { Kind::Library } else { Kind::Binary };
            at_most(&arguments, 1)?;
            commands::init(project, arguments.first().map(String::as_str), kind)?;
        }
        "add" => {
            let mut reference = None;
            for kind in ["tag", "branch", "rev"] {
                if let Some(name) = take_value(&mut arguments, &format!("--{}", kind))? {
                    if reference.is_some() {
                        return Err(String::from("give only one of --tag, --branch and --rev"));
                    }
                    reference = Some((String::from(kind), name));
                }
            }
            let options = AddOptions {
                name: take_value(&mut arguments, "--name")?,
                path: take_value(&mut arguments, "--path")?,
                git: take_value(&mut arguments, "--git")?,
                dir: take_value(&mut arguments, "--dir")?,
                reference,
            };
            at_most(&arguments, 1)?;
            commands::add(project, arguments.first().map(String::as_str), options)?;
        }
        "remove" | "rm" => {
            at_most(&arguments, 1)?;
            let name = arguments.first().ok_or("usage: coil remove NAME")?;
            commands::remove(project, name)?;
        }
        "install" | "i" => {
            at_most(&arguments, 0)?;
            commands::install(project, false)?;
        }
        "update" => {
            at_most(&arguments, 0)?;
            commands::install(project, true)?;
        }
        "tree" => {
            at_most(&arguments, 0)?;
            commands::tree(project)?;
        }
        "build" => {
            let is_optimized = take_flag(&mut arguments, "--release");
            let is_dry_run = take_flag(&mut arguments, "--dry-run");
            at_most(&arguments, 0)?;
            commands::build(project, is_optimized, is_dry_run)?;
        }
        "run" => {
            let passed = match arguments.iter().position(|argument| argument == "--") {
                Some(index) => {
                    let passed = arguments.split_off(index + 1);
                    arguments.pop();
                    passed
                }
                None => Vec::new(),
            };
            let is_optimized = take_flag(&mut arguments, "--release");
            at_most(&arguments, 0)?;
            return commands::run(project, is_optimized, &passed);
        }
        "bazel" => {
            at_most(&arguments, 0)?;
            commands::bazel(project)?;
        }
        other => return Err(format!("unknown command `{}`; see `coil help`", other)),
    }
    Ok(0)
}

fn main() -> ExitCode {
    match dispatch(std::env::args().skip(1).collect()) {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(message) => {
            eprintln!("error: {}", message);
            ExitCode::from(1)
        }
    }
}

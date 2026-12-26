//! `coil.toml`, a package's manifest.

use std::fs;
use std::path::{Path, PathBuf};

use crate::toml::{self, Value};

pub const MANIFEST: &str = "coil.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Binary,
    Library,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitRef {
    /// The remote's default branch.
    Default,
    Branch(String),
    Tag(String),
    Rev(String),
}

impl GitRef {
    /// How the lockfile spells it.
    pub fn label(&self) -> String {
        match self {
            GitRef::Default => String::from("default"),
            GitRef::Branch(name) => format!("branch:{}", name),
            GitRef::Tag(name) => format!("tag:{}", name),
            GitRef::Rev(name) => format!("rev:{}", name),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A folder, relative to the package that names it.
    Path(String),
    /// A repository, and the package's folder inside it.
    Git { url: String, dir: String, reference: GitRef },
}

#[derive(Clone, Debug)]
pub struct Dependency {
    pub name: String,
    pub source: Source,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub kind: Kind,
    pub root: Option<String>,
    /// Whether the generated Bazel rule asks Rattle to check the crate's proofs.
    pub proved: bool,
    pub dependencies: Vec<Dependency>,
}

/// A crate's name: a lowercase letter, then lowercase letters, digits and `_`.
pub fn is_crate_name(name: &str) -> bool {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    characters.all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_')
}

/// Git runs helpers for some URL schemes, so only plain transports are allowed.
pub fn check_git_url(url: &str) -> Result<(), String> {
    let is_plain = url.starts_with("https://")
        || url.starts_with("ssh://")
        || url.starts_with("git@")
        || url.starts_with("file://");
    if !is_plain || url.chars().any(|character| character.is_whitespace() || character.is_control()) {
        return Err(format!("unsupported git URL `{}`: use https://, ssh://, git@ or file://", url));
    }
    Ok(())
}

fn check_ref(kind: &str, name: &str) -> Result<(), String> {
    let is_plain = !name.is_empty()
        && !name.starts_with('-')
        && !name.contains("..")
        && name.chars().all(|character| character.is_ascii_alphanumeric() || "._-/".contains(character));
    if !is_plain {
        return Err(format!("invalid {} `{}`", kind, name));
    }
    if kind == "rev" && !(name.len() >= 7 && name.chars().all(|character| character.is_ascii_hexdigit())) {
        return Err(format!("invalid rev `{}`: use a commit hash of 7 or more hex digits", name));
    }
    Ok(())
}

/// A folder inside a repository: relative, with no `..`.
fn check_inner_dir(dir: &str) -> Result<(), String> {
    let is_inside = !dir.starts_with('/')
        && !dir.contains('\\')
        && dir.split('/').all(|part| part != ".." && !part.starts_with('-'));
    if !is_inside {
        return Err(format!("invalid dir `{}`: it has to stay inside the repository", dir));
    }
    Ok(())
}

fn parse_dependency(name: &str, value: &Value) -> Result<Dependency, String> {
    if !is_crate_name(name) {
        return Err(format!("invalid dependency name `{}`", name));
    }
    let entries = match value {
        Value::Table(entries) => entries,
        _ => return Err(format!("dependency `{}` must be a table, such as {{ git = \"...\" }}", name)),
    };
    let mut fields: Vec<(&str, &str)> = Vec::new();
    for (key, value) in entries {
        match value.as_str() {
            Some(text) => fields.push((key.as_str(), text)),
            None => return Err(format!("dependency `{}`: `{}` must be a string", name, key)),
        }
    }
    let field = |key: &str| fields.iter().find(|(name, _)| *name == key).map(|(_, value)| *value);
    for (key, _) in &fields {
        if !["path", "git", "dir", "branch", "tag", "rev"].contains(key) {
            return Err(format!("dependency `{}`: unknown key `{}`", name, key));
        }
    }
    let source = match (field("path"), field("git")) {
        (Some(path), None) => {
            if fields.len() != 1 {
                return Err(format!("dependency `{}`: `path` takes no other key", name));
            }
            Source::Path(String::from(path))
        }
        (None, Some(url)) => {
            check_git_url(url)?;
            let references: Vec<GitRef> = [
                field("branch").map(|name| check_ref("branch", name).map(|_| GitRef::Branch(String::from(name)))),
                field("tag").map(|name| check_ref("tag", name).map(|_| GitRef::Tag(String::from(name)))),
                field("rev").map(|name| check_ref("rev", name).map(|_| GitRef::Rev(String::from(name)))),
            ]
            .into_iter()
            .flatten()
            .collect::<Result<_, _>>()?;
            if references.len() > 1 {
                return Err(format!("dependency `{}`: give only one of `branch`, `tag` and `rev`", name));
            }
            let dir = field("dir").unwrap_or("");
            check_inner_dir(dir)?;
            Source::Git {
                url: String::from(url),
                dir: String::from(dir),
                reference: references.into_iter().next().unwrap_or(GitRef::Default),
            }
        }
        _ => return Err(format!("dependency `{}` needs exactly one of `path` and `git`", name)),
    };
    Ok(Dependency { name: String::from(name), source })
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let tables = toml::parse(text)?;
    let mut manifest = None;
    let mut dependencies = Vec::new();
    for table in &tables {
        match table.name.as_str() {
            "" if table.entries.is_empty() => {}
            "package" if !table.is_array => {
                for (key, _) in &table.entries {
                    if !["name", "version", "kind", "root", "proved", "description", "license", "authors", "repository"]
                        .contains(&key.as_str())
                    {
                        return Err(format!("[package]: unknown key `{}`", key));
                    }
                }
                let name = table.string("name").ok_or("[package] needs a `name`")?;
                if !is_crate_name(name) {
                    return Err(format!(
                        "invalid package name `{}`: use a lowercase letter, then lowercase letters, digits and `_`",
                        name
                    ));
                }
                let kind = match table.string("kind") {
                    Some("binary") => Kind::Binary,
                    Some("library") | None => Kind::Library,
                    Some(other) => return Err(format!("unknown kind `{}`: use \"binary\" or \"library\"", other)),
                };
                let proved = match table.get("proved") {
                    Some(Value::Bool(value)) => *value,
                    None => true,
                    Some(_) => return Err(String::from("[package]: `proved` must be true or false")),
                };
                manifest = Some(Manifest {
                    name: String::from(name),
                    version: String::from(table.string("version").unwrap_or("0.0.0")),
                    kind,
                    root: table.string("root").map(String::from),
                    proved,
                    dependencies: Vec::new(),
                });
            }
            "dependencies" if !table.is_array => {
                for (name, value) in &table.entries {
                    dependencies.push(parse_dependency(name, value)?);
                }
            }
            other => return Err(format!("unknown table `[{}]`", other)),
        }
    }
    let mut manifest = manifest.ok_or("missing the [package] table")?;
    if dependencies.iter().any(|dependency| dependency.name == manifest.name) {
        return Err(format!("package `{}` can't depend on itself", manifest.name));
    }
    manifest.dependencies = dependencies;
    Ok(manifest)
}

pub fn load(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let text = fs::read_to_string(&path).map_err(|error| format!("can't read {}: {}", path.display(), error))?;
    parse(&text).map_err(|error| format!("{}: {}", path.display(), error))
}

impl Manifest {
    /// The crate's root file: `root`, or `src/main` or `src/lib` as `.rt` or `.rs`.
    pub fn root_file(&self, dir: &Path) -> Result<PathBuf, String> {
        if let Some(root) = &self.root {
            check_inner_dir(root)?;
            let path = dir.join(root);
            return if path.is_file() { Ok(path) } else { Err(format!("{} doesn't exist", path.display())) };
        }
        let stem = if self.kind == Kind::Binary { "src/main" } else { "src/lib" };
        let found: Vec<PathBuf> =
            ["rt", "rs"].iter().map(|extension| dir.join(format!("{}.{}", stem, extension))).filter(|path| path.is_file()).collect();
        match found.len() {
            1 => Ok(found.into_iter().next().unwrap()),
            0 => Err(format!("package `{}` has no {}.rt or {}.rs in {}", self.name, stem, stem, dir.display())),
            _ => Err(format!("package `{}` has both {}.rt and {}.rs, so remove one or set `root`", self.name, stem, stem)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_packages_and_dependencies() {
        let manifest = parse(
            "[package]\nname = \"app\"\nversion = \"1.2.3\"\nkind = \"binary\"\nproved = false\n\n[dependencies]\n\
             cascabel = { git = \"https://github.com/eaguad1337/rattle-cascabel\", dir = \"packages/cascabel\", tag = \"v0.1.0\" }\n\
             util = { path = \"../util\" }\n",
        )
        .unwrap();
        assert_eq!(manifest.name, "app");
        assert_eq!(manifest.kind, Kind::Binary);
        assert!(!manifest.proved);
        assert_eq!(
            manifest.dependencies[0].source,
            Source::Git {
                url: String::from("https://github.com/eaguad1337/rattle-cascabel"),
                dir: String::from("packages/cascabel"),
                reference: GitRef::Tag(String::from("v0.1.0")),
            }
        );
        assert_eq!(manifest.dependencies[1].source, Source::Path(String::from("../util")));
    }

    #[test]
    fn refuses_bad_manifests() {
        let package = "[package]\nname = \"app\"\n";
        for (text, expected) in [
            (String::new(), "missing the [package]"),
            (String::from("[package]\nname = \"My-App\"\n"), "invalid package name"),
            (String::from("[package]\nname = \"app\"\nkind = \"plugin\"\n"), "unknown kind"),
            (String::from("[package]\nname = \"app\"\ncolour = \"red\"\n"), "unknown key"),
            (format!("{}[dependencies]\napp = {{ path = \".\" }}\n", package), "depend on itself"),
            (format!("{}[dependencies]\na = \"1.0\"\n", package), "must be a table"),
            (format!("{}[dependencies]\na = {{ path = \"x\", git = \"https://x\" }}\n", package), "exactly one"),
            (format!("{}[dependencies]\na = {{ git = \"ext::sh -c id\" }}\n", package), "unsupported git URL"),
            (format!("{}[dependencies]\na = {{ git = \"--upload-pack=x\" }}\n", package), "unsupported git URL"),
            (format!("{}[dependencies]\na = {{ git = \"https://x\", tag = \"-x\" }}\n", package), "invalid tag"),
            (format!("{}[dependencies]\na = {{ git = \"https://x\", rev = \"main\" }}\n", package), "invalid rev"),
            (format!("{}[dependencies]\na = {{ git = \"https://x\", dir = \"../up\" }}\n", package), "invalid dir"),
            (format!("{}[dependencies]\na = {{ git = \"https://x\", tag = \"a\", branch = \"b\" }}\n", package), "only one"),
            (format!("{}[scripts]\n", package), "unknown table"),
        ] {
            let error = parse(&text).unwrap_err();
            assert!(error.contains(expected), "{:?} gave {:?}", text, error);
        }
    }

    #[test]
    fn checks_crate_names() {
        assert!(is_crate_name("cascabel_http2"));
        for bad in ["", "Http", "2fast", "my-crate", "a b", "_x"] {
            assert!(!is_crate_name(bad), "{}", bad);
        }
    }
}

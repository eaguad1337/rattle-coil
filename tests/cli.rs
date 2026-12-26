//! End-to-end tests that run the `coil` binary against local git repositories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("coil-test-{}-{}-{}", std::process::id(), id, name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(dir).unwrap()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn coil(dir: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_coil"))
        .args(arguments)
        .current_dir(dir)
        .env_remove("RATTLE_HOME")
        .env_remove("RATTLE")
        .output()
        .unwrap()
}

fn ok(dir: &Path, arguments: &[&str]) -> String {
    let output = coil(dir, arguments);
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "coil {:?} failed:\n{}", arguments, text);
    text
}

fn fails(dir: &Path, arguments: &[&str]) -> String {
    let output = coil(dir, arguments);
    assert!(!output.status.success(), "coil {:?} should have failed", arguments);
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn git(dir: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "init.defaultBranch=main"])
        .args(arguments)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {:?}: {}", arguments, String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn library(name: &str, dependencies: &str) -> String {
    format!("[package]\nname = \"{}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{}", name, dependencies)
}

/// A repository with two packages, `web` in `packages/web` and `http` beside it.
fn remote() -> (PathBuf, String) {
    let dir = scratch("remote");
    write(&dir.join("packages/http/coil.toml"), &library("http", ""));
    write(&dir.join("packages/http/src/lib.rs"), "pub fn version() -> u8 { 1 }\n");
    write(&dir.join("packages/web/coil.toml"), &library("web", "http = { path = \"../http\" }\n"));
    write(&dir.join("packages/web/src/lib.rs"), "pub fn serve() -> u8 { http::version() }\n");
    write(&dir.join("MODULE.bazel"), "module(name = \"remote\")\n");
    git(&dir, &["init", "--quiet"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "--quiet", "-m", "first"]);
    git(&dir, &["tag", "v1"]);
    let url = format!("file://{}", dir.display());
    (dir, url)
}

#[test]
fn init_creates_a_package() {
    let dir = scratch("init");
    let text = ok(&dir, &["init", "demo"]);
    assert!(text.contains("binary package `demo`"), "{}", text);
    assert!(fs::read_to_string(dir.join("coil.toml")).unwrap().contains("name = \"demo\""));
    assert!(dir.join("src/main.rs").is_file());
    assert!(fs::read_to_string(dir.join(".gitignore")).unwrap().contains("/rattle_modules/"));
    assert!(fails(&dir, &["init"]).contains("already has a coil.toml"));

    let lib = scratch("init-lib");
    ok(&lib, &["init", "util", "--lib"]);
    assert!(lib.join("src/lib.rs").is_file());
    assert!(fs::read_to_string(lib.join("coil.toml")).unwrap().contains("kind = \"library\""));
}

#[test]
fn add_fetches_locks_and_builds() {
    let (remote_dir, url) = remote();
    let app = scratch("app");
    ok(&app, &["init", "app"]);
    ok(&app, &["add", "web", "--git", &url, "--dir", "packages/web", "--tag", "v1"]);

    let manifest = fs::read_to_string(app.join("coil.toml")).unwrap();
    assert!(manifest.contains(&format!("web = {{ git = \"{}\", dir = \"packages/web\", tag = \"v1\" }}", url)), "{}", manifest);
    let lock = fs::read_to_string(app.join("coil.lock")).unwrap();
    let commit = git(&remote_dir, &["rev-parse", "HEAD"]);
    assert!(lock.contains(&format!("commit = \"{}\"", commit)), "{}", lock);
    assert!(lock.contains("ref = \"tag:v1\""));

    let tree = ok(&app, &["tree"]);
    assert!(tree.contains("app v0.1.0\n  web v0.1.0"), "{}", tree);
    assert!(tree.contains("    http v0.1.0"), "{}", tree);

    // The transitive path dependency is compiled before the package that needs it.
    let command = ok(&app, &["build", "--dry-run", "--release"]);
    let http = command.find("http=rattle_modules/").unwrap();
    let web = command.find("web=rattle_modules/").unwrap();
    let root = command.find("app=src/main.rs,core,std,web").unwrap();
    assert!(http < web && web < root, "{}", command);
    assert!(command.contains("/packages/web/src/lib.rs,core,std,http"), "{}", command);
    assert!(command.contains("$RATTLE_HOME/build/rattle \\\n    build \\\n    --unproved \\\n    -O3"), "{}", command);
    assert!(command.contains("std=$RATTLE_HOME/bazel-bin/library/std/std.rti"), "{}", command);
    assert!(command.contains("--library-crates \\\n    core,os,access,heap,global,alloc,std"), "{}", command);

    // Without a toolchain, a real build explains what is missing.
    assert!(fails(&app, &["build"]).contains("set RATTLE_HOME"));

    ok(&app, &["remove", "web"]);
    assert!(!fs::read_to_string(app.join("coil.toml")).unwrap().contains("web"));
    assert!(!app.join("coil.lock").exists());
    assert!(fails(&app, &["remove", "web"]).contains("isn't in [dependencies]"));
}

#[test]
fn the_lock_pins_a_branch_until_update() {
    let (remote_dir, url) = remote();
    let app = scratch("pinned");
    ok(&app, &["init", "app"]);
    ok(&app, &["add", "http", "--git", &url, "--dir", "packages/http", "--branch", "main"]);
    let first = git(&remote_dir, &["rev-parse", "HEAD"]);

    write(&remote_dir.join("packages/http/src/lib.rs"), "pub fn version() -> u8 { 2 }\n");
    git(&remote_dir, &["commit", "--quiet", "-am", "second"]);
    let second = git(&remote_dir, &["rev-parse", "HEAD"]);
    let checkout = fs::read_dir(app.join("rattle_modules")).unwrap().next().unwrap().unwrap().path();

    ok(&app, &["install"]);
    assert!(fs::read_to_string(app.join("coil.lock")).unwrap().contains(&first));
    assert!(fs::read_to_string(checkout.join("packages/http/src/lib.rs")).unwrap().contains("{ 1 }"));

    ok(&app, &["update"]);
    assert!(fs::read_to_string(app.join("coil.lock")).unwrap().contains(&second));
    assert!(fs::read_to_string(checkout.join("packages/http/src/lib.rs")).unwrap().contains("{ 2 }"));

    // A fresh clone of the project gets the locked commit, not the branch's newest.
    write(&remote_dir.join("packages/http/src/lib.rs"), "pub fn version() -> u8 { 3 }\n");
    git(&remote_dir, &["commit", "--quiet", "-am", "third"]);
    fs::remove_dir_all(app.join("rattle_modules")).unwrap();
    ok(&app, &["install"]);
    assert!(fs::read_to_string(checkout.join("packages/http/src/lib.rs")).unwrap().contains("{ 2 }"));
}

#[test]
fn add_is_undone_when_it_does_not_resolve() {
    let (_remote_dir, url) = remote();
    let app = scratch("undo");
    ok(&app, &["init", "app"]);
    let before = fs::read_to_string(app.join("coil.toml")).unwrap();

    let error = fails(&app, &["add", "wrong_name", "--git", &url, "--dir", "packages/web"]);
    assert!(error.contains("is named `web`"), "{}", error);
    assert_eq!(fs::read_to_string(app.join("coil.toml")).unwrap(), before);

    let error = fails(&app, &["add", "web", "--git", &url, "--dir", "packages/web", "--tag", "v9"]);
    assert!(error.contains("has no `tag:v9`"), "{}", error);
    assert!(fails(&app, &["add", "web", "--git", "ext::sh -c 'touch pwned'"]).contains("unsupported git URL"));
    assert!(fails(&app, &["add", "left-pad"]).contains("unknown package"));
    assert_eq!(fs::read_to_string(app.join("coil.toml")).unwrap(), before);
}

#[test]
fn refuses_cycles_conflicts_and_escapes() {
    let dir = scratch("graphs");
    write(&dir.join("a/coil.toml"), &library("a", "b = { path = \"../b\" }\n"));
    write(&dir.join("b/coil.toml"), &library("b", "a = { path = \"../a\" }\n"));
    assert!(fails(&dir.join("a"), &["install"]).contains("dependency cycle: a -> b -> a"));

    write(&dir.join("c/coil.toml"), &library("c", "d = { path = \"../d1\" }\ne = { path = \"../e\" }\n"));
    write(&dir.join("d1/coil.toml"), &library("d", ""));
    write(&dir.join("d2/coil.toml"), &library("d", ""));
    write(&dir.join("e/coil.toml"), &library("e", "d = { path = \"../d2\" }\n"));
    assert!(fails(&dir.join("c"), &["install"]).contains("two packages are named `d`"));

    // A fetched package can't reach outside its repository through a path.
    let evil = scratch("evil");
    write(&evil.join("coil.toml"), &library("evil", "outside = { path = \"../../../outside\" }\n"));
    git(&evil, &["init", "--quiet"]);
    git(&evil, &["add", "."]);
    git(&evil, &["commit", "--quiet", "-m", "first"]);
    let app = scratch("victim");
    write(&app.join("outside/coil.toml"), &library("outside", ""));
    write(&app.join("project/coil.toml"), &library("project", &format!("evil = {{ git = \"file://{}\" }}\n", evil.display())));
    assert!(fails(&app.join("project"), &["install"]).contains("leaves its repository"));
}

#[test]
fn bazel_writes_build_files() {
    let (_remote_dir, url) = remote();
    let app = scratch("bazel");
    write(
        &app.join("coil.toml"),
        &format!(
            "[package]\nname = \"app\"\nkind = \"binary\"\nproved = false\n\n[dependencies]\n\
             web = {{ git = \"{}\", dir = \"packages/web\" }}\nlocal = {{ path = \"libs/local\" }}\n",
            url
        ),
    );
    write(&app.join("src/main.rs"), "fn main() {}\n");
    write(&app.join("libs/local/coil.toml"), &library("local", ""));
    write(&app.join("libs/local/src/lib.rs"), "");
    write(&app.join("libs/local/BUILD.bazel"), "# mine\n");

    let text = ok(&app, &["bazel"]);
    assert!(text.contains("Skipped libs/local/BUILD.bazel"), "{}", text);
    assert!(text.contains("bazel build //:app"), "{}", text);
    assert_eq!(fs::read_to_string(app.join("libs/local/BUILD.bazel")).unwrap(), "# mine\n");

    let root = fs::read_to_string(app.join("BUILD.bazel")).unwrap();
    assert!(root.contains("rattle_binary(\n    name = \"app\","), "{}", root);
    assert!(root.contains("\"@rattle//library/std\",\n        \"//libs/local:local\",\n        \"//rattle_modules/"), "{}", root);
    assert!(root.contains("/packages/web:web\","), "{}", root);
    assert!(root.contains("proved = False,"), "{}", root);

    let checkout = fs::read_dir(app.join("rattle_modules")).unwrap().next().unwrap().unwrap().path();
    let web = fs::read_to_string(checkout.join("packages/web/BUILD.bazel")).unwrap();
    assert!(web.contains("rattle_library(\n    name = \"web\","), "{}", web);
    assert!(web.contains("/packages/http:http\","), "{}", web);
    assert!(!web.contains("proved = False"), "{}", web);
    assert!(!checkout.join("MODULE.bazel").exists());
    assert!(fs::read_to_string(app.join("MODULE.bazel")).unwrap().contains("bazel_dep(name = \"rattle\")"));

    // The files it wrote are its own, so a second run refreshes them, and install still works.
    ok(&app, &["bazel"]);
    ok(&app, &["install"]);
}

#[test]
fn reports_usage_errors() {
    let dir = scratch("usage");
    assert!(ok(&dir, &["help"]).contains("usage: coil COMMAND"));
    assert!(ok(&dir, &["version"]).starts_with("coil 0."));
    assert!(fails(&dir, &["frobnicate"]).contains("unknown command"));
    assert!(fails(&dir, &["install"]).contains("can't read"));
    assert!(fails(&dir, &["build", "--fast"]).contains("unknown option `--fast`"));
    ok(&dir, &["init", "lib_only", "--lib"]);
    assert!(fails(&dir, &["build", "--dry-run"]).contains("is a library"));
}

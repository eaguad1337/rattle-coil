# Coil: a package manager for the Rattle programming language

[![CI](https://github.com/eaguad1337/rattle-coil/actions/workflows/ci.yml/badge.svg)](https://github.com/eaguad1337/rattle-coil/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Coil** is a small **package manager and build tool for [Rattle](https://github.com/anthropics/rattle)**, the Rust-like, dependently-typed language from Anthropic. It fetches Rattle packages from git, pins them in a lockfile, and drives the Rattle compiler, in the spirit of Composer, Bun and Cargo.

> [!WARNING]
> **This is an exploration, not a product.** Rattle is a research preview with no package registry and no package manager, and Coil is an experiment in what one could look like. See [Status](#status-and-honest-limits) for what has and hasn't been checked.

```sh
coil init my_app && cd my_app
coil add github:eaguad1337/rattle-cascabel/packages/cascabel
coil run
```

A rattlesnake rests in a coil, and that is where it keeps its rattle.

## Why Rattle needs a package manager

Rattle's README lists this as an open question: the toolchain "assumes a monorepo-like setup driven by Bazel and doesn't provide any package registry". To use someone else's Rattle crate today, you copy it into your tree and write Bazel rules by hand.

Coil fills that gap with the least machinery that works:

- **Packages are git repositories.** There is no registry to run or trust.
- **One manifest**, `coil.toml`, names a package and its dependencies.
- **One lockfile**, `coil.lock`, pins every repository to a commit, so builds repeat.
- **Two ways to build**: straight through `rattle build` for fast unproved builds, or generated `BUILD.bazel` files for Rattle's proved builds.

## Install

Coil is a single binary with no dependencies. It needs `git` at run time.

```sh
git clone https://github.com/eaguad1337/rattle-coil
cd rattle-coil
cargo install --path .
```

Coil is written in Rust, not Rattle, on purpose. A package manager has to start processes and speak HTTPS, and Rattle's standard library can't do either yet.

## Quick start

```sh
# 1. Create a package
coil init hello_web
cd hello_web

# 2. Add a dependency from GitHub
coil add github:eaguad1337/rattle-cascabel/packages/cascabel

# 3. Build and run it with your Rattle toolchain
export RATTLE_HOME=/path/to/rattle/rattle
coil run
```

`RATTLE_HOME` is the `rattle/` folder of a [Rattle checkout](https://github.com/anthropics/rattle/tree/main/rattle#building-from-source) with the compiler at `build/rattle` and the standard library built by:

```sh
bazel build --output_groups=code //library/{core,os,access,heap,global,alloc,std}
```

No toolchain yet? `coil build --dry-run` prints the exact compiler command without running it.

## The manifest: `coil.toml`

```toml
[package]
name = "hello_web"        # the crate's name: lowercase letters, digits and `_`
version = "0.1.0"
kind = "binary"           # or "library", the default
# root = "src/main.rs"    # default: src/main or src/lib, as .rt or .rs
# proved = false          # make the generated Bazel rule skip proofs

[dependencies]
# A package in a folder of a git repository, at a tag
cascabel = { git = "https://github.com/eaguad1337/rattle-cascabel", dir = "packages/cascabel", tag = "v0.1.0" }

# A package at the root of a repository, on a branch or at a commit
# tools = { git = "https://github.com/you/tools", branch = "main" }
# tools = { git = "https://github.com/you/tools", rev = "4f2a9c1" }

# A package in a local folder
util = { path = "../util" }
```

A dependency's name is the crate name that your code imports, and it has to match the `name` in that package's own `coil.toml`.

## Commands

| Command | What it does |
|---|---|
| `coil init [NAME] [--lib]` | Create `coil.toml`, a starter source file and a `.gitignore` |
| `coil add PACKAGE` | Add a dependency and fetch it. If it doesn't resolve, the manifest is left as it was. |
| `coil remove NAME` | Remove a dependency |
| `coil install` | Fetch every dependency into `rattle_modules/`, at the commits in `coil.lock` |
| `coil update` | Move each dependency to the newest commit of its branch or tag, and rewrite the lock |
| `coil tree` | Print the dependency graph |
| `coil build [--release] [--dry-run]` | Compile the binary to `target/NAME` |
| `coil run [--release] [-- ARGS]` | Build, then run |
| `coil bazel` | Write `BUILD.bazel` files from the manifests |

`coil add` takes a package in three forms:

```sh
coil add github:OWNER/REPO[/DIR][@TAG]
coil add NAME --git URL [--dir DIR] [--tag T | --branch B | --rev HASH]
coil add NAME --path DIR
```

## How it works

**Resolving.** Coil walks the manifests from your package down. Each git repository is cloned once into `rattle_modules/`, and a package inside it can depend on its neighbours by `path`. That is how a monorepo such as Cascabel ships five crates from one repository. Crate names are global in a Rattle build, so two different packages with one name are an error, and so is a cycle.

**Locking.** The first resolve writes each repository's commit to `coil.lock`. After that, `coil install` checks out exactly those commits, even if the branch has moved. Only `coil update` moves them. Commit the lockfile.

**Building.** `coil build` orders the crates with dependencies first and calls the compiler once:

```sh
rattle build --unproved --crate-name hello_web --output target/hello_web \
    --library-crates core,os,access,heap,global,alloc,std \
    core=.../core.rti ... std=.../std.rti \
    cascabel_http=rattle_modules/.../packages/http/src/lib.rs,core,std \
    cascabel=rattle_modules/.../packages/cascabel/src/lib.rs,core,std,cascabel_http,... \
    hello_web=src/main.rs,core,std,cascabel
```

This is Rattle's unproved build: fast, and with no guarantees.

**Proving.** Rattle checks proofs through its Bazel rules. `coil bazel` writes a `rattle_binary` or `rattle_library` rule beside each manifest, with labels for every dependency, so `bazel build //:hello_web` proves and builds the lot. Coil only overwrites `BUILD.bazel` files that it wrote, apart from those inside `rattle_modules/`. `coil install` and `coil update` restore the fetched files, so run `coil bazel` again after them.

## Safety

A package manager runs on code from strangers, so Coil keeps the fetch step narrow:

- Only `https://`, `ssh://`, `git@` and `file://` URLs are accepted. Git's `ext::` transport, which runs commands, is refused and disabled.
- Branch, tag and commit names are validated, so none can pass as a git option.
- A fetched package can't use a `path` to reach outside its own repository.
- Coil never runs code from a package. There are no install scripts.

Building is another matter. Compiling and running a dependency runs its code, and Rattle's own README says that its checks don't defend against hostile build files. Read what you install.

## Status and honest limits

| | |
|---|---|
| Resolve, fetch, lock, tree | Tested end to end against real git repositories (14 tests) |
| `coil build` | The command is checked against Rattle's documented `rattle build` syntax. **It has not been run against a real Rattle compiler**, since bootstrapping one needs 32 GiB of memory. |
| `coil bazel` | The generated rules follow Rattle's `rules.bzl`, and have not been run through Bazel |

What it doesn't do:

- **No registry and no version ranges.** A dependency is a git reference, not `^1.2`. A project uses one version of each repository.
- **No test runner.** Rattle runs tests through Bazel's `rattle_test`.
- **No specs or proofs handling** beyond pointing Bazel at the package. `specs/` and `proofs/` folders are picked up by Rattle's rules.
- **Tested on Linux only.** Rattle itself only targets x86-64 Linux.

## FAQ

**Does Rattle have a package manager?**
Not an official one. Rattle expects a Bazel monorepo and has no registry. Coil is a community exploration.

**How do I add a dependency to a Rattle project?**
With Coil: `coil add github:OWNER/REPO`. Without it: copy the crate into your Bazel module and add its label to your rule's `deps`.

**How do I share a Rattle library?**
Put a `coil.toml` with a `[package]` table at the root of a git repository, or in any folder of one, and push it. Anyone can then `coil add` it.

**Is this like Cargo, Composer or Bun?**
It borrows the manifest and lockfile from Cargo and Composer and the single fast binary from Bun. It is far smaller than any of them.

**Is this an Anthropic project?**
No. Coil is independent and isn't affiliated with or endorsed by Anthropic. Rattle is Anthropic's.

## Related

- [Cascabel](https://github.com/eaguad1337/rattle-cascabel), an Express-style web framework for Rattle, and the first set of packages that Coil installs.
- [Rattle](https://github.com/anthropics/rattle), the language.

## Credits

Created by **Eduardo Aguad** ([@eaguad](https://instagram.com/eaguad) on Instagram, [@eduaguad](https://tiktok.com/@eduaguad) on TikTok), Core Maintainer of the [Masonite](https://github.com/MasoniteFramework/masonite) Python web framework. GitHub: [@eaguad1337](https://github.com/eaguad1337).

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) © 2026 Eduardo Aguad. Use it, change it and ship it, as long as the copyright notice stays.

# Contributing to Coil

Coil is an exploration, and help is welcome: issues, ideas and pull requests.

## The most useful contribution

**Build it with a real Rattle toolchain and report what happens.** Nothing here has been through the Rattle compiler yet. If you have one built, open an issue with the command you ran and the compiler's output, even if it only says that it worked.

## Working on the code

```sh
git clone https://github.com/eaguad1337/rattle-coil
cd rattle-coil
cargo test
```

You need Rust and git, on Linux. The same tests run in GitHub Actions on every push and pull request.

- Add a test with every change in behaviour.
- Keep the code, comments and documentation in English.
- Keep Coil free of dependencies. It is one small binary on purpose.
- Anything that touches fetching has to keep the rules in the README's Safety section.

## License

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE), as the rest of the project is.

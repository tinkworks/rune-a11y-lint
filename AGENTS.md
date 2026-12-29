# rune-a11y-lint

Finds accessibility mistakes in Rune views from their source, without building the app.

## Rules

- Work on a branch and open a pull request. Never push to `main`.
- A check answers in under a second. Work grows with the change or the named target, never with the
  size of the repository.
- Never report success for work that didn't happen: no match, no input or an unreadable file is an
  error with its own exit code.
- A new dependency needs a reason: `default-features = false`, only the features used, one version
  of every crate (`deny.toml`).
- No `unsafe`.
- Unit tests live in the module. `tests/cli.rs` runs the built binary. Tests write only under
  `CARGO_TARGET_TMPDIR`.
- A number in the README names the machine, the date and the command that reproduces it.

## Validate

```bash
cargo fmt --check && cargo lint && cargo t
```

CI also runs `cargo deny`, repo-rules (`repo-rules.toml`), lock-rules, `cargo shear`, actionlint, zizmor,
shellcheck and typos. On a pull request nagz is advisory: it warns about what the change adds and never fails CI.
`ci` is the one check to require. `ci/tools.txt` and `ci/tools.sha256` pin lock-rules, nagz, release-plan and
repo-rules, released binaries that `scripts/pinned-binary.sh` downloads and checks; they are copied from the
template, so a bump is made there and copied out, never here.

## Main is red

The run summary lists the merges it covers. Run the failed test alone at a commit in that range
until you find the one that broke it, then fix forward:

```bash
gh workflow run ci.yml -f job=rust -f ref=<full sha> -f test='test(=name)'
```

## Map

- `src/main.rs`: the command line. It must never exit with 0 without having checked something.
- `src/config.rs`: the file of `--config`. `src/change.rs`: what `--base` asks git.
- `src/lib.rs`: the reader's interface. rune-i18n-lint and rune-render-lint are to use it: add to it, don't change what is
  there. No type of `syn` in it.
- `src/tree.rs`: what was read (`Tree`, `Chain`, `Function`, `Hook`) and the questions a rule asks (`find`, `elements`).
- `src/source.rs`: which files are read, parsing, and the limit on nesting.
- `src/names.rs`: which calls make an element: Rune's names, imports, the tree's own functions.
- `src/helper.rs`: which functions only add calls to the element they are given, so that a call goes on with it.
- `src/types.rs`: which other names a tree gives the element's type: `type Ui = El;`, `use rune::El as Ui;`.
- `src/walk.rs`: from syntax to chains, following an element through variables and branches.
- `src/rules.rs`: what the rules share, and `unnamed-control`. Each other rule is a file in `src/rules/`, with its row in
  `RULES` and its fixtures in `tests/fixtures/rules/`.
- `tests/cli.rs`: runs the built binary on `tests/fixtures/`.
- `tests/stripped/`: takes every name out of an app and asks which controls the rules then find. A control of
  `tests/fixtures/controls` that isn't found is listed in `tests/cli.rs` with its reason. `examples/stripped.rs` does
  the same for any app.
- `scripts/scoreboard.sh`: compares the findings on mek's app with Rune's audit of it, drawn. `tests/scoreboard/` marks the
  copy that is drawn and compares; `examples/scoreboard.rs` runs it; `scripts/scoreboard/` goes into the copy.
- `mek/pull-request.js`: what [mek](https://github.com/tinkworks/mek) checks on a pull request, beside `ci.yml`.

## Next

In this order. The full plan and its done-when are in tinkworks/mek#471.

1. Read a tree's Rust files and list its builder chains, with `syn`. No files, or a file that can't be parsed, is
   exit code 2. Built.
2. The rules, each with a name, its WCAG criterion and a fixture that fails and one that passes. A site that is right on
   purpose carries `// a11y-ok(<rule>): <why>`. Built.
3. Method names as configuration, with Rune's as the default. Built.
4. `--base REV`: only what a change adds. Built.
5. A scoreboard against Rune's `Runtime::a11y_audit` on mek's app, with its rule names (`A11yAuditRule`): every finding here must be one there too, for the
   rules it has: `heading-without-level`, `decoration-not-hidden` and `missing-glyph` aren't among them. Built:
   `scripts/scoreboard.sh`.
6. `a11yLint()` in mek, then releases.

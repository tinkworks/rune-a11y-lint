# rune-a11y-lint

Finds accessibility mistakes in [Rune](https://github.com/anomalyco/rune) views from their source, without building the app.

**Status:** the reader and the first of the rules, `unnamed-control`. The plan is tinkworks/mek#471.

## Use

```bash
rune-a11y-lint app            # check every .rs file under app/
rune-a11y-lint app --chains   # list the builder chains it read, one a line
```

A finding is one line: `src/ui.rs:14:16: unnamed-control (WCAG 4.1.2): this button has no name: give it ...`. Code that
is only compiled for tests isn't checked.

| Rule | Finds | WCAG |
| --- | --- | --- |
| `unnamed-control` | a control (by its role, or because it is pressed) with no label and no text inside it, or only a blank one (after trimming); a function with several ways out is judged on each | 4.1.2 |

A place that is right on purpose carries `// a11y-ok(<rule>): <why>` on its first line or in the comment right above it.
Without a reason it stays a finding.

A rule reports only what it sees whole. A label that depends on a condition, a child that comes in as a parameter, a role
that isn't a literal: there it says nothing.

How much it misses: `cargo run --release --example stripped -- ROOT` takes every name, text and icon out of an app, in
memory, and asks which controls the rule then finds.

| App | Controls | Found without names | Findings as it is |
| --- | --- | --- | --- |
| mek's app, `275f095` | 81 | 70 | 0 |
| Rune's `examples`, `85ff08c` | 217 | 202 | 6 |
| Rune's `crates/rune/examples`, `85ff08c` | 44 | 44 | 8 |

A control here is a `.role()` with a control's role, or an `.on_press()`. The others are handed to a function that may
name them, or hold an element that came in as a parameter. Measured 2026-12-21 on an Apple M3 Max.

## What it will answer

A full accessibility check of a Rune app builds it, draws each scene and reads the AccessKit tree, so its answer
comes late. Many mistakes can be seen in the source, in the views' builder chains (`.key()`, `.role()`, `.label()`,
`.focusable()`, `.a11y_hidden()`). Still to come:

- a control that can't take focus, and something that takes focus but isn't a control;
- a keyed decoration that isn't hidden from assistive technology;
- a heading without a level;
- an image without a name;
- a glyph from a font that doesn't have it.

It won't replace the check of the rendered app, Rune's own `Runtime::a11y_audit`. It is meant to find most of those
mistakes before a merge, under the same rule names. It is not Rune's `rune-a11y` crate, which is the accessibility tree
itself. Whether this check belongs in Rune instead is asked in anomalyco/rune#10720 and anomalyco/rune#10721.

## The reader

The library reads the chains, and other tools for Rune can use it. `read(root, &Names::default())` gives a `Tree`:

- each **chain**: how it begins (a builder, a function of the tree, a variable, or out of sight), its calls in order,
  each argument with its place, its string literals and the elements in it, and the function around it. A call such as
  `.label("Save")` on something out of sight is listed too, with its start marked unknown;
- for an argument that is the name of a constant or a variable, the string literals that this may hold, with their places
  (`named`): `"Save"` of `text(SAVE)`. A parameter, a name that two constants share, a constant named by the path of
  its re-export and a string changed in place (`push_str`) give none;
- whether it goes into another element as it is (`used`), or is **handed on** to a function, a tuple or a struct, where
  more may happen to it. Then no rule reports it. A list in a variable is followed if it is only filled and given to
  `.children()`;
- what it stands **within**: `if` and its condition, `else`, a `match` arm, a loop, a closure and what that is given to;
- each **function**, method and closure held by a variable, with its parameters, whether it returns an element, and the
  chains it returns;
- `find(chain, "label")`: whether an element had a call `Always`, `Sometimes`, `Never`, or `Unknown`, followed through
  variables, branches and helper functions;
- **hooks**: the fields given a closure or a function of the tree, in a struct literal
  (`AppSpec { poll: Some(poll), .. }`) or by an assignment (`spec.poll = Some(poll)`). A field given anything else there
  is in **other hooks**, as out of sight (another crate's function, a name several functions share, a variable that
  holds no closure, a call) or as no function (a literal, `None`, a struct, array, tuple or range; an array or tuple may
  still hold functions). In neither list are fields set by a struct's base (`..base()`), by a destructuring assignment
  (`(s.a, s.b) = ..`) or by a method;
- **unread** macros: those whose arguments aren't Rust expressions. The command prints how many there are.

It knows names, not types: a builder is a function of Rune's by its name and import, a helper is a function of the tree
that returns `El`. It parses with `syn`, and no type of `syn` is in the interface. A file that doesn't parse is an error
that names it, and so is code nested more than 2,000 levels deep, which would overflow the parser's stack.

On mek's app (38 files, 15,865 lines, mek at `275f095`) it lists 1,584 chains; 8 begin out of sight, and 1 macro definition
is unread, which holds none. That takes 0.08 s: an Apple M3 Max, 2026-12-21, a release build,
`time rune-a11y-lint app`.

## Build

```bash
cargo build --release
```

## Exit codes

| Code | Means |
| --- | --- |
| 0 | Every view was read and no rule found anything (`--chains`: they were listed) |
| 1 | At least one finding |
| 2 | No answer: no `.rs` file, no view in them, or a file that can't be read or parsed. It names each |

## License

[FSL-1.1-ALv2](LICENSE-FSL.md)

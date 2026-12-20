# rune-a11y-lint

Finds accessibility mistakes in [Rune](https://github.com/anomalyco/rune) views from their source, without building the app.

**Status:** nothing is checked yet. The command exits with 2 and says so. The plan is tinkworks/mek#471.

## What it will answer

A full accessibility check of a Rune app builds it, draws each scene and reads the AccessKit tree, so its answer
comes late. Many mistakes can be seen in the source: rune-a11y-lint will read the views' builder chains (`.key()`,
`.role()`, `.label()`, `.focusable()`, `.a11y_hidden()`) and report:

- an interactive element without a role, a label and focus;
- a keyed decoration that isn't hidden from assistive technology;
- a heading without a level;
- an image without a name;
- something that takes focus but isn't a control;
- a glyph from a font that doesn't have it.

It won't replace the check of the rendered app, Rune's own `Runtime::a11y_audit`. It is meant to find most of those
mistakes before a merge, under the same rule names. It is not Rune's `rune-a11y` crate, which is the accessibility tree
itself. Whether this check belongs in Rune instead is asked in anomalyco/rune#10720 and anomalyco/rune#10721.

## Build

```bash
cargo build --release
```

## Exit codes

| Code | Means |
| --- | --- |
| 2 | No answer. Today, always, except for `--help` and `--version` |

## License

[FSL-1.1-ALv2](LICENSE-FSL.md)

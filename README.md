### :construction: Hyperspeedcube 2.0 is a work-in-progress :construction:

Hyperspeedcube is currently undergoing a major rewrite. See the [`v1` branch](https://github.com/HactarCE/Hyperspeedcube/tree/v1) for the stable version.

---

# [Hyperspeedcube] [![Release badge]][Release link]

[Dependencies badge]: https://deps.rs/repo/github/HactarCE/Hyperspeedcube/status.svg "Dependencies status"
[Release badge]: https://img.shields.io/github/v/release/HactarCE/Hyperspeedcube
[Release link]: https://github.com/HactarCE/Hyperspeedcube/releases/latest

<img src="https://raw.githubusercontent.com/HactarCE/Hyperspeedcube/main/crates/hyperspeedcube/resources/icon/hyperspeedcube.svg?sanitize=true" alt="Hyperspeedcube logo" width="150" align="right">

Hyperspeedcube is a modern, beginner-friendly 3D and 4D Rubik's cube simulator with thousands of puzzles, customizable mouse and keyboard controls, and a [domain-specific scripting language for creating new puzzles](https://dev.hypercubing.xyz/hsc/puzzle-dev/). It has been used to break numerous speedsolving records and is the software of choice in the [Hypercubing community](https://hypercubing.xyz/).

For more info, see [ajfarkas.dev/hyperspeedcube](https://ajfarkas.dev/hyperspeedcube/)

[Hyperspeedcube]: https://ajfarkas.dev/hyperspeedcube/

## Project structure

See [`crates/README.md`](crates/README.md).

## LLM policy

Hyperspeedcube is the pet project of me, Andrew Farkas. My views on LLMs are evolving, and are currently best captured by sixfold's ["There is a Wave on the Horizon"](https://sixfold-origami.com/articles/a-wave-on-the-horizon). Please read that before you judge. I am using Hyperspeedcube to learn how to swim.

That being said, the individual lines of code of Hyperspeedcube are currently and will continue to be almost entirely human-written. My use of LLMs on Hyperspeedcube is likely to be limited to refactoring, debugging, and brainstorming. Documentation, including all markdown files in this repository except `AGENTS.md` files, will always use my own words; users and future maintainers will never need to read LLM prose.

There is an abundance of low-quality vibe-coded puzzle simulators, and Hyperspeedcube will not be one of those.

## License & contributing

This project is licensed under [MIT](https://opensource.org/license/mit) OR [Apache v2.0](https://apache.org/licenses/LICENSE-2.0). If you create a derivative work that uses the Hyperspeedcube puzzle simulator as a major component, please prominently credit HactarCE / Andrew J. Farkas.

Hyperspeedcube is the product of the majority of my free time over the course of many years. I provide it free of charge to the Hypercubing community because I want puzzles to be accessible. If you want to make something using it, especially if you wish to monetize it, please contact me at <hello@ajfarkas.dev>. I legally cannot stop you from selling a derivative work using Hyperspeedcube, but it would be rude not to ask me first.

## Documentation

### Filter expressions

Filter expressions are used to select stickers and internal surfaces when defining piece filters.

- `R` = set of `R`-colored stickers
- `'center` = all surfaces on `'center` pieces
- `a & b` = intersection of sets `a` and `b`
- `a | b` = union of sets `a` and `b`
- `[a]` = all surfaces on pieces with _any_ sticker in `a` ("expand to touched")
- `{a}` = all surfaces on pieces whose stickers are _all_ in `a` ("restrict to covered")
- `(a)` = grouping
- `!a` = `~a` = complement of `a`
- `*` = all surfaces, including internal surfaces
- `$` = all sticker surfaces

The `~` and `!` operators bind tightest, then the `&` operator, then `|`. For example, `a | !b & c` is equivalent to `a | ((!b) & c)`.

Derived identities and useful constructs:

- `[a | b]` = `[a] | [b]`
- `*` = `{$}` = `{*}` = all surfaces
- `!*` = `[!*]` = no surfaces (empty set)
- `!$` = internal (non-sticker) surfaces
- `[$]` = `[*]` = pieces with at least one sticker
- `![$]` = `{!$}` = `{!*}` = pieces with no stickers
- `![a]` = `{!a}`

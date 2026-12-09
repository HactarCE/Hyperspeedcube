//! Operators and functions for operating on strings.

use ecow::{EcoString, eco_format};
use itertools::Itertools;

use crate::{Builtins, Error, ErrorExt, ListOf, Num, Result, Span, Spanned, Str, ValueData};

/// Adds the built-in operators and functions.
pub fn define_in(builtins: &mut Builtins<'_>) -> Result<()> {
    builtins.set_fns(hps_fns![
        // Concatenation
        ("++", |_, s1: Str, s2: Str| -> Str { s1 + s2 }),
        ("join", |_, strings: Vec<Str>| -> String {
            strings.into_iter().join("")
        }),
        ("join", |_, strings: Vec<Str>, sep: Str| -> String {
            strings.into_iter().join(&sep)
        }),
        // String conversion
        ("str", |_, arg: ValueData| -> Str { eco_format!("{arg}") }),
        ("repr", |_, arg: ValueData| -> Str {
            eco_format!("{arg:?}")
        }),
        ("parse_int", |_, (s, s_span): Str| -> Num {
            s.parse::<i64>().map(|i| i as Num).at(s_span)?
        }),
        // Case conversion
        ("upper", |_, s: Str| -> Str { s.to_uppercase() }),
        ("lower", |_, s: Str| -> Str { s.to_lowercase() }),
        ("snake", |_, s: Str| -> Str { s.replace(" ", "_") }),
        ("capital", |_, s: Str| -> Str {
            let first_char_len = s.chars().next().map(char::len_utf8).unwrap_or(0);
            (s[..first_char_len].to_uppercase() + &s[first_char_len..]).into()
        }),
        // Unicode
        ("chars", |ctx, s: Str| -> ListOf<Str> {
            s.chars().map(|c| (c.into(), ctx.caller_span)).collect_vec()
        }),
        ("ord", |_, (s, s_span): Str| -> Num {
            match s.chars().exactly_one() {
                Ok(c) => c as u32 as Num,
                Err(_) => {
                    return Err(Error::BadArgument {
                        value: ValueData::Str(s).repr(),
                        note: Some(
                            "string must have exactly one \
                             character (Unicode codepoint)"
                                .to_owned(),
                        ),
                    }
                    .at(s_span));
                }
            }
        }),
        ("chr", |_, (n, n_span): i64| -> Str {
            eco_format!("{}", int_to_char(n, n_span)?)
        }),
        // Search predicates
        ("contains", |_, haystack: Str, needle: Str| -> bool {
            haystack.contains(&*needle)
        }),
        ("starts_with", |_, haystack: Str, needle: Str| -> bool {
            haystack.starts_with(&*needle)
        }),
        ("ends_with", |_, haystack: Str, needle: Str| -> bool {
            haystack.ends_with(&*needle)
        }),
        // Other operations
        ("rev", |_, s: Str| -> Str {
            s.chars().rev().collect::<EcoString>()
        }),
        ("split", |ctx, s: Str, separator: Str| -> ListOf<&str> {
            s.split(&*separator)
                .map(|substr| (substr, ctx.caller_span))
                .collect()
        }),
        (
            "replace",
            |_, haystack: Str, needle: Str, replacement: Str| -> Str {
                haystack.replace(&needle, &replacement)
            }
        ),
        ("substr", |_, s: Str, start: usize, end: usize| -> Str {
            s.chars()
                .skip(start)
                .take(end.saturating_sub(start))
                .collect()
        }),
    ])?;

    // Regex functions
    builtins.set_fns(hps_fns![
        /// Splits `source` by every occurrence of the regex `regex`.
        ///
        /// See the [Rust regex
        /// docs](https://docs.rs/regex/latest/regex/#syntax) for supported
        /// features, and use [regex101](https://regex101.com/?flavor=rust) for
        /// testing.
        fn split_regex(ctx: EvalCtx, haystack: Str, regex: Spanned<Str>) -> ListOf<&str> {
            ctx.runtime
                .compile_regex(regex)?
                .split(&haystack)
                .map(|s| (s, ctx.caller_span))
                .collect_vec()
        }

        /// Returns whether `haystack` contains a match for the regex `regex`.
        ///
        /// See the [Rust regex
        /// docs](https://docs.rs/regex/latest/regex/#syntax) for supported
        /// features, and use [regex101](https://regex101.com/?flavor=rust) for
        /// testing.
        fn matches_regex(ctx: EvalCtx, haystack: Str, regex: Spanned<Str>) -> bool {
            ctx.runtime.compile_regex(regex)?.is_match(&haystack)
        }

        /// Replaces all occurrences of the regex `regex` in `haystack` with
        /// `replacement`.
        ///
        /// See the [Rust regex
        /// docs](https://docs.rs/regex/latest/regex/#syntax) for supported
        /// features, and use [regex101](https://regex101.com/?flavor=rust) for
        /// testing. In particular: `replacement` may use `$0` to refer to the
        /// whole capture, and `$1`, `$2`, etc. to refer to specific capture
        /// groups.
        fn replace_regex(
            ctx: EvalCtx,
            haystack: Str,
            regex: Spanned<Str>,
            replacement: Str,
        ) -> Str {
            ctx.runtime
                .compile_regex(regex)?
                .replace_all(&haystack, &*replacement)
                .into()
        }
    ])?;
    Ok(())
}

fn int_to_char(n: i64, n_span: Span) -> Result<char> {
    n.try_into()
        .ok()
        .and_then(char::from_u32)
        .ok_or(Error::User(eco_format!("invalid codepoint {n}")).at(n_span))
}

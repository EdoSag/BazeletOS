# 0013. Translation files in Fluent

- Status: Accepted
- Date: 2026-12-16, accepted 2026-12-30

## Context

The interface strings are compiled into `crates/i18n/src/messages.rs` as
one Rust `match` per language. That works while the authors are the only
translators, but nobody else can translate without editing Rust. Issue #14
asks for a file format before anyone else translates, and for the record to
say how plurals work and how names and numbers stay readable inside a
right-to-left sentence.

What the format has to handle, from the strings we already have and the
apps planned in `docs/PLAN.md`:

- **Hebrew first.** Hebrew is a first-class language, not a later
  translation. Its plural forms differ from English: one, two and other
  ("אפליקציה אחת", "שתי אפליקציות", "5 אפליקציות").
- **Values inside sentences.** Today `{name}` and `{time}` are replaced
  by hand in `tr_name` and `try_again_in`, and each caller must remember to
  isolate the value. A product name, a contact name or a phone number
  dropped into Hebrew without isolation is drawn with its parts reordered.
- **Untrusted text.** Contact names and message previews come from other
  people. Isolating them stops them from reordering the interface text
  around them (see `isolate_unknown` in `crates/i18n`).
- **Translators who are not programmers**, ideally through a web
  translation tool.

Formats considered:

- **Fluent** (`.ftl`, Project Fluent, used by Firefox). Plurals and other
  choices are written by the translator inside the message, using CLDR
  plural categories. Values (`{ $name }`) are wrapped in Unicode isolation
  marks by default. The Rust crates (`fluent-bundle`, `fluent-syntax`,
  `intl_pluralrules`) are Apache-2.0 OR MIT.
- **gettext** (`.po`). The best tool support of all. Plurals are one
  formula per language in the file header, and the English source string is
  the key, so fixing a typo in English breaks every translation of it. It
  has no idea of text direction; isolation stays manual.
- **JSON or TOML key-value files.** Simple, but plurals and placeholders
  would be our own invented rules, which translators and tools would not
  know.
- **Qt `.ts` and XLIFF.** Built for other toolkits and heavy XML; no
  reason to choose them here.

## Decision

**Interface strings are kept in Fluent files, one per language:**
`crates/i18n/locales/en/bazeletos.ftl` and
`crates/i18n/locales/he/bazeletos.ftl`. English is the source language.
Message ids are short, stable, kebab-case names (`enter-pin`,
`about-heading`) that do not change when the English wording does.

**The files are still compiled in.** `crates/i18n` reads them with
`include_str!` at build time, so the running system reads nothing from disk,
and a broken translation fails the tests in CI, not the phone. Loading
translations from disk at run time, for example for language packs or for
apps outside this repository, is a separate decision for later.

**Plurals use CLDR categories inside the message**, and every choice has a
default variant (`*[other]`), so a category that one version of the plural
data has and another lacks still shows a correct sentence:

```ftl
open-apps-count = { $count ->
    [one] אפליקציה אחת פתוחה
    [two] שתי אפליקציות פתוחות
   *[other] { $count } אפליקציות פתוחות
}
```

**Isolation is on, and is the library's job.** Fluent's default wraps
every value in FSI…PDI, the same marks as `isolate_unknown`. That covers
names and other text whose direction is unknown, including untrusted text.
A value with no strong letters, such as `1:05` or `+972-50-123-4567`, is
laid out left to right inside FSI under the Unicode bidi rules (UAX #9,
rules X5c and P3), so numbers come out right too. Where the code knows a
value is left to right, it may still wrap it with `isolate_ltr` before
passing it; nested isolation is harmless. Translators never type isolation
marks themselves.

**The API stays the same shape.** `Text` keeps its variants and `tr`
keeps working, mapping each variant to a message id. Formatting with values
goes through one function that takes named arguments, replacing the
hand-written `replace("{name}", …)` calls.

**Tests check the files**, as today's tests check the `match`:

- every message id in English exists in Hebrew and the reverse;
- each message uses the same variables in both languages;
- every message parses with no errors;
- every plural choice has a default variant.

## What was tested, and what was not

- Tested, in a scratch program outside this repository with
  `fluent-bundle` 0.16 and `intl_pluralrules` 7.0.2: Hebrew messages parse
  and format; `{ $name }` comes out wrapped in U+2068…U+2069; the plural
  choice above gives the "one" and "two" forms for 1 and 2 and the default
  for 3, 10, 20 and 100.
- Found while testing: `intl_pluralrules` 7.0.2 still puts 20 and 100 in
  Hebrew's old "many" category, which newer CLDR data no longer has for
  Hebrew. The required default variant is what keeps this harmless.
- Done on 2026-12-30: the strings moved to the two `.ftl` files, with the
  tests listed above; `cargo deny`, `cargo xtask check` and
  `cargo xtask e2e` pass.
- Not measured: build time and binary size.
- Not verified: translation tools. Weblate's documentation lists Fluent as
  supported since Weblate 4.8, but without plural support, so translators
  there would edit a plural choice as raw text. Pontoon, Mozilla's tool
  built for Fluent, was not checked. Choosing a tool is a later decision.

## Consequences

- Someone who is not a programmer can translate by editing one text file
  per language, and a web tool can be added later without changing the
  format.
- Isolation of values stops depending on every caller remembering it.
- New dependencies: `fluent-bundle` and the crates it pulls in, all
  Apache-2.0 OR MIT, which `deny.toml` already allows.
- English typos can be fixed without breaking translations, because ids
  are not the English text.
- Harder: Fluent is less widely known than gettext, and plural choices in
  a web tool may need hand editing (see above).
- The strings were moved into the two `.ftl` files on 2026-12-30, in the
  same pull request that accepted this record.

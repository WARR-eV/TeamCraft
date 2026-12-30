# Shared UI: working on the web UI and the desktop app together

TeamCraft has two user interfaces. The web UI renders server-side with
MiniJinja templates; the desktop app (Tauri) renders in the client from REST
JSON. They look and behave the same because of one rule: **one CSS, one
markup contract, two renderers**. Why it is built this way is recorded on
the research page [Sharing UI code between the web UI and the desktop
app](../research/shared-ui.md). This page covers the day-to-day work.

## Where does new UI code go?

| What you write                                                                      | Where                                                                                                                                                                                   |
|-------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| A colour, radius, spacing or density value                                          | a token in `shared/css/skins.css`                                                                                                                                                       |
| A component both apps show (badge, table, menu, panel …)                            | `shared/css/` plus its markup contract in `shared/README.md`; a MiniJinja macro (`templates/macros.html`) and a JS builder emit the same DOM                                             |
| A pure rule both apps need (a label, a number format, a glyph)                      | a function in `shared/js/` and, if the server renders it too, the Rust twin. Both are pinned to a vector in `shared/test-vectors/`                                                        |
| A widget that enhances markup (keyboard model, expand/collapse)                     | `shared/js/`. It takes elements and callbacks and never calls `fetch` or `invoke`                                                                                                       |
| Page layout, forms, sign-in, admin pages                                            | web only: `templates/`, `static/`                                                                                                                                                       |
| Shell, workspace, check-out, local files, Tauri commands                            | desktop only: `desktop/ui/`                                                                                                                                                             |

## Design rules

* **Tokens only:** no literal colours outside `shared/css/skins.css`; every
  component reads the tokens (`--surface`, `--text-muted`, `--primary`,
  `--st-<state>-fg/-bg/-bd`, …). Tokens are opaque `#rrggbb`; the unit tests
  `skins_meet_contrast` and `dark_token_blocks_identical` check the WCAG
  contrast and that the two dark blocks match.
* **Density by tokens:** sizes of controls, rows and body text come from
  `--ctl-h`, `--ctl-h-sm`, `--row-h`, `--fs-body` and `--lh-body`; the web UI
  uses the defaults, the desktop app `data-density="compact"`. No
  app-specific copies of these tokens.
* No gradients, glow, texture, glass or uppercase labels in components; only
  the distribution skins' `--glow` / `--pattern` behind the page use them.
* One filled (primary) button per view; the rest is secondary, ghost or in a
  *More* menu.
* State is colour **and** a glyph (✓ released, ○ in review, ◐ in work,
  × rejected, – obsolete, △ check needed), never colour alone.
* Check both schemes: the screenshot workflow captures every web page in
  light (`NAME.png`) and dark (`NAME-dark.png`), the desktop app as well
  (`desktop-*.png`, `desktop-*-dark.png`).

## Translated UI: adding a message or a language

User-facing text of the web header, the web flash messages and the desktop
*Settings* dialog comes from the message catalogs in `shared/i18n/` (#379;
more views follow). The web UI uses the language saved on the account, else
the browser's `Accept-Language` (`src/web/messages.rs`); a handler words its
flash message with `tr(ctx.lang, "flash.area.what", &[("name", &value)])`:

* **A message:** add an ID (`area.what`, e.g. `settings.updates`) with the
  English sentence to `shared/i18n/en.json`, then the same ID to every other
  catalog (a missing one falls back to English). Use whole sentences with
  named placeholders – `"{count} files"` – never pieces glued together;
  plural forms as `{ "one": "…", "other": "…" }`, chosen by `count`. In a
  template: `{{ t("area.what", count=n) }}`; in desktop JavaScript:
  `t("area.what", { count: n })` from `/static/shared/js/i18n.js`.
  Markup inside a sentence is a value, and every fixed piece of it has its own
  `|safe` (values stay escaped; a test checks it):
  `link=('<a href="/items">'|safe ~ t("area.link") ~ '</a>'|safe)`.
* **A language:** copy `en.json` to `<code>.json` and translate the values
  (keep IDs and placeholders); add the code to `LANGUAGES` in `src/i18n.rs`
  and `shared/js/i18n.js`, its CLDR plural rule to `plural_category`, the
  file to the `CATALOGS` table and `language.<code>` (its own name) to every
  catalog.
* **An error message** of a service or handler stays an English `AppError`:
  logs, the audit log, the command line and MCP read it that way. Add an ID
  `msg.area.what` to `en.json` whose text is the message with `{name}` for
  each value, and the German sentence to `de.json`. The pages, the API (by
  `Accept-Language`) and the desktop app match the English sentence against
  these templates (`i18n::error_message`, `errorMessage` in
  `shared/js/i18n.js`). A value named `{t_…}` is a word looked up in the IDs
  `term.*` (a state, a field name), `{r_…}` is a message of its own (a
  reason). A sentence without a template stays English; the tests fail when
  a template no longer is a message of `src/`.
* User data (item names, comments, file names), audit records, API field
  names and error codes are never translated.

**Numbers and dates** (#477) follow the page's language (`<html lang>`):

* In a template use the filters `num`, `fixed`, `sig`, `filesize`, `dt`,
  `day`, `dec` (a value that already is a number) and `list_sep()` between
  numbers in a list. A macro passes `lang` to `dt` and `day`.
* The value of a form field takes `raw_num` (or the plain value): it is read
  back with a point. A test fails for a localizing filter in `value="{{ … }}"`.
* In JavaScript use `shared/js/format.js`; classic scripts use
  `TeamCraftLocale` of `shared/js/locale.js`. Never for input values or
  request bodies.
* The server's rules are in `src/i18n.rs` (`decimal`, `date_format`), pinned
  with the JavaScript side by the `de` cases of
  `shared/test-vectors/format.json`. A new language adds its rules to both.

The guard tests `src/i18n.rs` (`catalogs_match_english`,
`every_id_used_exists_in_english`), `src/web/messages.rs`
(`every_message_id_of_the_web_ui_is_in_every_catalog`) and
`scripts/shared-i18n.test.mjs` fail
for an ID that is not in `en.json`, a catalog with an unknown ID or other
placeholders, and an unknown plural category. Tests render in English.

## What CI checks

| Check                                                                                                               | Fails when                                                                                       |
|---------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------|
| `scripts/check-desktop-modules.mjs`                                                                                 | a desktop module or `static/app.js` declares a name a `shared/js` module exports, or an import does not resolve |
| `scripts/shared-vectors.test.mjs` and `src/ui_vectors.rs`                                                           | the JS or the Rust side of a rule disagrees with `shared/test-vectors/*.json`                    |
| `assets::tests::shared_css_classes_are_not_redefined`                                                               | an app stylesheet starts a rule with a class that `shared/css/` styles                           |
| `assets::tests::no_new_component_styled_in_both_apps`                                                               | `static/style.css` and `desktop/ui/app.css` both style a class that `STYLED_TWICE` does not list, or a listed class is no longer styled twice |
| `assets::tests::shared_components_use_no_literal_colours`, `css_tokens_are_defined`                                 | a shared stylesheet uses a literal colour or an undeclared token                                 |
| `assets::tests::shared_files_are_served`, `shared_ui_files_are_mirrored`, `shared_files_carry_spdx_header`          | the server, the desktop copy or the licence header is out of step with `shared/`                |

Run them locally:

```sh
cargo test --lib -- ui_vectors assets::
node scripts/check-desktop-modules.mjs
node scripts/shared-vectors.test.mjs
```

The module check reads LF and CRLF line ends alike, so it also runs on a
Windows checkout; `scripts/check-desktop-modules.test.mjs` tests the check
itself on a small tree with both.

## Changing a shared rule

1. Change or add the case in `shared/test-vectors/<rule>.json`.
2. Run both test commands above. Both fail until both sides follow.
3. Fix `shared/js/<module>.js` and the Rust twin (`templates.rs` filters,
   `util.rs`, `domain::state_glyph`, `assistant::render_markdown`).

Leave out cases whose answer depends on the platform, for example exact
rounding ties (`0.125` to two places): Rust and JavaScript round them
differently, and no user reads the difference.

## Moving a component into `shared/css/`

1. Move its rules from `static/style.css` and `desktop/ui/app.css` into a
   stylesheet in `shared/css/` (with the SPDX header), and link that
   stylesheet in `templates/base.html` and `desktop/ui/index.html`.
2. Remove its classes from `STYLED_TWICE` in `src/assets.rs`.
3. Write its markup contract into `shared/README.md`, and make the macro
   and the desktop builder emit exactly that markup.
4. Put screenshots of both apps, before and after, into the pull request.

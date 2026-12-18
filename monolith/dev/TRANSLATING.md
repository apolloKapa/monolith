# Translating Monolith

Monolith's words live in one file a language: `shell/i18n/<code>.json`. Each entry maps the
English words, exactly as the code has them, to that language:

```json
{
 "_meta": { "name": "German", "native": "Deutsch", "note": "…" },
 "Settings": "Einstellungen",
 "Feels like {}°": "Gefühlt {}°",
 "Skip the tour": "Tour überspringen"
}
```

* The English is the key. Nothing in the code has to change for a translation.
* An empty or missing entry is shown in English. Nothing is ever blank, and no key is ever shown.
* `{}` is where a value goes (a number, a name). Keep the same number of `{}` as the English.
  Their order is the order of the values, so a sentence can't move them around yet.
* Keep names as they are: Monolith, Hyprland, niri, mango, Wayland, Flatpak, AppImage, Steam,
  Bluetooth, Wi-Fi, CPU, GPU. Keep key names too: Super, Ctrl, Alt, Shift, Enter, Esc.
* Keep it short and plain, the way the desktop already speaks in your language (GNOME, KDE or
  Windows wording). Space is tight in the bar, the menus and the Settings rows.

The language is picked in **Settings → General → Language**, or on the welcome's Language step.
"System language" follows `LC_ALL`, `LC_MESSAGES` or `LANG`, and falls back to English. A change
shows at once: everything is drawn again in the new language.

## Checking a language

```sh
python3 tools/i18n_check.py        # every language: how much is done, missing, problems
python3 tools/i18n_check.py de     # German in full: each missing entry and each problem
cargo test i18n                    # (in native/bar) the same checks, as tests
```

A problem is any of these:

* an entry that `en.json` doesn't have
* a translation whose `{}` count differs from the English
* a translation more than three times as long as the English (it will likely be cut off)

## After changing the code

New words in the code show up with `python3 tools/i18n_check.py --extract`.
`python3 tools/i18n_check.py --sync` writes them into `en.json` and gives every other catalogue
the new entries, empty. Then translate the empty ones.

In the code, a word that's shown goes through `crate::i18n::tr`. Painter's text calls already do
that, so a literal like `p.text_k(pm, "Settings", …)` is translated on its own. A sentence with
values uses `crate::i18n::trf("Feels like {}°", &[&t])`, never `format!`. Words a sentence is
made of (`"minutes"`) are translated when they're in the catalogue.

## Adding a language

1. Copy `en.json` to `<code>.json`, using the code your locale uses: `fi`, `pt-BR`, `zh-TW`.
2. Set `_meta.name` (its name in English) and `_meta.native` (its own name). Empty every value.
3. Add it to `LANGS` in `native/bar/src/i18n.rs`, and to `LANGUAGES` in `native/bar/src/prefs.rs`.
4. Translate, then run the checks.

## How the first translations were made, and what's known

The 15 catalogues besides English were first written by machine translation on this computer
(a local model, nothing sent anywhere). They were then spot-checked and corrected where it showed.
Russian (added in 8.0.6, asked for in #59) was machine translated too. None of them is checked by native speakers yet. Corrections from people who speak a language are
very welcome: a pull request changing `shell/i18n/<code>.json` is all it takes.

Known limits:

* **Plurals** are English-style (one/other). Languages with more forms (Polish, Czech, Ukrainian, Russian,
  Romanian) read "5 minut"/"2 minuty" one way for all numbers. Per-language plural rules are the
  next step.
* **Dates and numbers** come from the shell's own formats. Weekday and month names are
  translated. The order of day, month and year stays as set in the Clock settings.
* **Right-to-left** languages would need the layouts mirrored. The catalogue and lookup already
  work for them; the drawing doesn't yet.
* **Chinese, Japanese and Korean** need a font with those characters installed. Monolith finds one
  by itself, for example Noto Sans CJK. Their lines break between characters.

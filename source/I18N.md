# PandaMart language settings

The mod includes 13 language catalogs. It follows your game or system language by default. To choose a language, add one line to `phonemod.ini` beside the mod and restart the game.

```ini
LARP_PANDAMART_LANG=es-MX
```

Available tags are `de-DE`, `en-US`, `es-ES`, `es-MX`, `fr-FR`, `it-IT`, `ko-KR`, `pl-PL`, `pt-BR`, `pt-PT`, `ru-RU`, `zh-CN` and `zh-TW`. Delete the line or use `auto` to follow the game again.

Check the `phonemod: language` line in `phonemod.log` to see which catalog loaded. Some product names, descriptions and prompts still appear in English. Fonts for Chinese or Korean must be available on your system.

## Selection order

1. `LARP_PANDAMART_LANG`
2. `PHONEMOD_LANG`
3. `LARP_GAME_LANGUAGE`
4. The Windows user locale or the first available Linux locale from `LC_ALL`, `LC_MESSAGES`, `LANG`

For each setting, the process environment takes precedence over the matching INI entry. Blank values, `auto` and `system` skip to the next setting. Unsupported languages use English.

## Translating a line

The built-in tables live in [crates/larp-i18n/lang](crates/larp-i18n/lang). To change a few lines locally, create `lang/<tag>.tsv` beside the mod, using the exact catalog tag. Save as UTF-8 with one English key and its translation per line, separated by one tab. An entry in `lang/es-MX.tsv` could read

```text
Buy	Comprar
```

Keep numbered placeholders such as `{0}` and `{1}` exactly once per occurrence in the original, in any order. Preserve plural forms separated by `|`. A line beginning with `#` is a comment. In the translation, use `\n` for a line break. Files larger than 1 MiB and malformed rows are ignored. For duplicate keys the last valid row wins. Restart the game to reload.

For source changes run `cargo test -p larp-i18n` from the workspace root. Treat English labels as stable keys for the shop. Translate them at display time so sorting, purchase checks and saved IDs stay unchanged.

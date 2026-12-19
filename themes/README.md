# Appearance profiles and startup

Each theme is a local `theme.toml` file. Built-in profiles are in dark, light-red, light-green and light-teal. Copy custom-example to a new folder to create a company profile. These profiles change appearance only; they do not select hardware or imply supplier endorsement or runtime compatibility.

Launch examples:

```text
procerion.exe --theme light-teal
procerion.exe --theme-file "C:\CompanyTheme\theme.toml"
procerion.exe --nosplash
```

Settings → Theme → Load theme definition loads and remembers a custom profile. Reload active definition applies edited definitions and reloads their images. Selecting a built-in theme returns to that profile. Existing projects and credentials are unaffected. An invalid custom definition falls back to a usable built-in profile at startup and reports the loading error in Settings. A failed reload retains the last valid appearance.

Schema 1 fields: `schema_version`, `name`, `base`, `[palette]` and `[branding]`. Base can be dark, light, light-red, light-green or light-teal (the older names abb, wago and phoenix-contact are still read as light-red, light-green and light-teal). Palette values use opaque #RRGGBB. Optional entries: header, toolbar, panel, editor, accent, brand, muted, text, border, selection, wire, error, warning, info, success, type_color and on_accent. Unspecified colors come from the base profile. Keep text, state colors and selection legible against your backgrounds.

Branding fields: company, product, subtitle, logo and splash_image. Logo and splash_image are optional PNG/BMP paths relative to the theme folder, e.g. assets/logo.png. The paths must stay inside that folder. Assets are capped at 8 MiB and 4096 x 4096 pixels and decoded textures are resized to a bounded display size. Missing or unreadable assets use the company-text / Procerion industrial-image fallback. Supply logos and images you want to distribute with your own profile. No supplier logos are bundled.

The splash uses the active profile and displays actual template discovery/image-preparation progress. It closes when the workspace is ready, with no artificial wait. --nosplash bypasses it; the Start page still shows Loading templates and real progress while its worker runs. Opening an existing project remains available. Reload replaces the active loading channel, so an older result cannot overwrite a newer request. Image failures leave placeholders; discovery failures are surfaced on Start. CLI preview captures skip the splash unless the debug-only --preview-splash option is supplied.

# Third-Party Licenses & Attributions

`mango-shell` bundles customized theme assets in [`dotfiles/`](dotfiles/) and automatically installs upstream base icon packs during setup (`install.sh`). Both upstream projects are open-source and permit modification and redistribution under their respective copyleft / share-alike licenses:

## 1. Colloid GTK Theme (`GPL-3.0`)
- **Upstream:** [vinceliuice/Colloid-gtk-theme](https://github.com/vinceliuice/Colloid-gtk-theme)
- **Author / Copyright:** Vince Liu (`vinceliuice`)
- **License:** GNU General Public License v3.0 ([GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html))
- **Included Paths:**
  - `dotfiles/themes/Colloid-Grey-Dark-Nord`
  - `dotfiles/gtk-4.0/colloid-grey-nord`
- **Modifications:** Configured as the `Colloid-Grey-Dark-Nord` dark/grey Nord variant paired with `mango-shell`'s dynamic wallpaper accent token integration (`gtk-4.0/mango-wallpaper-colors.css`).

## 2. Colloid Icon Theme (`GPL-3.0`)
- **Upstream:** [vinceliuice/Colloid-icon-theme](https://github.com/vinceliuice/Colloid-icon-theme)
- **Author / Copyright:** Vince Liu (`vinceliuice`)
- **License:** GNU General Public License v3.0 ([GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html))
- **Usage in `mango-shell`:**
  - `install.sh` clones and installs the upstream `Colloid-Nord` base icon theme into `~/.local/share/icons/Colloid-Nord*`.
  - `dotfiles/icons/Colloid-Nord-Yaru-Blue/index.theme` derives from `Colloid-Nord` and links standard icon contexts (`actions`, `categories`, `devices`, `emblems`, `mimetypes`, `status`, `apps/symbolic`, `places/symbolic`) via `scripts/restore-theme.sh`.

## 3. Ubuntu Yaru Icon Theme (`CC BY-SA 4.0`)
- **Upstream:** [ubuntu/yaru](https://github.com/ubuntu/yaru)
- **Author / Copyright:** Canonical Ltd. / Ubuntu Yaru Team
- **License:** Creative Commons Attribution-ShareAlike 4.0 International ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)) for icon assets (`*.svg` / `*.png`)
- **Included Path:** `dotfiles/icons/Colloid-Nord-Yaru-Blue` (`16x16`, `24x24`, `32x32`, `48x48`, `256x256` & `@2x` `places` icons, plus matching `apps/22` and `apps/scalable` file-manager / app icons)
- **Modifications:** Combined Yaru Blue Dark `places` folder artwork with `Colloid-Nord` theme inheritance, added an adapted matching `file-manager` / Nautilus icon, and added optional runtime folder-tab accent tinting in `mango-shell-rs`. All adapted Yaru icon derivatives remain shared under CC BY-SA 4.0 terms.

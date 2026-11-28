# MStudio

Desktop media studio to organize, process and capture media. Built with Tauri 2, Rust and Vue 3.

[![CI](https://img.shields.io/github/actions/workflow/status/Modest-Human-Brands/mstudio/integrate.yml?branch=develop&label=CI&style=flat-square)](https://github.com/Modest-Human-Brands/mstudio/actions/workflows/integrate.yml)
[![License: MIT](https://img.shields.io/github/license/Modest-Human-Brands/mstudio?style=flat-square)](LICENSE)

## Status

MStudio is being rebuilt, and features return in small releases; see [TODO.md](TODO.md).

So far you can add folders and browse their photos in a grid. The library is saved between launches. Videos and HEIC photos are listed without thumbnails. Scanning only reads your files: nothing is moved, changed or deleted.

Hidden and system folders and folder links are skipped. Online-only cloud files are listed but not downloaded.

The previous app (live streaming, bulk watermarking and USB token signing) is in the Git history at tag `v0.4.6`.

## Requirements

- [Bun](https://bun.sh) 1.4.4 (see `packageManager` in `package.json`)
- Node.js `^22.18.0 || ^24.11.0 || >=26.0.0`
- Rust 1.98.1 or later
- The [Tauri system prerequisites](https://tauri.app/start/prerequisites/) for your operating system
- [Gitleaks](https://github.com/gitleaks/gitleaks) (optional, scans for secrets before each commit)

On Ubuntu, CI installs these packages:

```bash
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
```

Development has been checked on Windows only.

## Quick start

```bash
git clone https://github.com/Modest-Human-Brands/mstudio.git
cd mstudio
bun install
bun run tauri:dev
```

## Commands

| Command                           | Purpose                                        |
| :-------------------------------- | :--------------------------------------------- |
| `bun run tauri:dev`               | Run the desktop app with live reload           |
| `bun run tauri:build`             | Build the app and its installers               |
| `bun run tauri build --no-bundle` | Build the app without installers               |
| `bun run dev`                     | Run only the web interface in a browser        |
| `bun run build`                   | Build the web interface into `dist/`           |
| `bun run preview`                 | Preview the built web interface                |
| `bun run vp check`                | Check formatting, lint and types               |
| `bun run vp check --fix`          | Fix what can be fixed automatically            |
| `bun run vp test run`             | Run the tests once                             |
| `bun run test:unit`               | Run the tests and watch for changes            |
| `bun run lint`                    | Lint and apply fixes                           |
| `bun run format`                  | Format `src/`                                  |
| `bun run detect`                  | Scan the Git history for secrets with Gitleaks |
| `bun run clean`                   | Delete the Rust build output                   |

Android is not set up yet.

## Project layout

| Path         | Contents                       |
| :----------- | :----------------------------- |
| `src/`       | Vue interface                  |
| `src-tauri/` | Rust app and desktop settings  |
| `public/`    | Static files for the interface |
| `.github/`   | CI and release workflows       |

Run the Rust tests with `cargo test` inside `src-tauri/`, after one `bun run build`.

The library index is `library.db` in the app data folder; thumbnails are cached in the app cache folder. The interface can load files only from that thumbnail folder.

The Content Security Policy is in `src-tauri/tauri.conf.json`. A feature that loads a new kind of content needs the policy updated. Test it in a built app, not only in `tauri:dev`.

## Contributing

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org). Git hooks check the message, and before each commit they check the staged files and scan them for secrets if Gitleaks is installed.

## Releases

1. Push to `develop`. CI checks and tests the code and builds the app on Windows, Linux and macOS.
2. When CI passes, it opens or updates a `ci(release): update version` pull request with the new version and changelog.
3. Merge that pull request into `develop`.
4. Fast-forward `main` to `develop`. The release workflow runs only when the newest commit on `main` contains `ci(release):`.
5. The workflow creates a draft release, builds and signs the Windows installers, and publishes the release if the update file (`latest.json`) was uploaded. If a step fails, the release stays a draft.

Only Windows is released for now.

### Updater signing key

Releases need a signing key so installed apps can verify updates. The release workflow stops while the public key is empty.

1. Create a key outside the repository and choose a password:

   ```bash
   bun run tauri signer generate -w "$HOME/.tauri/mstudio.key"
   ```

2. Back up the private key and password. Never commit them. Without them, installed apps cannot receive further updates.
3. Put the contents of `mstudio.key.pub` in `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`.
4. In the GitHub repository's Actions secrets, set `TAURI_SIGNING_PRIVATE_KEY` to the private key file's contents and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password.

The updater key does not code-sign the Windows installers, so expect Windows security warnings.

## License

[MIT](LICENSE) © 2024 Shirsendu Bairagi
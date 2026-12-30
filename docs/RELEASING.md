# Releasing

`.github/workflows/release.yml` does all the building. You push a tag; it
tests and packages on four runners and publishes one release with exactly four
files. A version with a hyphen (`0.1.0-rc.1`) becomes a **pre-release**.

## Before tagging

1. `version` in `Cargo.toml` is the version you are releasing (run
   `cargo build` afterwards so `Cargo.lock` follows).
2. If dependencies changed, regenerate the notices:

   ```bash
   cargo install cargo-about --locked --features cli
   ```

   ```bash
   cargo about generate --fail about.hbs -o THIRD_PARTY_LICENSES.txt
   ```

3. The pre-release check is green. Every pull request and every push to `main`
   or a `release/**` branch builds, tests and smoke-tests all four platforms
   without publishing. For any other branch, use **Actions → Release → Run
   workflow** and leave *publish* unticked.
4. The *Audit* check is green. It also runs once a week. For a new advisory,
   update the crate; if nothing fixes it, list it in `.cargo/audit.toml` with
   its reason.
5. The [manual checklist](TESTING.md#by-hand-before-a-stable-release) for a
   stable release.

## Make the checks block a merge

The checks run by themselves, but GitHub still lets a failing pull request be
merged until a rule says otherwise. Set it once, in the repository's
**Settings → Rules → Rulesets → New ruleset → New branch ruleset**: set
*Enforcement status* to *Active*, target the default branch, tick **Require
status checks to pass** and add `All checks passed`.

The rule also rejects a direct push of a commit that has not passed, such as the
last command below: push a branch and open a pull request instead.

## From your own copy of the files

For files in a plain folder that is not a clone of this repository. These
commands keep the repository's history and put your files on top. Run them in
the folder that holds the files.

```bash
git init -b main
```

```bash
git remote add origin https://github.com/Bigm-1405/dicom_to_excel-Rust-edition.git
```

```bash
git fetch origin main
```

```bash
git reset --soft origin/main
```

```bash
git add -A
```

```bash
git commit -m "DICOM to Excel, Rust edition"
```

```bash
git push -u origin main
```

## Publish a pre-release

From a clean checkout of the commit to release:

```bash
git tag -a v0.1.0-rc.9 -m "v0.1.0-rc.9"
```

```bash
git push origin v0.1.0-rc.9
```

Follow it under **Actions → Release**. The tag must equal `v` + the version in
`Cargo.toml`, or the run stops at once.

Without a tag: **Actions → Release → Run workflow**, tick *publish*. GitHub
offers this button only once the workflow file is on the default branch.

## If something fails

- A build job failed for a passing reason (runner, network): **Re-run failed
  jobs**. Publishing is safe to repeat: it reuses the draft, replaces files of
  the same name and refuses to touch a published stable release.
- The code must change: do not move a pushed tag. Raise the version
  (`0.1.0-rc.9`), commit and tag again.
- A file in the release is not one of the four: the publish step stops before
  the release leaves draft. Delete the stray file, then re-run it.

## What each download is

| File | Built on | How |
|---|---|---|
| `…-x86_64-pc-windows-msvc.exe` | `windows-2025` | MSVC, static C runtime, icon and manifest from `build.rs` |
| `…-x86_64.AppImage` | `ubuntu-24.04` | cargo-zigbuild against glibc 2.28, pinned `appimagetool` and runtime |
| `…-aarch64-apple-darwin.zip` | `macos-26` | app bundle, ad-hoc signature, macOS 11+ |
| `…-x86_64-apple-darwin.zip` | `macos-26-intel` | app bundle, ad-hoc signature, macOS 11+ |

Build the AppImage by hand on Linux x86_64:

```bash
python3 -m venv .zig && .zig/bin/pip install --require-hashes -r packaging/linux/requirements-zigbuild.txt
```

```bash
PATH="$PWD/.zig/bin:$PATH" cargo zigbuild --locked --release --target x86_64-unknown-linux-gnu.2.28
```

```bash
packaging/linux/build-appimage.sh target/x86_64-unknown-linux-gnu/release/dicom_to_excel dist/dicom_to_excel-x86_64.AppImage
```

## Signing (not done)

Downloads are unsigned apart from the ad-hoc signature macOS needs to run arm64
code. Removing the warnings takes a paid Apple Developer ID plus notarization,
and a Windows code-signing certificate. Store any such secret only in GitHub's
encrypted secrets, never in the repository.

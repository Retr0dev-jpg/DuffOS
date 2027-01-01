# Releases

**Code:** `.github/workflows/release.yml`, `scripts/apps-commit.txt`, `packaging/`, `xtask/src/dist.rs`

A release is made from a tag: GitHub builds the tagged commit, tests it and publishes the files. Nothing is published
from anybody's own computer, except an update, which its owner signs.

## What a release contains

| File | What it is |
|---|---|
| `DuffOS-<version>.iso` | the [ISO image](iso-image.md) |
| `DuffOS-<version>-vmware.zip` | the virtual machine for [VMware](../guide/vmware.md), with a `README.txt` |
| `DuffOS-<version>-qemu.zip` | the disk image, `run.ps1` and `run.sh`, which start it in QEMU, and a `README.txt` |
| `SHA256SUMS.txt` | the SHA-256 sums of the three |

`cargo xtask dist` makes the same in `build/dist/`, with the two packages as folders (the CI packs them), and:

* `DuffOS-<version>.dsu`, the file that an installed DuffOS is updated with. **The workflow neither keeps nor publishes
  it**: it is worth something only when it is signed, and the key never goes to the CI.
* `DuffOS-<version>.cer`, the certificate, if you build it signed for [Secure Boot](../SECURE-BOOT.md).

The texts and the scripts in the packages come from `packaging/`.

## Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`), here and in `DuffOS-Apps`. The kernel, its log and the names
   of the files take it from there. In `DuffOS-Apps` put it into the table of the `README.md` too: `cargo test` there
   compares the two.
2. Write `packaging/release-notes.md`, the text on the page of the release. `@VERSION@` in it becomes the version.
3. Write the commit of the programs that you tested with into `scripts/apps-commit.txt`, and push that commit to their
   `main`. This prints it:

   ```
   git -C "../DuffOS Apps" rev-parse HEAD
   ```

4. Run `cargo xtask dist` once. It stops if a program that is published by itself has changed and still has a version
   that was published before: give it a higher one.
5. Commit, push to `main`, and wait until the [CI](ci.md) has passed.
6. Tag the commit and push the tag:

   ```
   git tag v<version>
   git push origin v<version>
   ```

`release.yml` then checks that the tag names the version in `Cargo.toml`, runs the CI for the tagged commit, compares
the sums, and publishes the files that this run built and tested.

When the version is out, name its tag in `SYSTEM` in `.github/workflows/release.yml` of `DuffOS-Apps`:
[single programs](../sdk/releases.md) are built against that version.

If you wait in step 5, the scenarios are not run a second time
([when they count](ci.md#scenarios-that-have-passed-already)). If the tag comes too early, or the `main` of the programs
was at another commit, the release runs them itself and takes about an hour longer.

## The update

If the version is to reach installed systems as an update, its owner signs the `.dsu` on their own computer and adds it
to the release by hand, with a new `SHA256SUMS.txt`: see [Signing an update](keys.md#signing-an-update). DuffOS 0.6.0
and older know no updates and are installed anew from an image.

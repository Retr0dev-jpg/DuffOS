# Releases and CI

## What a release contains

| File | What it is |
|------|------------|
| `DuffOS-<version>.iso` | the [ISO image](iso-image.md) |
| `DuffOS-<version>-vmware.zip` | the virtual machine that `cargo xtask vmware` writes, with a `README.txt` |
| `DuffOS-<version>-qemu.zip` | the disk image with `run.ps1` and `run.sh`, which find QEMU and its firmware and start it the way `cargo xtask run` does, and a `README.txt` |
| `SHA256SUMS.txt` | the SHA-256 checksums of the three |

`cargo xtask dist` builds the same files in `build/dist/`, the two packages
as folders, and one more that no release has yet: `DuffOS-<version>.dsu`, the
file that an installed DuffOS is updated with. It is worth something only when
it is signed with a key that DuffOS knows, and there is none so far (see [Keys
of whoever publishes DuffOS](keys.md)). If the kernel
is signed for Secure Boot, the certificate is there as well, as
`DuffOS-<version>.cer`. The texts and the scripts in them come from `packaging/`.
Packing the folders is left to the CI, which uses `zip`; that way the build
tool needs no code for an archive format.


## Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`). The kernel, its
   log and the names of the release files take it from there.
2. Write the commit of the programs that the version is made with into
   `scripts/apps-commit.txt`: the one it was tested with, which has to be
   pushed to their repository. This prints it:

   ```
   git -C "../DuffOS Apps" rev-parse HEAD
   ```
3. Commit, push, and wait for the CI.
4. Tag the commit here with the version and push the tag:

   ```
   git tag v0.7.0
   git push origin v0.7.0
   ```

`.github/workflows/release.yml` then checks that the tag names the version
in `Cargo.toml`, runs the CI for the tagged commit, and publishes a
GitHub release with the files that this run built and tested. The CI of a
tag fetches the programs that step 2 named and says so in its log, with a
notice if their `main` has gone on since.

The scenarios run once per commit. If the CI of step 3 passed
them for the tagged commit, with the programs that step 2 named, the
release does not run them again (`scripts/scenarios-passed.sh` looks for
that run and says what it found); the Linux job runs as always, and
builds and starts the files that are published. If there is no such run
(the tag was pushed before the CI had passed, or the programs' `main` was
another commit at the time), the release runs them too.

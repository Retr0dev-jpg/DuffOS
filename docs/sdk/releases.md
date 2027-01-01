# Releasing a program

**Code:** `DuffOS-Apps/.github/workflows/release.yml`, `DuffOS-Apps/published.txt`, `DuffOS-Apps/xtask/src/main.rs`

The repository `DuffOS-Apps` releases single programs: one
[release](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases) is one program in one version, and the file to download
is its package. Tag, release and package carry the id and the version of the program: `clock-2.2.0`,
`clock-2.2.0.duff`.

## What can be released

* A program that can be packed: it has a window, or says `prompt: "yes"`.
* Not a program of the system. Those come with every image, and the Installer refuses a package with the id of one.
* A version that was never published with something else in it. `published.txt` lists what was published, and `pack` and
  `release` refuse to use such a number again. Raise the version instead.

Clock and Peek have been released. Those packages (Clock up to 2.1.0, Peek up to 0.6.0) are from before 0.7.0. Packages
that are built today do not run on DuffOS 0.6.0, and no package from the page of the releases was installed on a
machine yet.

## Steps

1. Set the version in the `Cargo.toml` of the program, and in the table of the `README.md`.
2. Commit and push.
3. Tag the commit and push the tag:

   ```
   git tag clock-2.2.0
   git push origin clock-2.2.0
   ```

4. When the release is out, add its line to `published.txt`. `cargo xtask release` has printed it, and
   `cargo xtask published <file>` says it again.

The workflow builds the tagged commit against the version of the system that its variable `SYSTEM` names (now
`v0.7.0`). It runs the tests and lints of the tool, then `cargo xtask release <id>-<version>`, and publishes the package
with its SHA-256 checksum and a text that is made from the note of the program. It stops if no program says that id and
version of itself.

To see what a tag would publish, start the workflow by hand with the name of a release (Actions, "Release of a
program", "Run workflow"). It builds the package, keeps it with the run for 14 days, and publishes nothing.

## Signing

The workflow does not sign: a key belongs neither into the repository nor into its secrets. To publish a signed
package, run the command yourself and replace the package, its checksum and its text on the page of the release:

```
DUFFOS_SIGNING_KEY=<file of the key> cargo xtask release clock-2.2.0
```

Make the checksum after signing, because signing changes the file. See [packages](packages.md) and
[keys](../building/keys.md). None of the packages released so far is signed.

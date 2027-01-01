# Keys of whoever publishes DuffOS

This section is for the owner of the project, and for whoever publishes a
DuffOS of their own. Who only uses DuffOS, or builds it for a computer of their
own, needs none of it, but for the key for Secure Boot at the end.

**DuffOS has one key, since version 0.7.0**, in short `72ae d129 90d1 ad9f`. Its public half
is in the source, `OF_DUFFOS` in `crates/pack/src/keys.rs`; the secret one only its owner
has. A spare one is still to be made. So this is how DuffOS behaves:

* A package that is signed with it is by DuffOS. One that somebody else has signed is by "somebody unknown" until the user
  trusts its maker, and one that nobody has signed
  is said to be that. All of them can be installed. (None was signed with it so far.)
* Only an update that is signed with it is taken. A maker whom the user trusts does not count for this:
  whoever makes programs does not make DuffOS.
* The same goes for a catalogue, if somebody gives DuffOS the address of one. It has
  none of its own yet.
* A DuffOS that somebody builds with an empty list takes no update and no catalogue at all: "This DuffOS knows no
  maker of updates yet."

## Making the two keys

There are to be two, the main key and a spare. They have the same name in the source,
and are worth the same. What makes the spare a spare is that it is somewhere
else.

1. Do this on your own computer, never on one that builds for everybody, and
   with a folder that is not kept by Git. `keygen` refuses the folders of
   DuffOS and every other one that Git keeps.

   ```
   cargo xtask keygen <folder>/duffos-main.key
   cargo xtask keygen <other folder>/duffos-spare.key
   ```

   It asks for a passphrase of 12 characters or more, twice. Take another one
   for the spare. What is typed does not show on the screen; in the PowerShell of Windows
   there are stars instead.
2. For each of the two it prints a piece of source with the public half. Both
   pieces go into `OF_DUFFOS` in `crates/pack/src/keys.rs`.
3. The test `an_ordinary_build_knows_the_maker_of_duffos_and_nobody_else` in
   `crates/pack/src/keys/tests.rs` names the keys there are, so that none comes in
   unnoticed: it changes with them.
4. Commit the change of the source, and nothing else. Publish a version with it
   in the usual way. **The first one, 0.7.0, has to be installed from its image**: a
   DuffOS from before knows no key, so it takes no update. The versions
   after it can come as an update, and the spare key with one of them.

| What | Who may see it | Where it belongs |
|---|---|---|
| `duffos-main.key`, `duffos-spare.key` | nobody but you | not in a repository, not in the secrets, the logs or the files of the CI, not in a mail or a chat, not in a folder that goes to a cloud by itself. The two are not to be kept in the same place |
| the two passphrases | nobody but you | in a program for passwords or on paper, not beside the file they open |
| the public halves | everybody | in the source |

**Keep a copy of each file and each passphrase** on another medium, in another
place. Nobody can bring back a file that is gone or a passphrase that is
forgotten, not even you. Try once whether the copy can be opened: `cargo xtask
sign <some package> --key <the copy>` asks for the passphrase and says if it is
wrong.

## Signing a release

1. Have the CI build the release as always. What it builds is signed by nobody,
   and it has to stay like that: **the key never goes to the CI**, for whoever
   can change a workflow could read it there.
2. Fetch `DuffOS-<version>.dsu` to your own computer, or build it there from
   the tagged commit (`cargo xtask update-file`), and sign it:

   ```
   cargo xtask sign DuffOS-<version>.dsu --key <folder>/duffos-main.key
   ```

   It asks for the passphrase and says as whom it has signed: "as DuffOS". If it
   says that the key is none of those in the source, it is not one that a DuffOS
   believes.
3. Take the update on a computer or a virtual machine with the version before,
   and see that it comes up.
4. Publish the signed file, and a `SHA256SUMS.txt` that was made after it was
   signed. Do not publish one that nobody has signed: nobody could take it.

The same with packages: `cargo xtask sign <file>.duff --key ...`, or `cargo
xtask pack` in `DuffOS Apps`, which signs what it packs if `DUFFOS_SIGNING_KEY`
names the key. A sum beside a package (`.sha256`) is made after the signature,
which changes the file.

`.github/` does not do any of this yet. Today its workflow for a release
neither keeps nor publishes the `.dsu`.

## A catalogue on the network

*Programs and Updates* can ask one address what there is: a **catalogue**, a
signed text with the newest DuffOS and the newest version of every program.
**There is no such address yet**, so DuffOS asks nobody. When there is to be one:

1. Put the packages (`.duff`) and the signed update (`.dsu`) into one folder, or
   into folders in it, with names that have no blanks. Then

   ```
   cargo xtask catalogue <folder> --key <folder>/duffos-main.key
   ```

   writes `catalogue.txt` and `catalogue.sig` there. It takes the newest version
   of each, and refuses what no computer could use: a damaged package, two files
   of one version, a program with the id of one of DuffOS, a program that needs
   what is not there.
2. Do it anew with every change, on a computer whose clock is right: whoever has
   seen a catalogue refuses every older one, so that nobody can keep the newer
   versions from him by showing him an old list.
3. The folder goes to any web server as it is. The signature of the catalogue
   vouches for the packages in it, by their sums, so a package there need not be
   signed itself; one that is signed still only replaces a program of the same
   maker. (On GitHub the files of a release have no folders, so all of them would
   have to lie side by side. That was not tried: there is no release yet that
   has a catalogue.)
4. The address of the folder is the value `system/update/source` of the
   registry. Until a DuffOS brings one along, `reg set system/update/source =
   https://...` sets it by hand. Where a DuffOS would have it from the beginning,
   `source()` in `sdk/src/catalogue.rs`, is one line that nobody has written.

## When a key is lost or somebody else has it

* **The main key is lost, or somebody has it, or may have it**: make a new main
  key. In `OF_DUFFOS` the old entry stays and gets `kinds: &[]`, so that it
  counts for nothing any more, and the new one goes beside it with the same
  name. Sign an update of this source with the spare, and publish it.
* **Never take the old entry out.** On the computers of the users the programs
  that were signed with the old key are recorded as those of that key. Only
  because it has the name of the others may the new one replace them.
* **The spare is lost**: make a new one, put it into the source and publish
  that as an update that the main key signs.
* **Both are lost**: no DuffOS that is out there will ever take an update
  again. Everybody has to install a new version from its image.
* **Somebody has a key and its passphrase**: until a computer has taken the
  update that switches the old key off, whoever has it can make updates and
  packages for it that are believed. There is no other way to call a key back,
  so say it publicly and at once.

A signature says who made a file, not that it is good. And it does not protect
the images: whoever fetches the ISO image has only the sum on the page it comes
from.

## The key for Secure Boot

It is another key, for another thing: with it the firmware of a computer knows
the kernel and the boot manager. The project gives out nothing that is signed
like that, and need not: a certificate of the project would have to be put into
the firmware by everybody on their own, and with it everything that the project
signs could start there. Who wants Secure Boot makes a key of their own and
builds DuffOS with it. [docs/SECURE-BOOT.md](../SECURE-BOOT.md) goes through
all of it, from the key to the setup of the firmware; in short:

```
openssl req -x509 -newkey rsa:2048 -sha256 -days 7300 \
    -subj "/CN=Anna's key for Secure Boot" -keyout secure-boot.key -out secure-boot.crt
openssl pkey -in secure-boot.key | cargo xtask iso --sign-key - --sign-cert secure-boot.crt
```

* `secure-boot.key` is secret, like the two above, and the same is true for
  where it must not go. `cargo xtask` refuses a key that lies in a folder kept
  by Git. `secure-boot.crt` is for everybody.
* The variables `DUFFOS_SECURE_BOOT_KEY` and `DUFFOS_SECURE_BOOT_CERT` name the
  two files where the options do not. In this way the file must have no
  passphrase; the way through the standard input has the passphrase asked for
  by OpenSSL, and leaves no open key on a disk.
* If `DUFFOS_SIGNING_KEY` is set at the same time, `dist` and `update-file`
  want its passphrase from the same input, where there is none any more. Sign
  the `.dsu` afterwards, with `cargo xtask sign`.
* If this key is lost, make another one and put its certificate into the
  firmware as well; what is installed goes on starting. If somebody else has
  it, take its certificate out of the firmware.
* Whoever has Secure Boot on with a key of their own cannot use an update of
  the project: the firmware would refuse its kernel, and the computer would go
  back to the version before. Their updates are those they build themselves,
  with their own key for Secure Boot and the public half of their own signing
  key in `OF_DUFFOS`.
* The firmware checks the kernel and the boot manager with it, and nothing
  else: not the programs, not the settings, not the options of a start.

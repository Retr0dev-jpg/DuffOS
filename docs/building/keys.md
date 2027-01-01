# Keys of whoever publishes DuffOS

**Code:** `crates/pack/src/keys.rs`, `crates/pack/src/sign.rs`, `xtask/src/signing.rs`, `xtask/src/catalogue.rs`, `sdk/src/catalogue.rs`

This page is for the owner of the project, and for you if you publish a DuffOS of your own. If you only use DuffOS or
build it for yourself, you need none of it.

**DuffOS has one key since version 0.7.0**, in short `72ae d129 90d1 ad9f`. Its public half is in `OF_DUFFOS` in
`crates/pack/src/keys.rs`; only the owner has the secret half. A second one, the spare, is still to come.

## What the key decides

| File | Signed with the key of DuffOS | Signed by somebody else | Not signed |
|---|---|---|---|
| package (`.duff`) | is by DuffOS | is by "somebody unknown", until the user trusts that maker; can be installed | can be installed, and the Installer says so |
| update (`.dsu`) | is taken | is refused, also if the user trusts the maker | is refused |
| catalogue | is used | is refused | is refused |

A DuffOS that is built with an empty `OF_DUFFOS` takes no update and no catalogue at all. A signature says who made a
file, not that it is good. It does not protect the images: for those there is only the sum on the page of the release.

## Signing an update

The owner does this on their own computer. **The key never goes to the CI**: whoever can change a workflow could read it
there.

1. Build the update from the tagged commit: `cargo xtask update-file`.
2. Sign it. The command asks for the passphrase and says as whom it has signed, "as DuffOS":

   ```
   cargo xtask sign build/DuffOS-<version>.dsu --key <folder>/duffos-main.key
   ```

   If it says that the key is none of those in `crates/pack/src/keys.rs`, no DuffOS will take the file.
3. Take the update on a computer or a virtual machine with the version before, and see that it comes up.
4. Publish the signed file, and a `SHA256SUMS.txt` that was made after signing, because signing changes the file.

A package is signed in the same way, or by `cargo xtask pack` in `DuffOS Apps` if the variable `DUFFOS_SIGNING_KEY`
names the key.

## Making a key

The spare is made like this, and so is the first key of a DuffOS of your own. The spare is worth the same as the main
key; what makes it a spare is that it is kept somewhere else.

1. On your own computer, in a folder that Git does not keep (`keygen` refuses the others):

   ```
   cargo xtask keygen <folder>/duffos-spare.key
   ```

   It asks twice for a passphrase of 12 characters or more. Take another one for each key.
2. It prints a piece of source with the public half. Put it into `OF_DUFFOS` beside the one that is there, with the same
   name.
3. Change the test `an_ordinary_build_knows_the_maker_of_duffos_and_nobody_else` in `crates/pack/src/keys/tests.rs`. It
   names the keys, so that none comes in unnoticed.
4. Commit this change by itself, and publish a version with it. The spare can come with an update that the main key
   signs. A first key cannot: a DuffOS that knows no key has to be installed anew from an image.

**Where they belong:**

* The files of the keys and their passphrases are for nobody but you: not in a repository, the CI, a mail, a chat, or a
  folder that goes to a cloud by itself. Keep the two keys in different places, and no passphrase beside its file.
* Keep a copy of each file and each passphrase on another medium in another place. Nobody can bring them back. Try once
  whether the copy opens: sign some package with it.

`tests/keys/test-maker.key` is public and signs only for tests: an ordinary build does not believe it.

## When a key is lost or stolen

Until there is a spare, **losing the one key means that no installed DuffOS ever takes an update again**. Everybody would
have to install a new version from its image.

* **The main key is lost, or somebody else may have it:** make a new one and put it beside the old one in `OF_DUFFOS`,
  with the same name. Give the old entry `kinds: &[]`, so that it counts for nothing. Sign an update with the spare and
  publish it.
* **Never take the old entry out.** Installed programs are recorded as those of the old key. Only through the name that
  both have may the new key replace them.
* **The spare is lost:** make another and publish it with an update that the main key signs.
* **Somebody has a key and its passphrase:** they can make updates that are believed, on every computer that has not yet
  taken the one that switches the key off. A key cannot be called back in another way, so say it publicly and at once.

## A catalogue on the network

[*Programs and Updates*](../guide/updates.md) can ask one address what is new. What lies there is a **catalogue**: a
signed text with the newest DuffOS and the newest version of every program. **DuffOS has no such address built in**, so
it asks nobody. To offer one:

1. Put the packages and the signed update into one folder, or folders in it, with names without blanks. Then

   ```
   cargo xtask catalogue <folder> --key <folder of the key>/duffos-main.key
   ```

   writes `catalogue.txt` and `catalogue.sig` there. It refuses what no computer could use, such as a damaged package or
   two files of one version.
2. Do it again after every change, on a computer whose clock is right. Whoever has seen a catalogue refuses every older
   one, so that nobody can hide new versions behind an old list.
3. Put the folder on any web server as it is. The catalogue has the sums of the packages, so these need not be signed
   themselves.
4. The address of the folder goes into the registry of each DuffOS:
   `reg set system/update/source = https://...`. To have a DuffOS bring one along, change `source()` in
   `sdk/src/catalogue.rs`.

## The key for Secure Boot

That is another key, for the firmware of a computer: [Secure Boot with a key of your own](../SECURE-BOOT.md). The project
publishes nothing that is signed with one. Two things concern both keys:

* If the key for Secure Boot comes through the standard input (`--sign-key -`), the passphrase for `DUFFOS_SIGNING_KEY`
  cannot be read from there any more. Build without that variable, and sign the `.dsu` afterwards.
* Whoever has Secure Boot on with their own key cannot use an update of the project: the firmware refuses its kernel, and
  the computer goes back to the version before. They build their own updates, with their own public key in `OF_DUFFOS`.

# Programs and Updates

**Code:** `DuffOS-Apps/update/`, `crates/catalogue/`, `crates/pack/src/system.rs`, `crates/pack/src/keys.rs`, `crates/registry/src/updates.rs`, `kernel/src/versions.rs`

*Programs and Updates*, the last program in the Menu, brings a new version of DuffOS (page *Updates*) and fetches programs
(page *Programs*). Ctrl+Tab changes the page.

**No web address for updates is built in**, so DuffOS asks nobody by itself. Until there is one, new versions come as files.

## Installing a new version from a file

A new version is one file, `DuffOS-<version>.dsu`, of some 30 MB.

1. Open the file in the File Explorer, drop it on the window, or press **From a file...**.
2. Read what the window says: the version, its date, who signed it, and whether an older version has to make room.
3. Press **Install**. With [users](users.md) an administrator has to agree. You can go on working meanwhile; *Cancel* stops
   it, and nothing of it stays.
4. Press **Restart now**, or *Later*.

The next start tries the new version. If it does not get to the desktop, the computer goes back to the version you had by
itself (see [Starting an installed system](starting.md)). Your files, settings and installed programs stay.

* **Only an update that is signed with the key of DuffOS is taken**, `72ae d129 90d1 ad9f`. There is no way around it, and a
  maker whom you trust for packages does not count.
* **Secure Boot:** the window warns you if the computer may refuse the new version. See
  [Secure Boot with a key of your own](../SECURE-BOOT.md).
* A system that runs from an image or a medium cannot be updated here: write the new image. Programs can be installed on it.
* **No update between two published versions was ever taken**; it was tried only with versions made for tests, in QEMU.

At the prompt:

```
/System/Apps/update.app /Home/DuffOS-0.8.0.dsu
```

This does the same without a question. If the version before has to go, or nobody has signed the new one for Secure Boot, it
does nothing unless you add `-f`.

## Going back

**Go back...** uses the version before again from the next start on. The one you have stays on the disk, so you can change
your mind the same way; until the restart, *Keep this version* takes it back. Only one earlier version is kept.

To start the version before only once, see [The next start](starting.md#the-next-start).

## With a catalogue

A catalogue is a signed list of the newest DuffOS and of programs, in a folder on a web server. If somebody gives you the
address of such a folder, set it at the prompt. With users, type `admin` before it:

```
reg set system/update/source = https://...
```

* **Updates** then says whether there is a later DuffOS, and *Install* fetches it.
* **Programs** lists every program with its version and its state; type to search. *Install* and *Update now* are for the
  marked program, *Update all* for all that have a newer version. The question shows what the program wants to do and which
  other programs come with it.
* **Look for new versions once a day** is off until you tick it. The computer then tells you once about each new version,
  and installs nothing by itself. `/System/Apps/update.app --check` at the prompt looks at once.

A catalogue has to be signed with the key of DuffOS too, and one that is older than the last one is refused. A program from
another maker never replaces one that you have installed.

How to make a catalogue is in [Keys of whoever publishes DuffOS](../building/keys.md#a-catalogue-on-the-network).

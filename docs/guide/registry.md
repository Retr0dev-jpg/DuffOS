# The registry

**Code:** `DuffOS-Apps/regedit/`, `crates/registry/`, `kernel/src/registry.rs`, `crates/shell/src/commands/reg.rs`

The registry holds the settings of the system and of the programs. Usually you change them in [Settings](settings.md). Use the
Registry Editor, in the Menu, or `reg` at the prompt for the few that have no page there, and in scripts.

A **key** is a path of names, such as `system/desktop/colour`. Its **value** is a text, a number, yes or no, or a list
(`[a, b, c]`). A change takes effect at once, unless the tables below say otherwise.

## At the prompt

```
/> reg system/taskbar
system/taskbar/date = no
/> reg set system/desktop/colour = Sage
/> reg rm system/desktop/colour
/> reg set system/keyboard/other layouts = [us, de]
/> reg set system/programs/peek = /samples/peek.app
```

`reg` shows only what is stored. If you remove a key, its default holds again. The last line puts the sample program Peek into the Menu.

## In the Registry Editor

![The Registry Editor: the folders of the registry, the values of the network with their defaults, and the chosen value below](../pictures/registry-editor.png)

At the left are the folders, at the right the values. Settings that are not stored are grey and marked *default*.

| To | Do this |
|----|---------|
| change a value | choose it, change it below, and press **Save** or Enter; **Cancel** or Escape takes your change back |
| make a value | **New value**, then a line such as `width = 24`; it goes into the chosen folder |
| remove a value | Delete, or **Delete**; it asks first |
| search keys and values | Ctrl+F; Escape empties the field |

## The branches

| Branch | What it holds | Who can use it |
|--------|---------------|----------------|
| `system/...` | the settings of the computer, the programs of the Menu, what is installed | every program reads it, except what is about the firewall; programs of the system write, and with [users](users.md) only for an administrator |
| `types/...` | which program opens an ending: `types/txt/program = notepad` | every program reads it; programs of the system write |
| `apps/<name>/...` | what a program keeps for itself; goes when you uninstall it | that program and those of the system |
| `user/...` | what you allow programs (`user/permissions/...`); with users, also your own settings | programs of the system |
| `secret/...` | secrets of the system. `secret/bluetooth` has the keys of paired devices | programs of the system; `secret/bluetooth` only the system itself |

With users, each has their own `types`, `user` and `apps`. Your own settings have the name they have in `system`: `user/desktop/colour` goes
before `system/desktop/colour`. [Settings](settings.md#with-several-users) lists which settings are your own.

The branches are text files in `/System/Registry`: `system.txt`, `types.txt`, `user.txt`, `secret.txt` and `apps/<name>.txt`. With users,
[each has a folder for theirs](users.md#where-the-files-are). If a line or a file is damaged, the system ignores it, writes a line to the log and uses the
defaults.

**`secret.txt` is not encrypted.** No program can open it, but whoever takes the disk out can read it. An
[encrypted disk](encrypted-disk.md) prevents that. An administrator can delete the file; then you pair every Bluetooth device again.

## The settings

The keys of the network are in [The network](network.md).

| Key | Values | Default |
|-----|--------|---------|
| `system/mouse/speed`, `system/touchpad/speed` | `1` (slow) to `9` (fast) | `5` |
| `system/mouse/left-handed` | `yes`, `no`: the two buttons change places | `no` |
| `system/touchpad/tap to click`, `natural scrolling`, `ignore while typing` | `yes`, `no` | `yes` |
| `system/bluetooth/on` | `yes`, `no` | `yes` |
| `system/power/power button` | `shut down`, `nothing` | `shut down` |
| `system/power/lid` | `shut down`, `nothing` | `nothing` |
| `system/power/processor` | `saving`, `balanced`, `fast` | `balanced` |
| `system/power/brightness` | `0` to `100`, or `automatic` (as the firmware has it) | `automatic` |
| `system/power/battery percentage` | `yes`, `no`: beside the sign in the taskbar | `no` |
| `system/sound/volume`, `volume headphones` | `0` to `100` | `60` |
| `system/sound/muted` | `yes`, `no` | `no` |
| `system/sound/output` | `automatic`, or the name that Settings shows | `automatic` |
| `system/storage/open removable disks` | `yes`, `no`: open a disk when you plug it in | `yes` |
| `system/memory/swap` | `yes`, `no`: use [swap](swap.md), from the next start on | `yes` |
| `system/appearance/theme` | `light`, `dark` | `light` |
| `system/language` | `en`, `it` | `en` |
| `system/keyboard/layout` | for example `us`, `it`, `de` | `us` |
| `user/security/lock after` | minutes until the screen locks, `0` for never, `1440` at most; only with users | `10` |

`system/display/scale` is kept and handed to programs, but nothing uses it yet.

## Updates, backup and camera

With users, each has their own backup keys, under `user/backup/`; those below are for the backup of everybody.

| Key | What it holds | Default |
|-----|---------------|---------|
| `system/update/source` | the web address of the folder with the catalogue of [updates](updates.md); no window sets it | none: DuffOS does not look |
| `system/update/check` | `yes`, `no`: look for new versions once a day | `no` |
| `system/backup/target` | the volume for the [backups](backup.md), such as `/Volumes/STICK` | no backup |
| `system/backup/every` | `day`, `week`, `month`, `never` | `day` |
| `system/backup/folders` | a list of folders | the home folder |
| `system/backup/name` | what the computer is called among the backups | its name |
| `apps/camera/camera`, `size`, `mirror` | the camera used last, the size of its picture (`640x480`), and whether the window shows it as a mirror does | the first one, about that size, `yes` |

## Printers

The page *Printers* of Settings writes these keys. Printers have numbers from 1 to 50.

| Key | What it holds |
|-----|---------------|
| `system/printers/default` | the number of the standard printer; `0` or nothing is *Save as PDF* |
| `system/printers/paper` | `A4`, `A5`, `Letter` or `Legal` |
| `system/printers/<number>/name`, `address` | its name and [address](printing.md#a-printer-on-the-network); on a cable `usb:03f0:1234:MXL0123456` (maker, model, serial number) |
| `system/printers/<number>/language` | `pwg`, `urf`, `postscript`, `pcl` or `pdf` |
| `system/printers/<number>/colour`, `both sides`, `pdf` | `yes`, `no`: what the printer can do |

## What the system writes by itself

You need not change these. Where the files of the system lie is in [File Explorer](file-explorer.md#what-is-where-on-the-disk).

| Key | What it holds |
|-----|---------------|
| `system/first start` | what the guide of [the first start](installing.md) still has to ask: `everything` or `user` |
| `system/clock/hardware` | `local` if another system, such as Windows, keeps the clock of the computer on local time |
| `system/clock/ahead` | how far that clock is ahead of universal time: `+01:00` |
| `system/installed/<name>/...` | the installed programs |
| `system/left/<id>` | a program that was removed and has left files in `AppData` |

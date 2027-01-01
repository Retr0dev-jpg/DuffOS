# Decisions: programs, packages and the shell

**Code:** `crates/pack/`, `crates/registry/`, `crates/shell/`, `crates/explorer/`, `crates/archive/`, `crates/calc/`, `kernel/src/apps.rs`, `kernel/src/registry.rs`, `DuffOS-Apps/installer/`, `DuffOS-Apps/files/`, `DuffOS-Apps/notepad/`, `DuffOS-Apps/pdf-viewer/`

The choices about programs, packages, files and the Command Prompt, each with its question and what follows from it.
How to use them is in [Programs](../guide/programs.md) and [Command Prompt](../guide/command-prompt.md).

## Programs and the registry

### A program is known by what its file says

**Question:** Where are the name, the picture and the kinds of files of a program?

**Choice:** In a note inside its file, and not in a list of the kernel. Only the programs of the system are a fixed
list, which no key of the registry can replace.

**What follows:** The system can start its own programs whatever the registry holds. The build refuses an image in
which the two disagree.

### The registry holds only what was set

**Question:** What is in the registry on a new system?

**Choice:** Almost nothing: a value that is missing means the default in the code. The kinds of files are done the
same way, in `crates/registry`.

**What follows:** A later version can change a default, and an empty or lost registry works.

### The registry is text and is never corrected

**Question:** In what form are settings kept, and what about a wrong value?

**Choice:** As text files, one for each branch, written beside the old one and then put in its place. A value that
cannot be used stays as it was written; the kernel takes the default and says so in the log.

**What follows:** You can read and repair settings with Notepad or `echo`.

### Changes are noticed by counting

**Question:** How does a program learn that a setting or a folder changed?

**Choice:** It asks whether a count has moved; the File Explorer does so twice a second. Nobody subscribes.

**What follows:** Nothing has to be cleaned up when a program dies, and no program has to tell another one anything.

### What can be tested alone is a library

**Question:** Where does the logic of a program belong?

**Choice:** In a crate without a window and without the kernel, such as `crates/player` or `crates/calc`. The program
around it draws and passes on keys.

**What follows:** What decides about data and strangers is tested on the build machine.

## Packages

### A package is simple and not compressed

**Question:** What is in a `.duff` file?

**Choice:** A short description, a list of files with their SHA-256 sums, signatures if there are any, and the files.
Packages are small, and a decompressor would be more code that has to be trusted.

**What follows:** Name and version come from the program itself, so a package says nothing twice. The Installer
refuses one that disagrees with its program.

### One crate installs, with a journal

**Question:** What if the power fails during an installation?

**Choice:** `crates/pack` writes a journal first and removes it as the last step. Whoever finds a journal undoes
everything: the kernel at the start, or the Installer.

**What follows:** There is never half a program. The tests cut the installation off after every step, and the undoing
too.

### The Installer asks in its window

**Question:** How is the user asked about a package?

**Choice:** The whole window is the question, with the facts below it. A panel would have covered them.

**What follows:** The box for an icon on the desktop is part of the same question, and only for a new program. An icon
that was deleted does not come back with an update.

### Uninstalling is in Settings

**Question:** Where is a program taken off, and what goes?

**Choice:** In Settings, where one looks for what is on the system, or with `uninstall`. Its folder, its line in the
Menu, its keys and its kinds of files go.

**What follows:** The Installer is not in the Menu: a package opens it. A copy that is running goes on until it is
closed.

### What was made by hand is left alone

**Question:** May a package take the place of something that no installation made?

**Choice:** No. A Menu entry made with `reg set`, a folder in `/Apps` of unknown origin and the ids of the system's
programs are named in the refusal.

**What follows:** The user removes such a thing first.

### A published number is used up

**Question:** May a package change without a new version?

**Choice:** Not once it was published. `published.txt` in the repository of the programs lists those numbers, and the
tools refuse to use one again for something else.

**What follows:** Every change after a release needs a new version.

## Files

### Name and content must agree

**Question:** What decides what a file is?

**Choice:** The ending of its name says it, and the content has to fit: text is valid UTF-8 without zero bytes, a
program has the note of DuffOS, a package its first bytes.

**What follows:** If they disagree, nothing is opened or started, and *Open with* is no way around it.

### Nothing is replaced by pasting

**Question:** What if the name is taken?

**Choice:** A copy gets " - copy" added to its name, and a thing that is moved stays where it was. The window says
why.

**What follows:** Pasting never loses a file.

### The search is a filter

**Question:** How far does the search of the File Explorer look?

**Choice:** Only at the names in the folder that is shown, which is what the box says.

**What follows:** To look in folders below, use `find` at the prompt.

### Notepad stops at 1 MB

**Question:** How large may a text be?

**Choice:** 1 MB, because it is kept in memory with the history of its changes.

**What follows:** A wrong click on a huge file uses up no memory; a sentence says why it is not opened.

## The Recycle Bin

### Delete does not ask

**Question:** When is the user asked before something is deleted?

**Choice:** Only when it is gone for good: with Shift, in the bin itself, and where the bin takes nothing. The rest
can be undone.

**What follows:** A new place that deletes for good has to ask.

### The bin is made of folders, without a list

**Question:** How is kept what was deleted, and from where?

**Choice:** Each thing is moved into a numbered folder in `/System/Recycle`, with a small record beside it. A list
would have to agree with the folders after every power cut.

**What follows:** Deleting takes the same short time for any size and almost no room. The bin works only for the disk
it is on.

### Reading the bin changes nothing

**Question:** Who removes leftovers from the bin?

**Choice:** Only the Desktop, once, when it starts. Another reader might take away the folder that somebody is just
filling.

**What follows:** A program that lists the bin must not tidy it.

### The system never empties the bin

**Question:** Is there a limit of size or days?

**Choice:** No. What the user deleted is the user's until the user says otherwise.

**What follows:** The bin can fill the disk.

### Programs and the system do not go to the bin

**Question:** Can something under `/System` or `/Apps` be deleted into the bin?

**Choice:** No. An installed program in the bin would still be in the Menu, with nothing to start.

**What follows:** *Uninstall* is the way to remove a program.

## The Command Prompt

### The language is that of `sh`

**Question:** Which language does the prompt speak?

**Choice:** That of `sh`, with the options that the commands have elsewhere. A nicer one would be known to nobody.

**What follows:** What is written about `sh` holds here. The tests compare with `dash` and the programs of GNU.

### One shell, also in the kernel

**Question:** What does one type at if no program can be started?

**Choice:** At the same prompt, which the kernel carries whole. A smaller one for emergencies would be a second shell
with ways of its own.

**What follows:** The kernel is larger for it. What needs much code or reads what strangers send, such as `curl`, is a
program that the prompt starts.

### Commands run one by one, programs together

**Question:** What runs at the same time in a pipeline?

**Choice:** Programs do, with a pipe of the system between them. Commands of the prompt run one after the other,
because there is one shell, and their output waits in memory.

**What follows:** Between commands there is a limit of 16 MiB, and the prompt says when it is reached.

### `rm` is for good

**Question:** Does `rm` use the Recycle Bin?

**Choice:** No, for a script that makes room must get that room. At the prompt `rm -r` asks; in a script or with `-f`
it does not.

**What follows:** There is no way back after `rm`.

### Ctrl+C copies or cancels

**Question:** Which of its two meanings has Ctrl+C?

**Choice:** It copies if text is selected, and otherwise cancels the line or stops the program.

**What follows:** Both habits keep working.

### Messages are translated, results are not

**Question:** What does a command print in Italian?

**Choice:** Its messages are Italian. What `ls`, `wc` or `reg` find is the same in every language.

**What follows:** A script does the same on every computer, as long as it looks at `$?` and not at the words.

## Single programs

### Archive has three faces

**Question:** How do the File Explorer, the prompt and the user get the same archives?

**Choice:** One program does it all, with a window to look inside, a small one for the work, and text at the prompt.

**What follows:** The File Explorer goes on working meanwhile.

### An archive is not believed

**Question:** What if an archive is made to do harm?

**Choice:** Its size is counted before the first file is written, names that lead elsewhere are left out, and nothing
goes into the folders of the system.

**What follows:** Such an archive is not unpacked, or not wholly.

### PDF pages are drawn in a thread that may fall

**Question:** What if a document asks for more memory than there is?

**Choice:** The drawing is the work of others and takes memory for granted, so it runs in a thread with a limit, whose
end is not the end of the program.

**What follows:** A page has one minute. If part of it could not be shown, a line says so, because whoever reads a
contract has to know.

### The Calculator counts in decimal

**Question:** Why does it not use the numbers of the processor?

**Choice:** People write decimal numbers, and 0.1 should be 0.1.

**What follows:** It is slower by far, and nobody notices.

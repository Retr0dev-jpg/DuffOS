# The languages of DuffOS

DuffOS is written in English: the text in the source is the text, and also what
its translation is found by. Every other language is a folder here, named by its
tag (`it`, `pt-br`), and a folder of the same name in the repository of the
programs, for the texts that are only in their sources. Adding one needs no
code.

On the volume the two are one folder, `/System/Languages/<tag>`; where both have
a file of the same name, the lines of both are in it. The language in use is the
one that `system/language` in the registry names: `reg set system/language = it`
at the prompt. The desktop reads `common.txt` and `system.txt`, a program
`common.txt` and the file with its id. A program that is installed from a package
brings its texts itself: the file with its id goes into the package when that is
made, and is `languages/<tag>.txt` in the folder of the program once it is
installed. It is not in `/System/Languages` then. The name of such a program is in
`common.txt` all the same, for the Menu shows it.

| File | What is in it |
|---|---|
| `language.txt` | What the language is called, and how it writes dates and numbers. It is only here, and the Italian one is the example: what each line means is said there. |
| `common.txt` | Texts that more than one program shows, or that the desktop and a program show, and names of programs |
| `system.txt` | Texts only the desktop shows |
| `boot.txt` | Texts that are shown before the desktop. It is built into what shows them, `crates/bootui`; a new language gets a line in its `words.rs`. |
| `<id>.txt` | Texts only the program with this id shows |

But for `language.txt`, a line is a text and its translation:

```
# The buttons of a question.
"Cancel" = "Annulla"
"{name} cannot be opened: {error}." = "{name} non si può aprire: {error}."
"Open|state" = "Aperto"
```

* The files are UTF-8. Lines that are empty or begin with `#` say nothing, and
  the order of the lines does not matter.
* In quotes, `\"` is a quote, `\\` a backslash, `\n` a line break, `\t` a tab.
* `{name}` stands for something that is only known when the text is shown. The
  translation has the same ones, in the order the language wants.
* A `|` and one word at the end of the English text are not shown. They tell
  one word with two meanings apart: `"Open"` on a button is something to do,
  `"Open|state"` is how something is. The translation has neither. A `|` with
  no word behind it is a sign of the text, and of its translation.
* The name of a program may be translated, and need not be.
* The font has the letters of the languages of Europe that are written in Latin
  letters.
* What a command of the prompt tells somebody is translated: help, questions,
  reports, what went wrong. What a command finds, and what another command or a
  script can take on, is the same in every language, so none of that is here.

```
cargo xtask words
```

says for each language which texts have no translation, with the lines to be
filled in and the place each text comes from; and what in the files is wrong or
no longer needed. `cargo test` fails as long as there is something to do. To
begin with a new language, copy `it/language.txt` into a new folder, change what
it says, and run the command.

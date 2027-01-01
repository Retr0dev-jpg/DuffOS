# Printing

A program draws a page as it draws its window, only larger: 300 dots to an
inch. A panel asks the user what to print on, which paper and which pages, and
another thread draws them, so that the window goes on meanwhile.

```rust
use duffos_sdk::gui::widgets::{PrintPanel, show_progress};
use duffos_sdk::print::{self, Colours, Page, Plain, Progress};
use duffos_sdk::thread;

// How many pages there are can depend on the paper. The folder is where the
// user begins to choose a place for the file.
let pages_on = |paper| Plain::new(text.clone(), Page::new(paper)).pages() as u32;
let panel = PrintPanel::new(&name, &pages_on, "/Home/Documents").run(&window, &mut paint);
let Some(order) = panel else { return };

let progress = Progress::new(&window, &order);
let theirs = progress.clone();
let work = move || {
    let plain = Plain::new(text, Page::new(order.paper));
    print::run(&name, &order, &theirs, &mut |job, number| {
        // Called for each strip of the page: `top` is the line of the page
        // that the canvas begins with. The canvas is white.
        job.page(Colours::Grey, &mut |canvas, top| plain.draw(number as usize - 1, &name, canvas, top))
    });
};
if thread::spawn("printing", work).is_err() {
    // Nobody prints, so nobody would ever say that it is over.
    return;
}
// Until it is over, or the user has cancelled it. What went wrong is told.
let printed = show_progress(&window, &mut paint, &progress);
```

* **The panel offers "Save as PDF" and the printers of the page *Printers* of
  Settings** (`print::printers`), those on a USB cable among them as long as
  they are plugged in, with copies, both sides and colour as far as each has
  them. A program has nothing to do for one or the other: it draws pages, and
  `run` does the rest, without a permission. For a printer they go into a file
  among the data of the program, `/Home/AppData/<its id>/print` (those of a
  program of the system into `/tmp/print`, or on a computer with users into
  `/Home/AppData/print`, where the others cannot read it), and `print.app` sends
  that, in a window of its own; so `show_progress` is over when the pages are
  drawn, and the program may end while the paper is still coming.
* A program that has a PDF document already hands it over whole with
  `print::run_pdf`, if the user wants all of it on a printer that reads PDF
  (`Printer::pdf`); the PDF Viewer does.
* A page is a `Page` of a paper (A4, A5, Letter, Legal) and has its size in dots
  and its margins. It is asked for in strips of 256 lines, so nobody needs the
  35 MB of a whole one (the PDF Viewer takes them all the same, because its
  library draws whole pages). `Painter::with_origin` draws at the places of the
  page.
* `Plain` is a plain text on pages, with its name and the number of the page
  above; Notepad prints with it. `Text` writes a line of the same letters at
  any place of a page.
* `print::Place` says where a picture lies on a page and draws a band of it, however large the picture is; Pictures prints with it.
* If something could not be drawn on a page, call `Job::is_incomplete` after it: the user is asked before anything is printed.
* The colours of `theme` do not belong on paper: in the dark theme they are
  light.
* The file is there when all of it is on the disk, and not before. If a `Job`
  answers with an `Unfinished`, hand it on, as above; whoever takes long over a
  page looks at `Progress::is_over` now and then.
* A thread that ends alone says so with `Progress::abandon` as its last words,
  as in `pdf-viewer/src/printing.rs`.
* Notepad (`notepad/src/main.rs`), the PDF Viewer and Pictures are the examples.

# Dragging

Files and folders are carried from one window to another by the system
(`duffos_sdk::drag`), and a program takes part with a few lines. Notepad, the
Command Prompt, Pictures, the PDF Viewer and Archive take what is let go on
them (Archive copies it into the archive that it shows); the File Explorer and
the Desktop begin drags as well. Their sources show all of it.

**Taking what is let go on the window.** While something is carried over
the window the program gets `DragOver`, and says what letting go would
do; the system shows the sign for the answer beside the pointer. Until
the program answers, and again each time the pointer comes over the
window, the answer is "nothing": a program that knows nothing about
dragging takes nothing.

```rust
use duffos_sdk::drag::{self, Carried, Effect};

match event {
    // Something is carried over the window. The event has the place of
    // the pointer in the client area and the keys that are held:
    // `modifiers.ctrl` is how the user asks for a copy, and
    // `modifiers.shift` for a move, which counts from disk to disk.
    WindowEvent::DragOver { .. } => {
        let takes = matches!(drag::carried(), Some(Carried::Files(_)));
        window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
    }
    // The button was let go here. The window is in front by now, and
    // the work is the program's.
    WindowEvent::Drop { .. } => {
        if let Some(Carried::Files(paths)) = drag::carried() {
            // Open them, write their names down, move them here ...
        }
    }
    // The pointer has left the window, or the drag is over.
    WindowEvent::DragLeave => {}
    _ => {}
}
```

* The answers are `Effect::Nothing`, `Move`, `Copy`, and `Use` for what
  leaves the things where they are: they are opened, or their names are
  written down. A program that answers `Move` or `Copy` moves or copies
  the things itself when `Drop` comes. The library `files` of this
  folder (`act::would_drop`, `act::drop_into`) is what the File Explorer
  and the Desktop do it with, so that a drop asks the questions and says
  the words that Paste does. What the keys mean is there, too: without one
  a move on one disk and a copy to another.
* `drag::carried()` says what is carried only to the program whose window
  the pointer is over, and after `Drop` to the program that was given
  the things. To every other program nothing is carried.
* `Drop` is decided again from its own place and keys: the last answer
  may be older than the last move of the pointer.
* While a `Dialog` or a `Chooser` of the SDK, or the panel in which the user
  chooses a file, is on the screen, the window takes nothing.
* A file that is let go on the window may be read and changed by the program
  from then on, with or without a permission. While it is only carried over the
  window its name can be read, and nothing else.

**Beginning a drag.** `drag::Start` remembers where the left button went
down, and says when the pointer has gone six pixels from there:

```rust
WindowEvent::MouseDown { x, y, .. } if on_a_thing => self.start.press(x, y),
WindowEvent::MouseMove { x, y } if self.start.moved(x, y) => {
    let carried = Carried::Files(vec![path]);
    if drag::begin(&carried, Icon::TextFile, "notes.txt") {
        // The system carries it, and shows the picture and the line
        // beside the pointer.
        self.carrying = true;
    }
}
WindowEvent::MouseUp { .. } if !self.carrying => self.start.release(),
// How it ended: a window took the things, or none did.
WindowEvent::DragEnd { taken } => self.carrying = false,
```

* The system takes a drag only while the user holds the left button down
  in the window of the program, and `begin` says whether it did. What is
  carried is `Carried::Files`, absolute paths, or `Carried::Text`, 64 KiB
  at most.
* From then on the window hears no more of the mouse for this hold. A
  `MouseMove` or a `MouseUp` that was on its way before may still
  arrive: pass over both until `DragEnd`, which comes exactly once.
* The window the drag began in gets `DragOver` and `Drop` like any
  other, with `own: true`, and it gets `Drop` whatever it answered: a
  program moves things inside its own window with the same code. With
  that `Drop` its drag is over.
* No program of this folder begins a drag of text or takes one yet, and
  Peek and the template of `cargo xtask new` take nothing.

# Printing and dragging

**Code:** `sdk/src/print.rs`, `sdk/src/drag.rs`, `sdk/src/gui/widgets/`, `crates/print/`, `DuffOS-Apps/files/src/act.rs`, `DuffOS-Apps/notepad/`, `DuffOS-Apps/peek/`

How a program with a window prints, and how it takes and gives files that the user drags with the mouse. Both need the
feature `gui` and no permission.

## Printing

You draw a page as you draw your window, only larger: 300 dots to an inch. A panel asks for the printer, the paper and the
pages. A second thread draws them, so that the window goes on.

```rust
use duffos_sdk::gui::widgets::{PrintPanel, show_progress};
use duffos_sdk::print::{self, Colours, Page, Plain, Progress};
use duffos_sdk::thread;

// How many pages there are can depend on the paper. The folder is where "Save as PDF" begins.
let pages_on = |paper| Plain::new(text.clone(), Page::new(paper)).pages() as u32;
let panel = PrintPanel::new(&name, &pages_on, "/Home/Documents").run(&window, &mut paint);
let Some(order) = panel else { return };

let progress = Progress::new(&window, &order);
let theirs = progress.clone();
let work = move || {
    let plain = Plain::new(text, Page::new(order.paper));
    print::run(&name, &order, &theirs, &mut |job, number| {
        // Called for each strip of the page. `top` is the line of the page that the white canvas begins with.
        job.page(Colours::Grey, &mut |canvas, top| plain.draw(number as usize - 1, &name, canvas, top))
    });
};
if thread::spawn("printing", work).is_err() {
    // Nobody prints, so nobody would ever say that it is over.
    return;
}
// Until it is over, or the user has cancelled it. It tells the user what went wrong.
let printed = show_progress(&window, &mut paint, &progress);
```

The panel offers "Save as PDF" and the [printers](../guide/printing.md) of the user. Your program does the same for
both. When `show_progress` comes back the pages are drawn, and your program may end: `print.app` sends them to the
printer, in a window of its own. **No page was ever printed on paper.**

### What draws a page

| Part of `print` | What it does |
|---|---|
| `Plain` | A plain text on pages, with its name and the page number above. Notepad uses it |
| `Text` | One line of the same letters at any place |
| `Place` | Where a picture lies on the page; draws it strip by strip. Pictures uses it |
| `Page` | The size in dots and the margins. A4, A5, Letter, Legal |
| `run_pdf` | Hands over a whole PDF document, for a printer that reads PDF (`Printer::pdf`) |

### What to keep in mind

* A page is asked for in strips of 256 lines, because a whole one takes 35 MB. With `Painter::with_origin` you draw at the
  places of the page.
* Do not use the colours of `theme`: in the dark theme they are light.
* If part of a page could not be drawn, call `Job::is_incomplete` after it. The user is then asked before anything is
  printed.
* If a `Job` answers `Unfinished`, hand it on, as above. If a page takes you long, look at `Progress::is_over` now and
  then.
* A thread that may [panic alone](threads-and-windows.md#a-thread-that-may-panic-alone) calls `Progress::abandon` as its
  last words. Example: `pdf-viewer/src/printing.rs`.
* The PDF has its name only when all of it is on the disk.

## Taking what is dropped

While something is carried over your window, the system asks with `DragOver` what letting go would do, and shows the sign
for your answer beside the pointer. Until you answer, and each time the pointer comes back, the answer is "nothing".

```rust
use duffos_sdk::drag::{self, Carried, Effect};

match event {
    // Has the place of the pointer and the keys that are held: `modifiers.ctrl` asks for a copy, `modifiers.shift` for
    // a move.
    WindowEvent::DragOver { .. } => {
        let takes = matches!(drag::carried(), Some(Carried::Files(_)));
        window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
    }
    // The button was let go here. The window is in front by now.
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

* Answer `Use` if the files stay where they are, because you open them or write down their names. After `Move` or `Copy`
  you do the work yourself when `Drop` comes.
* For moving and copying use `act::would_drop` and `act::drop_into` of the library `DuffOS-Apps/files/`. They know the
  keys (without one: a move on the same disk, a copy to another) and ask the same questions as Paste.
* Decide again at `Drop`, from its own place and keys. Your last answer may be older than the last move of the pointer.
* Only the program under the pointer, or the one that got the drop, learns from `drag::carried()` what is carried.
* Over the window you can read the names of the files. After the drop your program may read and change them,
  [with or without a permission](permissions.md#files-that-the-user-chooses).
* While a dialog or the file picker is open, the window takes nothing.
* A program with several windows asks each of them: `Window::carried`, `Window::begin_drag`.

`peek/` is the small example, `notepad/` and `archive/` are others.

## Beginning a drag

`drag::Start` remembers where the left button went down, and says when the pointer is more than six pixels away:

```rust
WindowEvent::MouseDown { x, y, .. } if on_a_thing => self.start.press(x, y),
WindowEvent::MouseMove { x, y } if self.start.moved(x, y) => {
    let carried = Carried::Files(vec![path]);
    // The system carries it, and shows the picture and the line beside the pointer.
    self.carrying = drag::begin(&carried, Icon::TextFile, "notes.txt");
}
WindowEvent::MouseUp { .. } if !self.carrying => self.start.release(),
// A window took the things, or none did.
WindowEvent::DragEnd { taken } => self.carrying = false,
```

* `begin` says whether the system took it. It does so only while the user holds the left button down in your window.
* `Carried` is `Files`, with absolute paths, or `Text`, together 64 KiB at most. No program of DuffOS carries or takes
  text yet.
* From then on your window hears no more of the mouse until `DragEnd`, which comes exactly once. Pass over a `MouseMove`
  or `MouseUp` that was still on its way.
* Your own window gets `DragOver` and `Drop` too, with `own: true`, and `Drop` whatever it answered. So you can move things
  inside it with the same code.

The File Explorer (`explorer/`) and the Desktop (`desktop/`) begin drags.

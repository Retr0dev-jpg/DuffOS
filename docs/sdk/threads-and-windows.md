# Threads and windows

**Code:** `sdk/src/thread.rs`, `sdk/src/sync.rs`, `sdk/src/gui/window.rs`, `DuffOS-Apps/threads/`, `DuffOS-Apps/hello/src/windows.rs`

A program begins with one thread and at most one window. It can start more of both while it runs. Threads run on as many
processors as the computer has.

## Threads

```rust
extern crate alloc;

use alloc::vec::Vec;

use duffos_sdk::sync::channel;
use duffos_sdk::{println, thread};

fn main() -> i32 {
    // One thread for each processor, and a list of work for all of them.
    let (jobs, to_do) = channel::<u64>();
    let mut workers = Vec::new();
    for _ in 0..thread::available() {
        let to_do = to_do.clone();
        match thread::spawn("adding up", move || to_do.iter().sum::<u64>()) {
            Ok(worker) => workers.push(worker),
            // As many as there can be: the others do the work.
            Err(error) if workers.is_empty() => {
                println!("no thread: {}", error.message());
                return 1;
            }
            Err(_) => break,
        }
    }
    for number in 1..=1000 {
        let _ = jobs.send(number);
    }
    // Nothing more will come: each worker ends when the list is empty.
    drop(jobs);
    println!("{}", workers.into_iter().map(|worker| worker.join()).sum::<u64>());
    0
}
```

| Limit | Value |
|---|---|
| Threads of a program, the first one included | 32 |
| Threads of all programs together | 104 |
| Stack of a thread (`thread::Builder::stack_bytes`) | 64 KiB, from 16 KiB to 3 MiB |
| A printed line that is not mixed with those of other threads | 512 bytes |

* Be ready to go on without a thread that you do not get.
* The name you give a thread stands in what is said about it when something goes wrong.
* **The program is over when `main` comes back**, and when any thread panics or does what a program may not do.
* No thread can be ended from outside. One that is to stop has to look whether it is.
* `sync` has `Mutex`, `Condvar`, `Once` (a value made when it is first wanted), `channel` and `bounded`. Both ends of a
  channel can be cloned. Waiting takes no time of a processor.
* There is no `thread_local!`, and a thread cannot borrow from the one that started it. Move things into the closure.
* `thread::Builder::level` says how urgent the work is.

### A thread that may panic alone

`Builder::spawn_alone(leaves, work, last_words)` is for work on a file from outside, with code that asks for memory as
if there were always enough. If that thread panics, the program goes on.

* It gets no more memory once less than `leaves` bytes are left of what the program may have.
* `last_words` is called after a panic, to tell the others. It may not ask for memory, wait for a lock or panic.
* What the thread had is lost until the program ends. Look at `mem::info` before you start the next one.
* Nobody can wait for it. It must hold no lock of `sync` while it does what can panic: the lock would stay taken.
* A full stack, and doing what a program may not do, still end the program.

`pdf-viewer/src/desk.rs` in `DuffOS-Apps` is the example.

## Several windows

The window in the note of the program is its main window. It can open seven more:

```rust
use duffos_sdk::gui::window::{Spec, Window, WindowEvent, next_event};
use duffos_sdk::lang::tr;
use duffos_sdk::thread;

let Some(main) = Window::open() else { return 1 };
let spec = Spec::new(tr("Colours"), (200, 320)).tool();
let Ok(colours) = Window::open_new(&spec) else { return 1 };

// Any thread can tell a window something: a number that means what you want it to.
let done = main.poster();
let _ = thread::spawn("reading", move || {
    read_everything();
    let _ = done.post(1);
});

loop {
    match next_event(&[&main, &colours], None) {
        // The program is to end, whichever window hears of it.
        Some((_, WindowEvent::Close)) => return 0,
        Some((window, event)) if window == colours.id() => {
            // `CloseRequest` is about this window alone: let go of it.
        }
        Some((_, WindowEvent::Posted(what))) => { /* the thread is done */ }
        Some((_, event)) => { /* the main window */ }
        None => {}
    }
}
```

* A window closes when the program drops it. The main window stays until the program ends.
* `Spec` gives the title, the size and `min_size`. A `tool` stands in front of the main window, leaves and comes back
  with it, and has no button in the taskbar.
* All programs together can have 24 windows beside their main windows. Be ready for `Error::TooManyWindows`.
* A window belongs to the thread that opened it, and the compiler sees to that. Other threads use its `Poster`.
* `next_event` hears of all the windows you name, in the order things happened. If each window has a thread of its own,
  call `Window::next_event` there instead. Do not do both: an event is taken once.
* 32 posted numbers can wait in a window; after that `post` answers `Error::Busy`. `u64::MAX` is taken: the panel that
  shows how far a printing is uses it.
* While a dialog, the file picker or the chooser is open, events of the other windows wait, and so does what threads
  have posted.
* Menus, `set_unsaved`, Ctrl+C and dragging belong to each window. `Window::begin_drag` and `Window::carried` do for a
  window what `drag::begin` and `drag::carried` do for the main one.

`hello.app --windows` is the example.

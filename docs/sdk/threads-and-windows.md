# Threads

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
    let sums = workers.into_iter().map(|worker| worker.join());
    println!("{}", sums.sum::<u64>());
    0
}
```

* A program has 32 threads at most, the one it begins with among them, and all
  programs together 104. A program should be able to go on without one that it
  does not get.
* `thread::spawn` wants a name, which stands in what is said about the thread
  when something goes wrong, and what the thread is to do; what it uses goes
  into the closure with `move`. `join` waits for the thread and hands out what
  it has come to. `thread::Builder` says more: how large the stack is (64 KiB,
  if nothing is said; 3 MiB at most) and how urgent the work is.
* **The program is over when `main` comes back**, whatever its other threads
  are doing, and when any of them does what a program may not do or panics (but
  for one that may do so alone, see below). No thread can be ended from outside:
  one that is to stop has to look whether it is.
* **One thread may panic alone:
  `Builder::spawn_alone(leaves, work, last_words)`.** It is for work on a file
  from outside with code that asks for memory as if there were always enough.
  The thread gets no more once less than `leaves` bytes are left of what the
  program may have. If it panics, it calls `last_words`, which tell the others
  and may neither ask for memory nor wait for a lock nor panic; what it had is
  lost until the program ends, so look at `mem::info` before the next one is
  started. Nobody can wait for such a thread, and it must hold no lock of
  `sync` while it does what can panic, asking for memory among it: the lock
  would stay taken. What a program may not do, and a stack that is full, still
  end the program. `pdf-viewer/src/desk.rs` is the example.
* `sync` has what they get along with: `Mutex`, `Condvar`, `Once` for a value
  that is made when it is first wanted, and `channel` and `bounded`, whose two
  ends can both be cloned. Whoever waits takes no time of a processor. A
  `static` of a program is a `Mutex` or a `Once`: there is no `thread_local!`,
  and no thread that can borrow from the one that has started it.
* A program that starts no thread asks the system for nothing of all this.
* What several threads print is not mixed within a line, as long as that has no
  more than 512 bytes.
* `threads/` is the example.

# Several windows

The window that the note of a program asks for is its main window. It can open
more while it runs, seven at most beside that one:

```rust
use duffos_sdk::gui::window::{Spec, Window, WindowEvent, next_event};
use duffos_sdk::lang::tr;
use duffos_sdk::thread;

let Some(main) = Window::open() else { return 1 };
let spec = Spec::new(tr("Colours"), (200, 320)).tool();
let Ok(colours) = Window::open_new(&spec) else { return 1 };

// Any thread can tell a window something: a number, which means what the
// program wants it to.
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

* A window is closed when the program lets go of it (`Window::open_new`
  returns an `Rc`). The main window stays until the program ends; whoever
  closes that one means the program.
* `Spec` says how a window is to be: its title and its size, `min_size`, and
  `tool` for one that belongs to the main window. A tool stands in front of
  it, goes away and comes back with it, and has no button of its own in the
  taskbar. Any other window is a window like all others.
* All programs together can have 24 windows beside their main windows, so
  `Error::TooManyWindows` is something to be ready for.
* `next_event` hears of all windows of the program, what happened first first.
  Whoever has a thread for each window calls `Window::next_event` in each; both
  at once does not work, because an event is taken once. A window belongs to
  the thread that has opened it, and the compiler sees to that; everybody else
  has its `Poster`. 32 numbers can wait in a window, and none gets lost: `post`
  says `Error::Busy` instead. `u64::MAX` is taken: the window that shows how
  far a printing is hears by it, and it can still come when that is over.
* A dialog, the panel in which the user chooses a file and the chooser look
  after the window that they are in. What happens in the others meanwhile waits, and so does what a
  thread has posted.
* Menus, work that is not saved (`set_unsaved`), Ctrl+C and dragging belong to
  each window: `Window::begin_drag` and `Window::carried` are for a window what
  `drag::begin` and `drag::carried` are for the main one.
* `hello.app --windows` is the example (`hello/src/windows.rs`).

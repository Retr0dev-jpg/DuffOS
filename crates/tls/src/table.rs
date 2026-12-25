//! The code that encrypts, as a library offers it: the functions of a [`TlsTable`].
//!
//! What a list and a connection are called by outside is their address in memory. All that is not safe about being
//! called through such a table is here; whoever calls keeps to what the table says of each function.

use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::sync::Arc;
use core::marker::PhantomData;

use duffos_abi::library::{MAGIC, tls};
use duffos_abi::{LibraryHead, TlsTable, TlsTrouble};

use crate::engine::Engine;
use crate::library::{Library, Stands};
use crate::provider::Random;
use crate::trust::Trusted;

/// Whoever calls has only numbers, by which the compiler does not see what may go to another
/// thread. So this looks here: a connection can be handed to one, and a list can also be
/// used by several at once, for `open` only reads it.
const _: () = {
    const fn can_be_handed_over<T: Send>() {}
    const fn can_be_shared<T: Send + Sync>() {}
    can_be_handed_over::<Engine>();
    can_be_shared::<Arc<Trusted>>();
};

/// The version of the table that this crate fills.
pub const INTERFACE: u32 = 1;

/// The table of the functions here, with random numbers from `R`.
pub const fn table<R: Random>() -> TlsTable {
    TlsTable {
        head: LibraryHead { magic: MAGIC, interface: INTERFACE, bytes: size_of::<TlsTable>() as u32 },
        trust_new: trust_new::<R>,
        trust_add,
        trust_drop,
        open,
        state,
        give,
        take,
        write,
        read,
        end,
        trouble,
        text,
        close,
    }
}

/// The table for a program that has the code in itself.
struct BuiltIn<R>(PhantomData<R>);

impl<R: Random> BuiltIn<R> {
    const TABLE: &TlsTable = &table::<R>();
}

impl Library {
    /// The code of this crate itself, with random numbers from `R`.
    pub fn built_in<R: Random>() -> Self {
        // SAFETY: the functions are those below, which do what the table says of them.
        unsafe { Self::new(BuiltIn::<R>::TABLE) }
    }
}

/// The bytes of a buffer that somebody has handed over.
///
/// # Safety
///
/// They are there, and nobody changes them, for as long as they are used.
unsafe fn bytes<'a>(at: *const u8, count: u64) -> &'a [u8] {
    if count == 0 {
        return &[];
    }
    // SAFETY: see above.
    unsafe { core::slice::from_raw_parts(at, count as usize) }
}

/// The room of a buffer that somebody has handed over.
///
/// # Safety
///
/// It is there, and nobody else uses it, for as long as it is used here.
unsafe fn room<'a>(at: *mut u8, count: u64) -> &'a mut [u8] {
    if count == 0 {
        return &mut [];
    }
    // SAFETY: see above.
    unsafe { core::slice::from_raw_parts_mut(at, count as usize) }
}

/// The connection that is called by this number.
///
/// # Safety
///
/// [`open`] has answered the number, [`close`] has not been called with it, and nobody else uses the
/// connection for as long as it is used here.
unsafe fn engine<'a>(session: u64) -> &'a mut Engine {
    // SAFETY: see above.
    unsafe { &mut *(session as *mut Engine) }
}

fn number(stands: Stands) -> u64 {
    match stands {
        Stands::Agreeing => tls::AGREEING,
        Stands::Open => tls::OPEN,
        Stands::Ended => tls::ENDED,
        Stands::Failed => tls::FAILED,
    }
}

extern "sysv64" fn trust_new<R: Random>(whom: u64) -> u64 {
    let trusted = if whom == tls::TRUST_EVERYBODYS { Trusted::mozilla::<R>() } else { Trusted::nobody::<R>() };
    Box::into_raw(Box::new(Arc::new(trusted))) as u64
}

unsafe extern "sysv64" fn trust_add(trust: u64, certificate: *const u8, count: u64, trouble: *mut TlsTrouble) -> u64 {
    // SAFETY: `trust_new` has made the list, which nobody else uses while this is running, and the
    // certificate is a buffer.
    let (trusted, certificate) = unsafe { (&mut *(trust as *mut Arc<Trusted>), bytes(certificate, count)) };
    match Arc::make_mut(trusted).add(certificate) {
        Ok(()) => 1,
        Err(error) => {
            // SAFETY: there is room for it.
            unsafe { trouble.write(error.trouble()) };
            0
        }
    }
}

unsafe extern "sysv64" fn trust_drop(trust: u64) {
    // SAFETY: `trust_new` has made the list, and nobody uses it any more.
    drop(unsafe { Box::from_raw(trust as *mut Arc<Trusted>) });
}

unsafe extern "sysv64" fn open(trust: u64, name: *const u8, count: u64, utc: u64) -> u64 {
    // SAFETY: `trust_new` has made the list, which nobody changes while this is running, and the name
    // is a buffer.
    let (trusted, name) = unsafe { (&*(trust as *const Arc<Trusted>), bytes(name, count)) };
    // What is no text is no name either, and is refused as one that nobody has.
    let name = alloc::string::String::from_utf8_lossy(name);
    Box::into_raw(Box::new(Engine::new(trusted, &name, utc))) as u64
}

// In all of these the number is that of a connection that is there and that nobody else uses meanwhile, and
// an address with a number behind it is a buffer.

unsafe extern "sysv64" fn state(session: u64) -> u64 {
    // SAFETY: see above.
    number(unsafe { engine(session) }.state())
}

unsafe extern "sysv64" fn give(session: u64, from: *const u8, count: u64) -> u64 {
    // SAFETY: see above.
    let (engine, bytes) = unsafe { (engine(session), bytes(from, count)) };
    engine.give(bytes);
    number(engine.state())
}

unsafe extern "sysv64" fn take(session: u64, into: *mut u8, count: u64) -> u64 {
    // SAFETY: see above.
    let (engine, room) = unsafe { (engine(session), room(into, count)) };
    engine.take(room) as u64
}

unsafe extern "sysv64" fn write(session: u64, from: *const u8, count: u64) -> u64 {
    // SAFETY: see above.
    let (engine, bytes) = unsafe { (engine(session), bytes(from, count)) };
    engine.write(bytes);
    number(engine.state())
}

unsafe extern "sysv64" fn read(session: u64, into: *mut u8, count: u64) -> u64 {
    // SAFETY: see above.
    let (engine, room) = unsafe { (engine(session), room(into, count)) };
    engine.read(room) as u64
}

unsafe extern "sysv64" fn end(session: u64) -> u64 {
    // SAFETY: see above.
    let engine = unsafe { engine(session) };
    engine.end();
    number(engine.state())
}

unsafe extern "sysv64" fn trouble(session: u64, into: *mut TlsTrouble) {
    // SAFETY: see above.
    let trouble = unsafe { engine(session) }.failed().map(|error| error.trouble()).unwrap_or_default();
    // SAFETY: there is room for it.
    unsafe { into.write(trouble) };
}

unsafe extern "sysv64" fn text(session: u64, which: u64, into: *mut u8, count: u64) -> u64 {
    // SAFETY: see above.
    let (engine, room) = unsafe { (engine(session), room(into, count)) };
    let Some(error) = engine.failed() else { return 0 };
    let sentence;
    let text = match which.checked_sub(1) {
        None => {
            sentence = error.to_string();
            Some(sentence.as_str())
        }
        Some(index) => error.texts().get(index as usize).map(|text| text.as_str()),
    };
    let text = text.unwrap_or_default().as_bytes();
    let count = text.len().min(room.len());
    room[..count].copy_from_slice(&text[..count]);
    text.len() as u64
}

unsafe extern "sysv64" fn close(session: u64) {
    // SAFETY: `open` has made the connection, and nobody uses it any more.
    drop(unsafe { Box::from_raw(session as *mut Engine) });
}

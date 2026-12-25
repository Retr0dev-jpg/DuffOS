//! The code that encrypts, as whoever uses it sees it: a table of functions
//! ([`duffos_abi::TlsTable`]).
//!
//! A program has it from the library `tls`, which all programs share. What runs on the build
//! machine, the tests of this crate and the server of the lab, has it in itself, behind the same
//! table: so what is tried there is what programs do, over the same border.
//!
//! All that is not safe about calling through such a table is here.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::marker::PhantomData;

use duffos_abi::library::tls;
use duffos_abi::{TlsTable, TlsTrouble};

use crate::error::{CertificateError, Seconds, TlsError};

/// The code that encrypts, wherever it is.
#[derive(Clone, Copy, Debug)]
pub struct Library(&'static TlsTable);

impl Library {
    /// The one that is behind this table.
    ///
    /// # Safety
    ///
    /// The functions of the table do what [`TlsTable`] says of them.
    pub unsafe fn new(table: &'static TlsTable) -> Self {
        Self(table)
    }
}

/// Those whose word is taken for who a server is.
#[derive(Debug)]
pub struct Trust {
    library: Library,
    /// What the library calls the list.
    list: u64,
}

impl Trust {
    fn new(library: Library, whom: u64) -> Self {
        Self { library, list: (library.0.trust_new)(whom) }
    }

    /// Nobody is trusted.
    pub fn nobody(library: Library) -> Self {
        Self::new(library, tls::TRUST_NOBODY)
    }

    /// Those whom Mozilla trusts, whose list Firefox comes with: about 120 who
    /// sign for the web. They are part of the library, and a newer list comes
    /// with a newer library.
    pub fn mozilla(library: Library) -> Self {
        Self::new(library, tls::TRUST_EVERYBODYS)
    }

    /// Trusts one more, in the form DER: the certificate of whoever signs for
    /// the servers of a company, or that of one server that has signed it
    /// itself. The second is trusted for that server alone.
    pub fn add(&mut self, certificate: &[u8]) -> Result<(), CertificateError> {
        let mut trouble = TlsTrouble::default();
        // SAFETY: the list is there until this value goes, and nobody else has it while this
        // is running. The buffer is one, and there is room for the trouble.
        let is_added =
            unsafe { (self.library.0.trust_add)(self.list, certificate.as_ptr(), certificate.len() as u64, &mut trouble) };
        if is_added == 1 { Ok(()) } else { Err(CertificateError::from_trouble(&trouble).unwrap_or(CertificateError::Unfit)) }
    }

    /// Begins a connection to `host`, a name or an address, for whoever carries the bytes.
    pub(crate) fn open(&self, host: &str, utc: Seconds) -> Channel {
        // SAFETY: the list is there until this value goes, and the name is a buffer.
        let session = unsafe { (self.library.0.open)(self.list, host.as_ptr(), host.len() as u64, utc) };
        Channel { library: self.library, session, host: host.into(), one_at_a_time: PhantomData }
    }
}

impl Drop for Trust {
    fn drop(&mut self) {
        // SAFETY: nobody uses the list after this.
        unsafe { (self.library.0.trust_drop)(self.list) };
    }
}

/// How a connection stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    /// The two have not agreed yet.
    Agreeing,
    Open,
    /// The server has said that nothing more comes.
    Ended,
    /// There is no going on: [`Channel::trouble`].
    Failed,
}

impl Stands {
    fn from_number(number: u64) -> Self {
        match number {
            tls::AGREEING => Self::Agreeing,
            tls::OPEN => Self::Open,
            tls::ENDED => Self::Ended,
            _ => Self::Failed,
        }
    }
}

/// What is said on one connection, on its way through the library.
#[derive(Debug)]
pub(crate) struct Channel {
    library: Library,
    session: u64,
    /// The server that was called, as it was typed.
    host: String,
    /// Another thread may get it, but no two may look at it at once, not even to ask how it stands: the
    /// table wants one at a time. A number does not say that to the compiler, and this does.
    one_at_a_time: PhantomData<Cell<()>>,
}

// In all of these the connection is there until this value goes, only one thread uses it, because it
// can neither be copied nor be shared with another one, and what is handed over are buffers.
impl Channel {
    pub(crate) fn state(&self) -> Stands {
        // SAFETY: see above.
        Stands::from_number(unsafe { (self.library.0.state)(self.session) })
    }

    /// Hands over what has come from the server.
    pub(crate) fn give(&mut self, bytes: &[u8]) {
        // SAFETY: see above.
        unsafe { (self.library.0.give)(self.session, bytes.as_ptr(), bytes.len() as u64) };
    }

    /// Writes down what is to be sent to the server next, and says how much that is.
    pub(crate) fn take(&mut self, room: &mut [u8]) -> usize {
        // SAFETY: see above.
        let count = unsafe { (self.library.0.take)(self.session, room.as_mut_ptr(), room.len() as u64) };
        room.len().min(count as usize)
    }

    /// Encrypts something for the server.
    pub(crate) fn write(&mut self, bytes: &[u8]) {
        // SAFETY: see above.
        unsafe { (self.library.0.write)(self.session, bytes.as_ptr(), bytes.len() as u64) };
    }

    /// Writes down what the server has said, and says how much that is.
    pub(crate) fn read(&mut self, room: &mut [u8]) -> usize {
        // SAFETY: see above.
        let count = unsafe { (self.library.0.read)(self.session, room.as_mut_ptr(), room.len() as u64) };
        room.len().min(count as usize)
    }

    /// The server is to be told that nothing more comes.
    pub(crate) fn end(&mut self) {
        // SAFETY: see above.
        unsafe { (self.library.0.end)(self.session) };
    }

    /// What is wrong.
    pub(crate) fn trouble(&self) -> TlsError {
        let mut trouble = TlsTrouble::default();
        // SAFETY: see above; there is room for the trouble.
        unsafe { (self.library.0.trouble)(self.session, &mut trouble) };
        TlsError::from_trouble(&trouble, &self.host, |which| self.text(which))
    }

    /// A text of what is wrong.
    fn text(&self, which: u64) -> String {
        /// No sentence is longer, and names that are longer are none.
        const MOST: usize = 1024;
        let mut text: Vec<u8> = alloc::vec![0; MOST];
        // SAFETY: see above.
        let length = unsafe { (self.library.0.text)(self.session, which, text.as_mut_ptr(), text.len() as u64) };
        text.truncate(length as usize);
        String::from_utf8_lossy(&text).into_owned()
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        // SAFETY: nobody uses the connection after this.
        unsafe { (self.library.0.close)(self.session) };
    }
}

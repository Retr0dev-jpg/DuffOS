//! Tables that a table loads: `Load` and `LoadTable`.
//!
//! Firmware keeps some of its tables back, those for the power management of
//! the processors above all, and loads them when the system has said what it
//! can do. Such a table is run where the operation stands, and what it makes
//! stays, whatever becomes of the method that has loaded it.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::code::HEADER;
use crate::error::Why;
use crate::name::Path;
use crate::namespace::{NodeId, Object, ROOT};
use crate::places::Way;
use crate::regions::space;
use crate::run::{Operand, Run};
use crate::value::{Place, Value, copy_of, little_endian, room};

/// What is stored somewhere as soon as a table has been loaded.
pub(crate) type Afterwards = (Value, Operand);

impl Run<'_> {
    /// `Load`: a table out of a buffer or out of memory.
    pub fn load_from(&mut self) -> Result<(), Why> {
        let target = self.pop();
        let source = self.pop();
        let source = self.data(source)?;
        let region = match self.see(&source)? {
            &Value::Name(id) if matches!(self.machine.tree.object(id), Some(Object::Region(_))) => Some(id),
            Value::Buffer(_) => None,
            other => return Err(Why::WrongKind { wanted: "a buffer or a region of memory", found: other.words() }),
        };
        let length_in = |header: &[u8]| -> Result<usize, Why> {
            let length = header.get(4..8).map_or(0, |length| little_endian(length) as usize);
            if length < HEADER as usize { Err(Why::BadValue("a table that is shorter than its header")) } else { Ok(length) }
        };
        let whole = match region {
            Some(region) => {
                if self.region_space(region) != Some(space::MEMORY) {
                    return Err(Why::BadValue("a table is loaded from a region that is not in memory"));
                }
                let header = self.region_bytes(region, HEADER as usize)?;
                self.region_bytes(region, length_in(&header)?)?
            }
            None => {
                let Value::Buffer(bytes) = self.see(&source)? else { return Err(Why::NoValue) };
                let length = length_in(bytes)?;
                let table = bytes.get(..length).ok_or(Why::BeyondEnd { index: length as u64 - 1, length: bytes.len() })?;
                self.has_room(length)?;
                let table = copy_of(table)?;
                self.weigh(length)?;
                table
            }
        };
        // What is no table of this kind would be taken for one with thousands
        // of faults, and who knows what it would do before them.
        if !matches!(&whole[..4], b"SSDT" | b"PSDT" | [b'O', b'E', b'M', _] | [0, ..]) {
            return Err(Why::BadValue("a table is loaded that is no SSDT"));
        }
        if whole.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) != 0 {
            self.remark(format_args!("the checksum of {} is wrong", name_of(&whole)));
        }
        let name = name_of(&whole);
        let body = copy_of(&whole[HEADER as usize..])?;
        let loaded = self.machine.rules().truth(true);
        self.run_table(name, body.into(), ROOT, Some((loaded, target)))
    }

    /// `LoadTable`: one of the computer's tables, found by its header.
    pub fn load_table(&mut self) -> Result<(), Why> {
        let parameter = self.pop_value()?;
        let (to, below) = (self.pop_text()?, self.pop_text()?);
        let Some(table) = self.table_asked_for()? else {
            // This is how the table that asks finds out.
            return self.deliver(Operand::Here(Value::Integer(0)));
        };
        let here = self.frame()?.scope;
        let below = self.place_named(here, &below)?;
        // A way that says nothing about where it begins, begins at the place
        // of the table.
        let from = if matches!(to.first(), Some(b'\\' | b'^')) { here } else { below.unwrap_or(ROOT) };
        let to = self.place_named(from, &to)?;
        let afterwards = to.map(|to| (parameter, Operand::At(Place::node(to))));
        self.run_table(name_of(table), Cow::Borrowed(&table[HEADER as usize..]), below.unwrap_or(ROOT), afterwards)
    }

    /// The object a text names; none for an empty text.
    fn place_named(&self, scope: NodeId, text: &[u8]) -> Result<Option<NodeId>, Why> {
        if text.is_empty() {
            return Ok(None);
        }
        let path = core::str::from_utf8(text).ok().and_then(Path::parse).ok_or(Why::BadName)?;
        self.machine.tree.find(scope, &path).ok_or(Why::NotFound(path)).map(Some)
    }

    /// Begins with a table, unless it is there already.
    fn run_table(&mut self, name: String, body: Cow<'static, [u8]>, scope: NodeId, afterwards: Option<Afterwards>) -> Result<(), Why> {
        let same = |code: &[u8]| code.len() == body.len();
        let alike = self.machine.tables.iter().filter(|table| same(&table.code)).count();
        self.step(self.machine.tables.len() / 8)?;
        self.weigh(alike * body.len())?;
        if self.machine.tables.iter().any(|table| table.code == body) {
            self.remark(format_args!("{name} has been loaded before, and is not loaded again"));
            return self.table_is_loaded(afterwards);
        }
        let (table, end) = self.machine.add_table(name, body)?;
        self.enter_table(table, end, scope, afterwards)
    }

    /// Does what is left to do when a table has been loaded, and answers.
    pub fn table_is_loaded(&mut self, afterwards: Option<Afterwards>) -> Result<(), Why> {
        if let Some((value, target)) = afterwards {
            self.store(value, target, Way::Converted)?;
        }
        let loaded = self.machine.rules().truth(true);
        self.deliver(Operand::Here(loaded))
    }

    fn region_space(&self, region: NodeId) -> Option<u8> {
        match self.machine.tree.object(region) {
            Some(Object::Region(region)) => region.space,
            _ => None,
        }
    }

    /// The first bytes of a region.
    fn region_bytes(&mut self, region: NodeId, length: usize) -> Result<Vec<u8>, Why> {
        self.machine.rules().fits(length)?;
        self.has_room(length)?;
        let mut bytes = room(length)?;
        while bytes.len() < length {
            let left = (length - bytes.len()).min(8);
            // Not wider than what is left, or it would go over the end.
            let width = 1 << left.ilog2();
            let value = self.access(region, bytes.len() as u64, width as u8, None)?;
            bytes.extend_from_slice(&value.to_le_bytes()[..width]);
        }
        Ok(bytes)
    }
}

/// What a table is called in the log: its signature, and the name its maker
/// gave it.
fn name_of(table: &[u8]) -> String {
    let letters = |from: usize, to: usize| -> String {
        let bytes = table.get(from..to).unwrap_or_default();
        let bytes = bytes.iter().take_while(|&&byte| byte != 0).copied();
        bytes.map(|byte| if byte.is_ascii_graphic() || byte == b' ' { char::from(byte) } else { '?' }).collect()
    };
    let (signature, name) = (letters(0, 4), letters(16, 24));
    alloc::format!("{} \"{}\"", if signature.is_empty() { "SSDT" } else { &signature }, name.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_called_by_its_header() {
        let mut header = [0; 36];
        header[..4].copy_from_slice(b"SSDT");
        header[16..24].copy_from_slice(b"Cpu0Ist\0");
        assert_eq!(name_of(&header), "SSDT \"Cpu0Ist\"");
        header[..4].fill(0);
        header[16..24].copy_from_slice(b"A\n\x80 B   ");
        assert_eq!(name_of(&header), "SSDT \"A?? B\"");
        assert_eq!(name_of(&[]), "SSDT \"\"");
    }
}

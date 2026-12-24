//! Who a printer behind a cable is.
//!
//! It says so in one line of text, the "device ID" of IEEE 1284, which every printer
//! has had since there were cables for them:
//!
//! ```text
//! MFG:HP;MDL:LaserJet 400 M401dn;CMD:PJL,PCL,PCLXL,POSTSCRIPT;CLS:PRINTER;SN:VNB3K00001;
//! ```
//!
//! The languages it reads are in `CMD`. How they are called there was laid down only in
//! 2010 (PWG 5107.2: by a word such as `PCL` or `PS`, or as on the network, by the name
//! of a kind of file), and many printers are older or have names of their own. So this
//! goes by what printers write as well. If none of them is one that is written here, the
//! printer is one of those that have a secret language, one for each family, and leave
//! all the work to a driver of their maker.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Language;

/// What a printer has said about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub maker: String,
    pub model: String,
    pub serial: String,
    /// The languages it reads, as it calls them.
    pub commands: Vec<String>,
}

impl Identity {
    /// Reads the answer of a printer on the USB to `GET_DEVICE_ID`: the text, and
    /// before it how long all of it is.
    pub fn from_usb(answer: &[u8]) -> Self {
        // Some count wrong, some begin with the lower byte, some leave the length out.
        // Two characters at the front are the text itself: as a length they would stand
        // for more than 8000 bytes. One alone may well be half of a length. The text ends
        // where the answer ends, or with a zero.
        let text = match answer {
            [b' '..=b'~', b' '..=b'~', ..] => answer,
            [_, _, text @ ..] => text,
            _ => &[],
        };
        let end = text.iter().position(|&byte| byte == 0).unwrap_or(text.len());
        Self::parse(&text[..end])
    }

    /// Reads the line itself. What is not in it stays empty.
    pub fn parse(text: &[u8]) -> Self {
        let text = String::from_utf8_lossy(text);
        let mut identity = Self::default();
        for part in text.split(';') {
            let Some((name, value)) = part.split_once(':') else { continue };
            let (name, value) = (name.trim(), clean(value));
            // Each name has a long form too.
            let is = |names: [&str; 2]| names.iter().any(|known| known.eq_ignore_ascii_case(name));
            if is(["MFG", "MANUFACTURER"]) {
                identity.maker = value;
            } else if is(["MDL", "MODEL"]) {
                identity.model = value;
            } else if is(["SN", "SERIALNUMBER"]) || is(["SERN", "SERIAL"]) {
                identity.serial = value;
            } else if is(["CMD", "COMMAND SET"]) {
                identity.commands = value.split(',').map(str::trim).filter(|command| !command.is_empty()).map(String::from).collect();
            }
        }
        identity
    }

    /// What people call it: maker and model. Many a model begins with the maker
    /// already.
    pub fn name(&self) -> String {
        let (maker, model) = (&self.maker[..], &self.model[..]);
        let twice = model.get(..maker.len()).is_some_and(|front| front.eq_ignore_ascii_case(maker));
        // The one maker that is called by two names.
        let hp = maker.eq_ignore_ascii_case("Hewlett-Packard") && model.get(..3).is_some_and(|front| front.eq_ignore_ascii_case("HP "));
        if maker.is_empty() || twice || hp {
            model.into()
        } else if model.is_empty() {
            maker.into()
        } else {
            [maker, " ", model].concat()
        }
    }

    /// The language a document is sent in: the first the printer reads, of PCL,
    /// PostScript, the rasters and PDF. `None` if it reads none of them.
    pub fn language(&self) -> Option<Language> {
        // A cable is where PCL and PostScript are at home, and nothing in the others
        // says for sure that they are taken there too.
        let order = [Language::Pcl, Language::PostScript, Language::Pwg, Language::Urf, Language::Pdf];
        order.into_iter().find(|&language| self.reads(language))
    }

    /// The same for a printer whose owner has said what it is to get: that, if the printer
    /// reads it, or does not say what it reads.
    pub fn language_for(&self, wanted: Option<Language>) -> Option<Language> {
        wanted.filter(|&wanted| self.commands.is_empty() || self.reads(wanted)).or_else(|| self.language())
    }

    pub fn reads(&self, language: Language) -> bool {
        self.commands.iter().any(|command| language_of(command) == Some(language))
    }

    /// Whether it knows PJL, in which it can be told where a document begins and ends, and
    /// what it is written in.
    pub fn knows_pjl(&self) -> bool {
        self.commands.iter().any(|command| command.eq_ignore_ascii_case("PJL"))
    }
}

/// A text without signs that cannot be shown, and without blanks around it.
pub(crate) fn clean(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_control()).collect::<String>().trim().into()
}

/// The language that is behind a name in `CMD`.
fn language_of(command: &str) -> Option<Language> {
    if command.contains('/') {
        return Language::ALL.into_iter().find(|language| language.mime().eq_ignore_ascii_case(command));
    }
    // `PCL 5e`, `PCL5e` and `PCL-5E` are the same, and so is `PCL 5e Emulation`, as some
    // call it who did not invent it.
    let name: String = command.chars().filter(char::is_ascii_alphanumeric).map(|ch| ch.to_ascii_uppercase()).collect();
    Some(match name.strip_suffix("EMULATION").unwrap_or(&name) {
        // Not `PCLXL` or `PCL6`, which is another language, nor `PCLM`, which is a kind
        // of PDF, nor `PCL3GUI`, which is secret.
        "PCL" | "PCL4" | "PCL5" | "PCL5C" | "PCL5CE" | "PCL5E" | "HPPCL" => Language::Pcl,
        "PS" | "PS2" | "PS3" | "KPDL" | "BRSCRIPT" | "BRSCRIPT2" | "BRSCRIPT3" => Language::PostScript,
        "PWG" | "PWGRASTER" => Language::Pwg,
        "URF" | "APPLERASTER" => Language::Urf,
        "PDF" => Language::Pdf,
        // `POSTSCRIPT LEVEL 2`, `PostScript3`, and what is left of one that is too long.
        name if name.starts_with("POSTSCRIPT") => Language::PostScript,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(text: &str) -> Identity {
        Identity::parse(text.as_bytes())
    }

    #[test]
    fn a_printer_says_who_it_is() {
        let text = "MFG:Hewlett-Packard;CMD:PJL,PML,PCLXL,POSTSCRIPT,PCL;MDL:HP LaserJet 400 M401dn;CLS:PRINTER;DES:Hewlett-Packard \
                    LaserJet 400 M401dn;MEM:MEM=230MB;SN:VNB3K00001;";
        let printer = identity(text);
        assert_eq!((printer.name().as_str(), printer.serial.as_str()), ("HP LaserJet 400 M401dn", "VNB3K00001"));
        assert_eq!(printer.commands, ["PJL", "PML", "PCLXL", "POSTSCRIPT", "PCL"]);
        assert_eq!(printer.language(), Some(Language::Pcl));

        // With its length in front, right, the wrong way round, wrong, and without.
        let length = (text.len() + 2) as u16;
        for front in [&length.to_be_bytes()[..], &length.to_le_bytes(), &[0, 0], &[0xFF, 0xFF], &[]] {
            assert_eq!(Identity::from_usb(&[front, text.as_bytes()].concat()), printer, "{front:?}");
        }
        // Of every length there may be, one byte can look like a letter.
        for length in 0..0x2000u16 {
            for front in [length.to_be_bytes(), length.to_le_bytes()] {
                assert_eq!(Identity::from_usb(&[&front[..], b"MFG:HP;MDL:a"].concat()).name(), "HP a", "{front:?}");
            }
        }
        assert_eq!(Identity::from_usb(&[&length.to_be_bytes()[..], text.as_bytes(), &[0; 100]].concat()), printer);
        assert_eq!(Identity::from_usb(&[]), Identity::default());
        assert_eq!(Identity::from_usb(&[0]), Identity::default());
    }

    #[test]
    fn a_name_has_its_maker_once() {
        for (text, name) in [
            ("MFG:HP;MDL:LaserJet 1200;", "HP LaserJet 1200"),
            ("MANUFACTURER:Brother;MODEL:Brother HL-2240 series;", "Brother HL-2240 series"),
            (" MFG: EPSON ;\r\nMDL:\x07ET-2750 Series", "EPSON ET-2750 Series"),
            ("MDL:Laser", "Laser"),
            ("MFG:Kyocera", "Kyocera"),
            ("", ""),
            (";;:;:x;MFG", ""),
        ] {
            assert_eq!(identity(text).name(), name, "{text}");
        }
        assert_eq!(identity("MFG:É;MDL:a").name(), "É a");
    }

    #[test]
    fn a_printer_is_spoken_to_in_a_language_it_knows() {
        for (commands, language) in [
            ("PJL,PCL,PCLXL,POSTSCRIPT", Some(Language::Pcl)),
            ("PostScript Level 2, PJL", Some(Language::PostScript)),
            ("POSTSCRIPT3", Some(Language::PostScript)),
            ("KPDL, PCL5E, PJL", Some(Language::Pcl)),
            ("PJL,BR-Script3", Some(Language::PostScript)),
            ("PCL3GUI,PJL,JPEG,PCLM,AppleRaster,PWGRaster,802.11", Some(Language::Pwg)),
            ("PDF,URF", Some(Language::Urf)),
            ("PCL 5e Emulation, NPAP, PJL", Some(Language::Pcl)),
            ("PCL 6 Emulation, PostScript Le", Some(Language::PostScript)),
            // As the standard has it for what has no word of its own.
            ("application/octet-stream,image/pwg-raster,application/pdf", Some(Language::Pwg)),
            ("text/plain,application/vnd.hp-pcl", Some(Language::Pcl)),
            ("image/jpeg,application/vnd.hp-pclxl", None),
            // What is made for a driver of the maker, and what only looks like PCL.
            ("GDI", None),
            ("PJL,HBP", None),
            ("SPL,URFX,FWV,PIC", None),
            ("CAPT", None),
            ("ZJS,PJL,ACL,HTTP", None),
            ("ESCPL2,BDC,D4,ESCPR1", None),
            ("PCLXL,PCL6,PCLM,PCL3GUI", None),
            ("", None),
        ] {
            assert_eq!(identity(&["CMD:", commands, ";"].concat()).language(), language, "{commands}");
        }
        assert_eq!(identity("MFG:Canon;MDL:LBP2900;").language(), None);
        assert!(identity("CMD:PJL,PCL").knows_pjl() && !identity("CMD:PCL,PJLX").knows_pjl());
        assert_eq!(identity("COMMAND SET:PCL;").language(), Some(Language::Pcl));
    }

    #[test]
    fn the_owner_knows_better_if_the_printer_agrees_or_is_silent() {
        let for_owner = |commands: &str, wanted| identity(&["CMD:", commands, ";"].concat()).language_for(wanted);
        assert_eq!(for_owner("PCL,POSTSCRIPT", None), Some(Language::Pcl));
        assert_eq!(for_owner("PCL,POSTSCRIPT", Some(Language::PostScript)), Some(Language::PostScript));
        assert_eq!(for_owner("PCL", Some(Language::PostScript)), Some(Language::Pcl));
        assert_eq!(for_owner("GDI", Some(Language::PostScript)), None);
        assert_eq!(for_owner("", Some(Language::PostScript)), Some(Language::PostScript));
        assert_eq!(for_owner("", None), None);
    }

    /// The name is made from whatever a device sends.
    #[test]
    fn any_answer_is_read() {
        let text = "\u{1}\u{40}MFG:HP;CMD:PJL,PCL;MDL:É;SN:1;".as_bytes();
        for end in 0..=text.len() {
            Identity::from_usb(&text[..end]).name();
        }
        for at in 0..text.len() {
            for value in 0..=255 {
                let mut changed = text.to_vec();
                changed[at] = value;
                let identity = Identity::from_usb(&changed);
                assert!(!identity.name().contains('\0'));
                identity.language();
            }
        }
    }
}

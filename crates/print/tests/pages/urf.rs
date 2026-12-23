//! Reads URF, written from what CUPS does with it (`raster-stream.c`).

pub struct Sheet {
    pub bits: u8,
    pub space: u8,
    pub sides: u8,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub dots: Vec<u8>,
}

/// How many pages the document says it has, and those it has.
pub fn read(document: &[u8]) -> (u32, Vec<Sheet>) {
    let number = |bytes: &[u8]| u32::from_be_bytes(bytes[..4].try_into().unwrap());
    let rest = document.strip_prefix(b"UNIRAST\0").expect("not URF");
    let (count, mut rest) = (number(rest), &rest[4..]);
    let mut sheets = Vec::new();
    while !rest.is_empty() {
        let (head, behind) = rest.split_at(32);
        rest = behind;
        assert!(head[24..].iter().chain(&head[6..12]).all(|&byte| byte == 0));
        let mut sheet =
            Sheet { bits: head[0], space: head[1], sides: head[2], width: number(&head[12..]), height: number(&head[16..]), dpi: number(&head[20..]), dots: Vec::new() };
        let dot = usize::from(sheet.bits / 8);
        let mut lines = 0;
        while lines < sheet.height {
            let times = usize::from(rest[0]) + 1;
            rest = &rest[1..];
            let mut line = Vec::new();
            while line.len() < sheet.width as usize * dot {
                let kind = usize::from(rest[0]);
                let count = match kind {
                    0..128 => {
                        line.extend(rest[1..1 + dot].repeat(kind + 1));
                        dot
                    }
                    128 => panic!("the rest of the line is white"),
                    _ => {
                        let count = (257 - kind) * dot;
                        line.extend(&rest[1..1 + count]);
                        count
                    }
                };
                rest = &rest[1 + count..];
            }
            assert_eq!(line.len(), sheet.width as usize * dot);
            sheet.dots.extend(line.repeat(times));
            lines += times as u32;
        }
        assert_eq!(lines, sheet.height);
        sheets.push(sheet);
    }
    (count, sheets)
}

//! The layouts there are. Each is drawn as the keyboard is: four rows of keys for
//! every level, the digits, the rows of Q and A, and the lowest one, which begins
//! with the key between the left Shift and Z. A blank is a key without a character.
//!
//! They follow what Windows calls by the same names, which is what is printed on
//! the keys. The Italian one has `~` and `` ` `` besides, at the places where Linux
//! has them: on Windows they cannot be typed, and the command prompt needs them.

use super::layout::Layout;

/// No key has a character of this level.
const NONE: [&str; 4] = ["", "", "", ""];

/// Every layout. The first is in use when nothing was chosen.
pub static ALL: [Layout; 7] = [
    Layout {
        id: "us",
        name: "US",
        sign: "US",
        levels: [
            [r"`1234567890-=", r"qwertyuiop[]", r"asdfghjkl;'\", r"\zxcvbnm,./"],
            [r"~!@#$%^&*()_+", r"QWERTYUIOP{}", r#"ASDFGHJKL:"|"#, r"|ZXCVBNM<>?"],
            NONE,
            NONE,
        ],
        dead: &[],
        decimal: '.',
    },
    Layout {
        id: "us-intl",
        name: "US International",
        sign: "INT",
        levels: [
            [r"`1234567890-=", r"qwertyuiop[]", r"asdfghjkl;'\", r"\zxcvbnm,./"],
            [r"~!@#$%^&*()_+", r"QWERTYUIOP{}", r#"ASDFGHJKL:"|"#, r"|ZXCVBNM<>?"],
            [r" ¡²³¤€¼½¾‘’¥×", r"äåé®þüúíóö«»", r"áßð     ø¶´¬", r" æ ©  ñµç ¿"],
            [r" ¹  £       ÷", r"ÄÅÉ ÞÜÚÍÓÖ  ", r"Á§Ð     Ø°¨¦", r" Æ ¢  Ñ Ç  "],
        ],
        dead: &[(0, '`'), (0, '\''), (1, '~'), (1, '^'), (1, '"')],
        decimal: '.',
    },
    Layout {
        id: "uk",
        name: "UK",
        sign: "UK",
        levels: [
            [r"`1234567890-=", r"qwertyuiop[]", r"asdfghjkl;'#", r"\zxcvbnm,./"],
            [r#"¬!"£$%^&*()_+"#, r"QWERTYUIOP{}", r"ASDFGHJKL:@~", r"|ZXCVBNM<>?"],
            [r"¦   €        ", r"  é   úíó   ", r"á           ", r"           "],
            [r"             ", r"  É   ÚÍÓ   ", r"Á           ", r"           "],
        ],
        dead: &[],
        decimal: '.',
    },
    Layout {
        id: "it",
        name: "Italian",
        sign: "IT",
        levels: [
            [r"\1234567890'ì", r"qwertyuiopè+", r"asdfghjklòàù", r"<zxcvbnm,.-"],
            [r#"|!"£$%&/()=?^"#, r"QWERTYUIOPé*", r"ASDFGHJKLç°§", r">ZXCVBNM;:_"],
            [r"     €     `~", r"  €       []", r"         @# ", r"           "],
            [r"             ", r"          {}", r"            ", r"           "],
        ],
        dead: &[],
        decimal: ',',
    },
    Layout {
        id: "de",
        name: "German",
        sign: "DE",
        levels: [
            [r"^1234567890ß´", r"qwertzuiopü+", r"asdfghjklöä#", r"<yxcvbnm,.-"],
            [r#"°!"§$%&/()=?`"#, r"QWERTZUIOPÜ*", r"ASDFGHJKLÖÄ'", r">YXCVBNM;:_"],
            [r"  ²³   {[]}\ ", r"@ €        ~", r"            ", r"|      µ   "],
            NONE,
        ],
        dead: &[(0, '^'), (0, '´'), (1, '`')],
        decimal: ',',
    },
    Layout {
        id: "fr",
        name: "French",
        sign: "FR",
        levels: [
            [r#"²&é"'(-è_çà)="#, r"azertyuiop^$", r"qsdfghjklmù*", r"<wxcvbn,;:!"],
            [r" 1234567890°+", r"AZERTYUIOP¨£", r"QSDFGHJKLM%µ", r">WXCVBN?./§"],
            [r"  ~#{[|`\^@]}", r"  €        ¤", r"            ", r"           "],
            NONE,
        ],
        dead: &[(0, '^'), (1, '¨'), (2, '~'), (2, '`')],
        decimal: ',',
    },
    Layout {
        id: "es",
        name: "Spanish",
        sign: "ES",
        levels: [
            [r"º1234567890'¡", r"qwertyuiop`+", r"asdfghjklñ´ç", r"<zxcvbnm,.-"],
            [r#"ª!"·$%&/()=?¿"#, r"QWERTYUIOP^*", r"ASDFGHJKLÑ¨Ç", r">ZXCVBNM;:_"],
            [r"\|@#~€¬      ", r"  €       []", r"          {}", r"           "],
            NONE,
        ],
        dead: &[(0, '`'), (0, '´'), (1, '^'), (1, '¨'), (2, '~')],
        decimal: ',',
    },
];

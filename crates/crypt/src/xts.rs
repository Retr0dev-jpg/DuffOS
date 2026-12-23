//! AES-256 in XTS mode (IEEE 1619, NIST SP 800-38E).
//!
//! A unit has a number. Encrypted with one half of the key, it gives a value of
//! 128 bits, the *tweak*, which is doubled from one block of the unit to the
//! next (in the field the standard names, not as a number). A block is combined
//! with its tweak, encrypted with the other half of the key, and combined with
//! the tweak again. The standard ends with a rule for a block that is not whole;
//! there is none here.

use aes::Aes256;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

use crate::{UNIT, Units};

/// 16 bytes, which AES works on as a whole.
type Block = aes::Block;

/// The cipher of an encrypted disk. The keys are wiped from memory when it goes.
pub struct Xts {
    data: Aes256,
    tweak: Aes256,
}

impl Xts {
    /// The first half of the key is for the data, the second for the tweaks.
    pub fn new(key: &[u8; 64]) -> Self {
        let half = |number: usize| Aes256::new((&key.as_chunks::<32>().0[number]).into());
        Self {
            data: half(0),
            tweak: half(1),
        }
    }

    /// Encrypts or decrypts one unit, of any number of whole blocks.
    fn unit(&self, number: u128, blocks: &mut [Block], work: impl Fn(&Aes256, &mut [Block])) {
        let mut tweak = Array(number.to_le_bytes());
        self.tweak.encrypt_block(&mut tweak);
        let first = u128::from_le_bytes(tweak.0);
        // All blocks go to the cipher at once: it does several of them in the
        // time of one.
        combine(blocks, first);
        work(&self.data, blocks);
        combine(blocks, first);
    }
}

/// Combines each block with its tweak.
fn combine(blocks: &mut [Block], first: u128) {
    let mut tweak = first;
    for block in blocks {
        block.0 = (u128::from_le_bytes(block.0) ^ tweak).to_le_bytes();
        // Doubled in GF(2^128). No branch, so that the time says nothing about
        // the bit that is carried out.
        tweak = (tweak << 1) ^ ((tweak >> 127) * 0x87);
    }
}

fn blocks_of(unit: &mut [u8; UNIT]) -> &mut [Block] {
    Block::slice_as_chunks_mut(unit).0
}

impl Units for Xts {
    fn encrypt(&self, first: u64, units: &mut [[u8; UNIT]]) {
        for (number, unit) in (u128::from(first)..).zip(units) {
            self.unit(number, blocks_of(unit), |aes, blocks| aes.encrypt_blocks(blocks));
        }
    }

    fn decrypt(&self, first: u64, units: &mut [[u8; UNIT]]) {
        for (number, unit) in (u128::from(first)..).zip(units) {
            self.unit(number, blocks_of(unit), |aes, blocks| aes.decrypt_blocks(blocks));
        }
    }
}

#[cfg(test)]
mod tests {
    use xts_mode::{Xts128, get_tweak_default};

    use super::*;

    /// The five examples of IEEE 1619-2007, appendix B, for a key of 512 bits (10
    /// to 14): the number of the unit, and what becomes of a unit of 512 bytes that
    /// count from 0 to 255 twice.
    const EXAMPLES: [(u128, &str); 5] = [
        (
            0xff,
            "1c3b3a102f770386e4836c99e370cf9bea00803f5e482357a4ae12d414a3e63b5d31e276f8fe4a8d66b317f9ac683f44680a86ac35adfc33
             45befecb4bb188fd5776926c49a3095eb108fd1098baec70aaa66999a72a82f27d848b21d4a741b0c5cd4d5fff9dac89aeba122961d03a75
             7123e9870f8acf1000020887891429ca2a3e7a7d7df7b10355165c8b9a6d0a7de8b062c4500dc4cd120c0f7418dae3d0b5781c34803fa754
             21c790dfe1de1834f280d7667b327f6c8cd7557e12ac3a0f93ec05c52e0493ef31a12d3d9260f79a289d6a379bc70c50841473d1a8cc81ec
             583e9645e07b8d9670655ba5bbcfecc6dc3966380ad8fecb17b6ba02469a020a84e18e8f84252070c13e9f1f289be54fbc481457778f6160
             15e1327a02b140f1505eb309326d68378f8374595c849d84f4c333ec4423885143cb47bd71c5edae9be69a2ffeceb1bec9de244fbe15992b
             11b77c040f12bd8f6a975a44a0f90c29a9abc3d4d893927284c58754cce294529f8614dcd2aba991925fedc4ae74ffac6e333b93eb4aff04
             79da9a410e4450e0dd7ae4c6e2910900575da401fc07059f645e8b7e9bfdef33943054ff84011493c27b3429eaedb4ed5376441a77ed4385
             1ad77f16f541dfd269d50d6a5f14fb0aab1cbb4c1550be97f7ab4066193c4caa773dad38014bd2092fa755c824bb5e54c4f36ffda9fcea70
             b9c6e693e148c151",
        ),
        (
            0xffff,
            "77a31251618a15e6b92d1d66dffe7b50b50bad552305ba0217a610688eff7e11e1d0225438e093242d6db274fde801d4cae06f2092c728b2
             478559df58e837c2469ee4a4fa794e4bbc7f39bc026e3cb72c33b0888f25b4acf56a2a9804f1ce6d3d6e1dc6ca181d4b546179d55544aa77
             60c40d06741539c7e3cd9d2f6650b2013fd0eeb8c2b8e3d8d240ccae2d4c98320a7442e1c8d75a42d6e6cfa4c2eca1798d158c7aecdf8249
             0f24bb9b38e108bcda12c3faf9a21141c3613b58367f922aaa26cd22f23d708dae699ad7cb40a8ad0b6e2784973dcb605684c08b8d6998c6
             9aac049921871ebb65301a4619ca80ecb485a31d744223ce8ddc2394828d6a80470c092f5ba413c3378fa6054255c6f9df4495862bbb3287
             681f931b687c888abf844dfc8fc28331e579928cd12bd2390ae123cf03818d14dedde5c0c24c8ab018bfca75ca096f2d531f3d1619e785f1
             ada437cab92e980558b3dce1474afb75bfedbf8ff54cb2618e0244c9ac0d3c66fb51598cd2db11f9be39791abe447c63094f7c453b7ff87c
             b5bb36b7c79efb0872d17058b83b15ab0866ad8a58656c5a7e20dbdf308b2461d97c0ec0024a2715055249cf3b478ddd4740de654f75ca68
             6e0d7345c69ed50cdc2a8b332b1f8824108ac937eb050585608ee734097fc09054fbff89eeaeea791f4a7ab1f9868294a4f9e27b42af8100
             cb9d59cef9645803",
        ),
        (
            0xffffff,
            "e387aaa58ba483afa7e8eb469778317ecf4cf573aa9d4eac23f2cdf914e4e200a8b490e42ee646802dc6ee2b471b278195d60918ececb44b
             f79966f83faba0499298ebc699c0c8634715a320bb4f075d622e74c8c932004f25b41e361025b5a87815391f6108fc4afa6a05d9303c6ba6
             8a128a55705d415985832fdeaae6c8e19110e84d1b1f199a2692119edc96132658f09da7c623efcec712537a3d94c0bf5d7e352ec94ae579
             7fdb377dc1551150721adf15bd26a8efc2fcaad56881fa9e62462c28f30ae1ceaca93c345cf243b73f542e2074a705bd2643bb9f7cc79bb6
             e7091ea6e232df0f9ad0d6cf502327876d82207abf2115cdacf6d5a48f6c1879a65b115f0f8b3cb3c59d15dd8c769bc014795a1837f3901b
             5845eb491adfefe097b1fa30a12fc1f65ba22905031539971a10f2f36c321bb51331cdefb39e3964c7ef079994f5b69b2edd83a71ef54997
             1ee93f44eac3938fcdd61d01fa71799da3a8091c4c48aa9ed263ff0749df95d44fef6a0bb578ec69456aa5408ae32c7af08ad7ba8921287e
             3bbee31b767be06a0e705c864a769137df28292283ea81a2480241b44d9921cdbec1bc28dc1fda114bd8e5217ac9d8ebafa720e9da4f9ace
             231cc949e5b96fe76ffc21063fddc83a6b8679c00d35e09576a875305bed5f36ed242c8900dd1fa965bc950dfce09b132263a1eef52dd688
             8c309f5a7d712826",
        ),
        (
            0xffffffff,
            "bf53d2dade78e822a4d949a9bc6766b01b06a8ef70d26748c6a7fc36d80ae4c5520f7c4ab0ac8544424fa405162fef5a6b7f229498063618
             d39f0003cb5fb8d1c86b643497da1ff945c8d3bedeca4f479702a7a735f043ddb1d6aaade3c4a0ac7ca7f3fa5279bef56f82cd7a2f38672e
             824814e10700300a055e1630b8f1cb0e919f5e942010a416e2bf48cb46993d3cb6a51c19bacf864785a00bc2ecff15d350875b246ed53e68
             be6f55bd7e05cfc2b2ed6432198a6444b6d8c247fab941f569768b5c429366f1d3f00f0345b96123d56204c01c63b22ce78baf116e525ed9
             0fdea39fa469494d3866c31e05f295ff21fea8d4e6e13d67e47ce722e9698a1c1048d68ebcde76b86fcf976eab8aa9790268b7068e017a8b
             9b749409514f1053027fd16c3786ea1bac5f15cb79711ee2abe82f5cf8b13ae73030ef5b9e4457e75d1304f988d62dd6fc4b94ed38ba831d
             a4b7634971b6cd8ec325d9c61c00f1df73627ed3745a5e8489f3a95c69639c32cd6e1d537a85f75cc844726e8a72fc0077ad22000f1d5078
             f6b866318c668f1ad03d5a5fced5219f2eabbd0aa5c0f460d183f04404a0d6f469558e81fab24a167905ab4c7878502ad3e38fdbe62a4155
             6cec37325759533ce8f25f367c87bb5578d667ae93f9e2fd99bcbc5f2fbba88cf6516139420fcff3b7361d86322c4bd84c82f335abb152c4
             a93411373aaa8220",
        ),
        (
            0xffffffffff,
            "64497e5a831e4a932c09be3e5393376daa599548b816031d224bbf50a818ed2350eae7e96087c8a0db51ad290bd00c1ac1620857635bf246
             c176ab463be30b808da548081ac847b158e1264be25bb0910bbc92647108089415d45fab1b3d2604e8a8eff1ae4020cfa39936b66827b23f
             371b92200be90251e6d73c5f86de5fd4a950781933d79a28272b782a2ec313efdfcc0628f43d744c2dc2ff3dcb66999b50c7ca895b0c6479
             1eeaa5f29499fb1c026f84ce5b5c72ba1083cddb5ce45434631665c333b60b11593fb253c5179a2c8db813782a004856a1653011e93fb6d8
             76c18366dd8683f53412c0c180f9c848592d593f8609ca736317d356e13e2bff3a9f59cd9aeb19cd482593d8c46128bb32423b37a9adfb48
             2b99453fbe25a41bf6feb4aa0bef5ed24bf73c762978025482c13115e4015aac992e5613a3b5c2f685b84795cb6e9b2656d8c88157e52c42
             f978d8634c43d06fea928f2822e465aa6576e9bf419384506cc3ce3c54ac1a6f67dc66f3b30191e698380bc999b05abce19dc0c6dcc2dd00
             1ec535ba18deb2df1a101023108318c75dc98611a09dc48a0acdec676fabdf222f07e026f059b672b56e5cbc8e1d21bbd867dd9272120546
             81d70ea737134cdfce93b6f82ae22423274e58a0821cc5502e2d0ab4585e94de6975be5e0b4efce51cd3e70c25a1fbbbd609d273ad5b0d59
             631c531f6a0a57b9",
        ),
    ];

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: Vec<u8> = hex.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
        hex.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
    }

    /// The key of the examples: the digits of e and of pi.
    fn key() -> [u8; 64] {
        let digits = "2718281828459045235360287471352662497757247093699959574966967627
            3141592653589793238462643383279502884197169399375105820974944592";
        bytes(digits).try_into().unwrap()
    }

    /// Bytes nobody would call regular, the same ones each time.
    fn bytes_from(mut seed: u64) -> impl FnMut() -> u8 {
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 24) as u8
        }
    }

    #[test]
    fn the_examples_of_the_standard() {
        let xts = Xts::new(&key());
        let plain: Vec<u8> = (0..512).map(|at| at as u8).collect();
        for (number, encrypted) in EXAMPLES {
            let mut unit = plain.clone();
            xts.unit(number, Block::slice_as_chunks_mut(&mut unit).0, |aes, blocks| aes.encrypt_blocks(blocks));
            assert_eq!(unit, bytes(encrypted), "unit {number:#x}");
            xts.unit(number, Block::slice_as_chunks_mut(&mut unit).0, |aes, blocks| aes.decrypt_blocks(blocks));
            assert_eq!(unit, plain, "unit {number:#x}");
        }
    }

    #[test]
    fn units_of_a_disk_are_what_openssl_makes_of_them() {
        // Three units of 4096 bytes each, and the SHA-256 of what OpenSSL 3
        // encrypts them to.
        let examples = [
            (0, "729584d881bc8efaf42f7bd79208cc810a132a508a8da58eddbb89214053b81f"),
            (0xFFFF_FFFF, "8193660f9911eda1a41efee57e631fdf1d0b82f2d1b9b83143aea4d4f897d017"),
            (0x1234_5678_9ABC_DEF0, "f5fa4ce154299414af94b99e24dcfc88d34583c98ac0f9792ad2af79e2f4abc5"),
        ];
        let plain: [[u8; UNIT]; 3] =
            std::array::from_fn(|unit| std::array::from_fn(|at| {
                let at = unit * UNIT + at;
                (at * 31 + (at >> 8)) as u8
            }));
        let xts = Xts::new(&key());
        for (first, sum) in examples {
            let mut units = plain;
            xts.encrypt(first, &mut units);
            assert_eq!(duffos_pack::Sha256::of(units.as_flattened())[..], bytes(sum), "from unit {first:#x}");
            xts.decrypt(first, &mut units);
            assert!(units == plain, "from unit {first:#x}");
        }
    }

    #[test]
    fn it_does_what_another_implementation_does() {
        let mut next = bytes_from(0x1234_5678_9ABC_DEF1);
        for round in 0..200 {
            let key: [u8; 64] = std::array::from_fn(|_| next());
            let half = |number: usize| Aes256::new((&key.as_chunks::<32>().0[number]).into());
            let other = Xts128::new(half(0), half(1));
            let xts = Xts::new(&key);
            // Also the last number there is.
            let first = if round == 0 { u64::MAX } else { u64::from_le_bytes(std::array::from_fn(|_| next())) };
            let mut units = [[0; UNIT]; 2];
            units.as_flattened_mut().fill_with(&mut next);
            let mut others = units;
            xts.encrypt(first, &mut units);
            other.encrypt_area(others.as_flattened_mut(), UNIT, first.into(), get_tweak_default);
            assert!(units == others, "encrypting from {first:#x}");
            xts.decrypt(first, &mut units);
            other.decrypt_area(others.as_flattened_mut(), UNIT, first.into(), get_tweak_default);
            assert!(units == others, "decrypting from {first:#x}");
        }
    }

    #[test]
    fn the_same_text_looks_different_everywhere() {
        let mut units = vec![[0x20; UNIT]; 20];
        Xts::new(&key()).encrypt(7, &mut units);
        let mut blocks: Vec<&[u8; 16]> = units.as_flattened().as_chunks().0.iter().collect();
        blocks.sort();
        blocks.dedup();
        assert_eq!(blocks.len(), 20 * UNIT / 16);
    }
}

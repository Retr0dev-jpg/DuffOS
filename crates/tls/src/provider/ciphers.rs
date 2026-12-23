//! What a connection is encrypted with once both sides have the key.

use alloc::boxed::Box;
use core::marker::PhantomData;

use aes_gcm::aead::consts::{U12, U16};
use aes_gcm::aead::{AeadInOut, KeyInit, Tag};
use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20poly1305::ChaCha20Poly1305;
use rustls::crypto::cipher::{
    AeadKey, InboundOpaqueMessage, InboundPlainMessage, Iv, KeyBlockShape, MessageDecrypter, MessageEncrypter, Nonce,
    OutboundOpaqueMessage, OutboundPlainMessage, PrefixedPayload, Tls12AeadAlgorithm, Tls13AeadAlgorithm,
    UnsupportedOperationError, make_tls12_aad, make_tls13_aad,
};
use rustls::crypto::tls12::PrfUsingHmac;
use rustls::crypto::tls13::HkdfUsingHmac;
use rustls::crypto::{CipherSuiteCommon, KeyExchangeAlgorithm};
use rustls::{
    CipherSuite, ConnectionTrafficSecrets, ContentType, Error, ProtocolVersion, SignatureScheme, SupportedCipherSuite,
    Tls12CipherSuite, Tls13CipherSuite,
};

use super::hashes::{SHA256, SHA384};

/// All of them, the best one first.
pub(super) static SUITES: &[SupportedCipherSuite] = &[
    SupportedCipherSuite::Tls13(&TLS13_CHACHA20),
    SupportedCipherSuite::Tls13(&TLS13_AES_128),
    SupportedCipherSuite::Tls13(&TLS13_AES_256),
    SupportedCipherSuite::Tls12(&ECDSA_CHACHA20),
    SupportedCipherSuite::Tls12(&RSA_CHACHA20),
    SupportedCipherSuite::Tls12(&ECDSA_AES_128),
    SupportedCipherSuite::Tls12(&RSA_AES_128),
    SupportedCipherSuite::Tls12(&ECDSA_AES_256),
    SupportedCipherSuite::Tls12(&RSA_AES_256),
];

/// AES in this form gives something away of what it hides after a great many
/// records with one key (RFC 8446, 5.5). A new key is made long before that.
const RECORDS_OF_AES: u64 = 1 << 24;
/// ChaCha20 does not, before the numbers of the records run out.
const RECORDS_OF_CHACHA20: u64 = u64::MAX;

static TLS13_CHACHA20: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        hash_provider: &SHA256,
        confidentiality_limit: RECORDS_OF_CHACHA20,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA256),
    aead_alg: &Modern::<ChaCha20Poly1305>(PhantomData),
    quic: None,
};
static TLS13_AES_128: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_128_GCM_SHA256,
        hash_provider: &SHA256,
        confidentiality_limit: RECORDS_OF_AES,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA256),
    aead_alg: &Modern::<Aes128Gcm>(PhantomData),
    quic: None,
};
static TLS13_AES_256: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_256_GCM_SHA384,
        hash_provider: &SHA384,
        confidentiality_limit: RECORDS_OF_AES,
    },
    hkdf_provider: &HkdfUsingHmac(&SHA384),
    aead_alg: &Modern::<Aes256Gcm>(PhantomData),
    quic: None,
};

/// How a server of TLS 1.2 may sign its half of the key.
const BY_ECDSA: &[SignatureScheme] = &[SignatureScheme::ECDSA_NISTP256_SHA256, SignatureScheme::ECDSA_NISTP384_SHA384];
const BY_RSA: &[SignatureScheme] = &[
    SignatureScheme::RSA_PSS_SHA256,
    SignatureScheme::RSA_PSS_SHA384,
    SignatureScheme::RSA_PSS_SHA512,
    SignatureScheme::RSA_PKCS1_SHA256,
    SignatureScheme::RSA_PKCS1_SHA384,
    SignatureScheme::RSA_PKCS1_SHA512,
];

static ECDSA_CHACHA20: Tls12CipherSuite =
    with_chacha20(CipherSuite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, BY_ECDSA);
static RSA_CHACHA20: Tls12CipherSuite = with_chacha20(CipherSuite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256, BY_RSA);
static ECDSA_AES_128: Tls12CipherSuite = with_aes_128(CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, BY_ECDSA);
static RSA_AES_128: Tls12CipherSuite = with_aes_128(CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, BY_RSA);
static ECDSA_AES_256: Tls12CipherSuite = with_aes_256(CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384, BY_ECDSA);
static RSA_AES_256: Tls12CipherSuite = with_aes_256(CipherSuite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, BY_RSA);

const fn with_chacha20(suite: CipherSuite, sign: &'static [SignatureScheme]) -> Tls12CipherSuite {
    Tls12CipherSuite {
        common: CipherSuiteCommon { suite, hash_provider: &SHA256, confidentiality_limit: RECORDS_OF_CHACHA20 },
        prf_provider: &PrfUsingHmac(&SHA256),
        kx: KeyExchangeAlgorithm::ECDHE,
        sign,
        aead_alg: &Older::<ChaCha20Poly1305, 0>(PhantomData),
    }
}

const fn with_aes_128(suite: CipherSuite, sign: &'static [SignatureScheme]) -> Tls12CipherSuite {
    Tls12CipherSuite {
        common: CipherSuiteCommon { suite, hash_provider: &SHA256, confidentiality_limit: RECORDS_OF_AES },
        prf_provider: &PrfUsingHmac(&SHA256),
        kx: KeyExchangeAlgorithm::ECDHE,
        sign,
        aead_alg: &Older::<Aes128Gcm, SENT_ALONG>(PhantomData),
    }
}

const fn with_aes_256(suite: CipherSuite, sign: &'static [SignatureScheme]) -> Tls12CipherSuite {
    Tls12CipherSuite {
        common: CipherSuiteCommon { suite, hash_provider: &SHA384, confidentiality_limit: RECORDS_OF_AES },
        prf_provider: &PrfUsingHmac(&SHA384),
        kx: KeyExchangeAlgorithm::ECDHE,
        sign,
        aead_alg: &Older::<Aes256Gcm, SENT_ALONG>(PhantomData),
    }
}

/// How many bytes each record is numbered with, and how many show that
/// nobody has changed it. All the ciphers agree on that.
const NUMBER: usize = 12;
const SEAL: usize = 16;
/// What a record of TLS 1.2 with AES has of its number in front of it.
const SENT_ALONG: usize = 8;
/// More does not go into one record.
const MOST_IN_A_RECORD: usize = 16 * 1024;

/// A cipher as TLS uses them: with a number for each record, and a seal over
/// the record and what stands in front of it.
trait Cipher: AeadInOut<NonceSize = U12, TagSize = U16> + KeyInit + Send + Sync + 'static {
    /// The key is as long as [`KeyBlockShape`] or `key_len` said it has to
    /// be, or it would not have been handed over.
    fn with(key: &AeadKey) -> Self {
        Self::new_from_slice(key.as_ref()).expect("a key of the right length")
    }

    /// Hides what is there and puts the seal behind it.
    fn seal(&self, number: Nonce, about: &[u8], record: &mut PrefixedPayload, from: usize) -> Result<(), Error> {
        let hidden = (&mut record.as_mut()[from..]).into();
        let seal = self.encrypt_inout_detached(&number.0.into(), about, hidden).map_err(|_| Error::EncryptError)?;
        record.extend_from_slice(&seal);
        Ok(())
    }

    /// Takes the seal off the end and shows what was hidden. Says how much it
    /// is; it stands at the beginning of `record`. `about` is what stood in
    /// front, for a record with that much in it.
    fn open<const N: usize>(
        &self,
        number: Nonce,
        about: impl FnOnce(usize) -> [u8; N],
        record: &mut [u8],
    ) -> Result<usize, Error> {
        // Whoever stands between the two ends can cut a record as short as he
        // likes.
        let length = record.len().checked_sub(SEAL).ok_or(Error::DecryptError)?;
        let (hidden, seal) = record.split_at_mut(length);
        let seal = Tag::<Self>::try_from(&*seal).map_err(|_| Error::DecryptError)?;
        self.decrypt_inout_detached(&number.0.into(), &about(length), hidden.into(), &seal)
            .map_err(|_| Error::DecryptError)?;
        Ok(length)
    }
}

impl Cipher for ChaCha20Poly1305 {}
impl Cipher for Aes128Gcm {}
impl Cipher for Aes256Gcm {}

/// A cipher in TLS 1.3.
struct Modern<C>(PhantomData<C>);

impl<C: Cipher> Tls13AeadAlgorithm for Modern<C> {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        Box::new(ModernRecords { cipher: C::with(&key), iv })
    }

    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        Box::new(ModernRecords { cipher: C::with(&key), iv })
    }

    fn key_len(&self) -> usize {
        C::key_size()
    }

    // For kernels that encrypt by themselves. This one does not.
    fn extract_keys(&self, _: AeadKey, _: Iv) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Err(UnsupportedOperationError)
    }
}

struct ModernRecords<C> {
    cipher: C,
    iv: Iv,
}

impl<C: Cipher> MessageEncrypter for ModernRecords<C> {
    fn encrypt(&mut self, message: OutboundPlainMessage<'_>, count: u64) -> Result<OutboundOpaqueMessage, Error> {
        let length = self.encrypted_payload_len(message.payload.len());
        let mut record = PrefixedPayload::with_capacity(length);
        record.extend_from_chunks(&message.payload);
        // What kind of record it is, is hidden as well.
        record.extend_from_slice(&message.typ.to_array());
        self.cipher.seal(Nonce::new(&self.iv, count), &make_tls13_aad(length), &mut record, 0)?;
        Ok(OutboundOpaqueMessage::new(ContentType::ApplicationData, ProtocolVersion::TLSv1_2, record))
    }

    fn encrypted_payload_len(&self, length: usize) -> usize {
        length + 1 + SEAL
    }
}

impl<C: Cipher> MessageDecrypter for ModernRecords<C> {
    fn decrypt<'a>(&mut self, mut message: InboundOpaqueMessage<'a>, count: u64) -> Result<InboundPlainMessage<'a>, Error> {
        let about = |length| make_tls13_aad(length + SEAL);
        let length = self.cipher.open(Nonce::new(&self.iv, count), about, &mut message.payload)?;
        message.payload.truncate(length);
        message.into_tls13_unpadded_message()
    }
}

/// A cipher in TLS 1.2. The number of a record is made of a part that nobody
/// sees and of one that stands in front of the record in `SENT` bytes; none
/// with ChaCha20, which came later.
struct Older<C, const SENT: usize>(PhantomData<C>);

impl<C: Cipher, const SENT: usize> Tls12AeadAlgorithm for Older<C, SENT> {
    fn encrypter(&self, key: AeadKey, unseen: &[u8], first: &[u8]) -> Box<dyn MessageEncrypter> {
        let mut iv = [0; NUMBER];
        iv[..NUMBER - SENT].copy_from_slice(unseen);
        iv[NUMBER - SENT..].copy_from_slice(first);
        Box::new(OlderRecords::<C, SENT> { cipher: C::with(&key), iv })
    }

    fn decrypter(&self, key: AeadKey, unseen: &[u8]) -> Box<dyn MessageDecrypter> {
        let mut iv = [0; NUMBER];
        iv[..NUMBER - SENT].copy_from_slice(unseen);
        Box::new(OlderRecords::<C, SENT> { cipher: C::with(&key), iv })
    }

    fn key_block_shape(&self) -> KeyBlockShape {
        KeyBlockShape {
            enc_key_len: C::key_size(),
            fixed_iv_len: NUMBER - SENT,
            explicit_nonce_len: SENT,
        }
    }

    fn extract_keys(&self, _: AeadKey, _: &[u8], _: &[u8]) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Err(UnsupportedOperationError)
    }
}

struct OlderRecords<C, const SENT: usize> {
    cipher: C,
    iv: [u8; NUMBER],
}

impl<C: Cipher, const SENT: usize> MessageEncrypter for OlderRecords<C, SENT> {
    fn encrypt(&mut self, message: OutboundPlainMessage<'_>, count: u64) -> Result<OutboundOpaqueMessage, Error> {
        let mut record = PrefixedPayload::with_capacity(self.encrypted_payload_len(message.payload.len()));
        let number = Nonce::new(&self.iv.into(), count);
        record.extend_from_slice(&number.0[NUMBER - SENT..]);
        record.extend_from_chunks(&message.payload);
        let about = make_tls12_aad(count, message.typ, message.version, message.payload.len());
        self.cipher.seal(number, &about, &mut record, SENT)?;
        Ok(OutboundOpaqueMessage::new(message.typ, message.version, record))
    }

    fn encrypted_payload_len(&self, length: usize) -> usize {
        SENT + length + SEAL
    }
}

impl<C: Cipher, const SENT: usize> MessageDecrypter for OlderRecords<C, SENT> {
    fn decrypt<'a>(&mut self, mut message: InboundOpaqueMessage<'a>, count: u64) -> Result<InboundPlainMessage<'a>, Error> {
        let number = if SENT == 0 {
            Nonce::new(&self.iv.into(), count)
        } else {
            let mut number = self.iv;
            let sent = message.payload.get(..SENT).ok_or(Error::DecryptError)?;
            number[NUMBER - SENT..].copy_from_slice(sent);
            Nonce(number)
        };
        let (kind, version) = (message.typ, message.version);
        let about = |length| make_tls12_aad(count, kind, version, length);
        let length = self.cipher.open(number, about, &mut message.payload[SENT..])?;
        if length > MOST_IN_A_RECORD {
            return Err(Error::PeerSentOversizedRecord);
        }
        message.payload.copy_within(SENT..SENT + length, 0);
        message.payload.truncate(length);
        Ok(message.into_plain_message())
    }
}

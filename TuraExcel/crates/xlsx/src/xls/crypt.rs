//! Password-encrypted `.xls` workbooks ([MS-XLS] 2.2.10, [MS-OFFCRYPTO] 2.3.5 to 2.3.7): the
//! Workbook stream is decrypted here, whatever the scheme, and handed on as a plain workbook.
//!
//! - RC4 (version 1.1) and RC4 CryptoAPI (2.2 to 4.2): the key and the password check come from
//!   `craft-offcrypto`; the record data is decrypted with a cipher re-keyed every 1024 bytes of
//!   the stream.
//! - XOR obfuscation (Excel 2002 and 2003 could save it, and Excel 5.0/95 saved nothing else): the 16-byte XOR array of
//!   [MS-OFFCRYPTO] 2.3.7.2 from the password, checked against the key and verifier in FilePass,
//!   each data byte XORed with the array and rotated right by 5 bits (2.3.7.3). The array index
//!   of a data byte is its position in the stream plus the size of its record's data, modulo 16.
//!
//! Record headers, the data of BOF, FilePass, UsrExcl, FileLock, InterfaceHdr, RRDInfo and
//! RRDHead, and the stream position in BoundSheet8 stay in the clear. Without a password,
//! Excel's default one is tried first, as Excel does for a workbook protected only against
//! changes. The decrypted stream keeps every record where it was (the BoundSheet8 positions
//! still point at the sheets); its FilePass record is renamed to a type no reader knows.

use super::biff::{self, Cur};
use crate::DecryptError;

/// FilePass record type.
const FILEPASS: u16 = 0x002F;
/// What the FilePass record of a decrypted stream becomes: a type no BIFF8 record has.
const SPENT_FILEPASS: u16 = 0x0000;
/// Records whose data is never encrypted.
const CLEAR: [u16; 7] = [biff::BOF, FILEPASS, 0x0194, 0x0195, 0x00E1, 0x0196, 0x0138];
const BOUNDSHEET: u16 = 0x0085;
/// RC4 is re-keyed every this many bytes of the stream.
const BLOCK: usize = 1024;
/// The password Excel encrypts a workbook with when it has none of its own.
const DEFAULT_PASSWORD: &str = "VelvetSweatshop";
/// The largest Workbook stream read.
const MAX_STREAM: u64 = 1 << 30;

/// The Workbook stream of a compound file, when it has one.
pub(super) fn workbook_stream(bytes: &[u8]) -> Option<Vec<u8>> {
    let cf = craft_cfb::CompoundFile::open(bytes).ok()?;
    let id = cf.child(0, "Workbook").or_else(|| cf.child(0, "Book"))?;
    cf.read_capped(id, MAX_STREAM).ok()
}

/// The FilePass record of the workbook globals: its position in the stream and its data.
fn filepass(stream: &[u8]) -> Option<(usize, &[u8])> {
    biff::records(stream, 0).take_while(|r| r.id != biff::EOF).find(|r| r.id == FILEPASS).map(|r| (r.pos, r.data))
}

/// Whether a Workbook stream's globals hold a FilePass record.
pub(super) fn has_filepass(stream: &[u8]) -> bool {
    filepass(stream).is_some()
}

/// Whether the bytes are an `.xls` workbook encrypted with a password (its globals hold a
/// FilePass record).
pub fn is_encrypted_xls(bytes: &[u8]) -> bool {
    workbook_stream(bytes).is_some_and(|s| filepass(&s).is_some())
}

/// The plain workbook inside a password-encrypted `.xls` file: a compound file holding the
/// decrypted Workbook stream. Without `password`, Excel's default password is tried, and
/// [`DecryptError::WrongPassword`] then means a password is needed.
pub fn decrypt_xls(bytes: &[u8], password: Option<&str>) -> Result<Vec<u8>, DecryptError> {
    let mut stream = workbook_stream(bytes).ok_or_else(|| DecryptError::Malformed("no Workbook stream".into()))?;
    let (at, fp) = filepass(&stream).ok_or_else(|| DecryptError::Malformed("the workbook is not encrypted".into()))?;
    let mut c = Cur::new(fp);
    // An Excel 5.0/95 FilePass is the XOR key and verifier alone.
    let biff5 = biff::version(&stream) == Some(biff::BIFF5);
    let scheme = if biff5 { 0 } else { c.u16().ok_or_else(|| DecryptError::Malformed("truncated FilePass record".into()))? };
    let info = fp.get(2..).unwrap_or_default().to_vec();
    let password = password.unwrap_or(DEFAULT_PASSWORD);
    match scheme {
        0 => {
            let (key, verifier) = (c.u16(), c.u16());
            let (Some(key), Some(verifier)) = (key, verifier) else { return Err(DecryptError::Malformed("truncated FilePass record".into())) };
            let array = xor_array_checked(password, key, verifier).ok_or(DecryptError::WrongPassword)?;
            transform(&mut stream, |pos, size, b| (b ^ array[(pos + size) % 16]).rotate_right(5));
        }
        1 => {
            let (key, _) = craft_offcrypto::rc4::Key::open(&info, password)?;
            let keystream = rc4_keystream(&key, stream.len());
            transform(&mut stream, |pos, _, b| b ^ keystream.get(pos).copied().unwrap_or(0));
        }
        other => return Err(DecryptError::Malformed(format!("unknown encryption type {other}"))),
    }
    if let Some(id) = stream.get_mut(at..at + 2) {
        id.copy_from_slice(&SPENT_FILEPASS.to_le_bytes());
    }
    craft_cfb::write_streams(craft_cfb::Version::V3, &[("Workbook", &stream)]).map_err(|e| DecryptError::Malformed(e.to_string()))
}

/// Applies `f(position in the stream, record data size, byte)` to every encrypted data byte.
fn transform(stream: &mut [u8], f: impl Fn(usize, usize, u8) -> u8) {
    let spans: Vec<(usize, usize, usize)> = biff::records(stream, 0)
        .map(|r| {
            let start = r.pos + 4;
            let clear = if CLEAR.contains(&r.id) {
                r.data.len()
            } else if r.id == BOUNDSHEET {
                4.min(r.data.len())
            } else {
                0
            };
            (start + clear, start + r.data.len(), r.data.len())
        })
        .collect();
    for (from, to, size) in spans {
        for pos in from..to {
            if let Some(b) = stream.get_mut(pos) {
                *b = f(pos, size, *b);
            }
        }
    }
}

/// The RC4 keystream over `len` bytes of the stream, re-keyed at every 1024-byte boundary.
fn rc4_keystream(key: &craft_offcrypto::rc4::Key, len: usize) -> Vec<u8> {
    let mut ks = vec![0u8; len];
    for (n, chunk) in ks.chunks_mut(BLOCK).enumerate() {
        let Ok(block) = u32::try_from(n) else { break };
        key.cipher(block).apply(chunk);
    }
    ks
}

// ---------------------------------------------------------------------------------------------
// XOR obfuscation ([MS-OFFCRYPTO] 2.3.7.1, 2.3.7.2)

const PAD: [u8; 15] = [0xBB, 0xFF, 0xFF, 0xBA, 0xFF, 0xFF, 0xB9, 0x80, 0x00, 0xBE, 0x0F, 0x00, 0xBF, 0x0F, 0x00];
const INITIAL_CODE: [u16; 15] =
    [0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9, 0x280C, 0xA96A, 0x4EC3];
const XOR_MATRIX: [u16; 105] = [
    0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09, 0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7, 0x9DCF, 0x2BBF, 0x4563, 0x8AC6, 0x05AD, 0x0B5A,
    0x16B4, 0x2D68, 0x5AD0, 0x0375, 0x06EA, 0x0DD4, 0x1BA8, 0x3750, 0x6EA0, 0xDD40, 0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5, 0x6F45,
    0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A, 0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC, 0x5FD9, 0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4,
    0x7B68, 0xF6D0, 0xB861, 0x60E3, 0xC1C6, 0x93AD, 0x377B, 0x6EF6, 0xDDEC, 0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10, 0xAA51, 0x4483,
    0x8906, 0x022D, 0x045A, 0x08B4, 0x1168, 0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C, 0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6,
    0x1DAD, 0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373, 0x06E6, 0x0DCC, 0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4,
];

/// The password as the single-byte string XOR obfuscation works on ([MS-OFFCRYPTO] 2.3.7.4,
/// the second method): the low byte of each UTF-16 unit, or the high byte when the low one is
/// zero, at most 15 characters.
pub(super) fn xor_password(password: &str) -> Vec<u8> {
    password.encode_utf16().map(|u| if u & 0xFF != 0 { (u & 0xFF) as u8 } else { (u >> 8) as u8 }).take(15).collect()
}

/// CreatePasswordVerifier_Method1.
pub(super) fn xor_verifier(pw: &[u8]) -> u16 {
    let len = u8::try_from(pw.len()).unwrap_or(15);
    let mut v: u16 = 0;
    for &b in pw.iter().rev().chain(std::iter::once(&len)) {
        let high = u16::from(v & 0x4000 != 0);
        v = (high | ((v << 1) & 0x7FFF)) ^ u16::from(b);
    }
    v ^ 0xCE4B
}

/// CreateXorKey_Method1. `pw` is 1 to 15 bytes.
pub(super) fn xor_key(pw: &[u8]) -> u16 {
    let mut key = pw.len().checked_sub(1).and_then(|i| INITIAL_CODE.get(i)).copied().unwrap_or(0);
    let mut element = 0x68usize;
    for &ch in pw.iter().rev() {
        let mut ch = ch;
        for _ in 0..7 {
            if ch & 0x40 != 0 {
                key ^= XOR_MATRIX.get(element).copied().unwrap_or(0);
            }
            ch = ch.wrapping_mul(2);
            element = element.saturating_sub(1);
        }
    }
    key
}

/// CreateXorArray_Method1. `pw` is 1 to 15 bytes; anything else gives no array (zeros).
pub(super) fn xor_array(pw: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    if pw.is_empty() || pw.len() > 15 {
        return out;
    }
    let [lo, hi] = xor_key(pw).to_le_bytes();
    let xor_ror = |a: u8, b: u8| (a ^ b).rotate_right(1);
    let at = |i: usize| pw.get(i).copied().unwrap_or(0);
    let pad_at = |i: usize| PAD.get(i).copied().unwrap_or(0);
    let mut put = |i: usize, v: u8| {
        if let Some(o) = out.get_mut(i) {
            *o = v;
        }
    };
    let mut i = pw.len();
    if i % 2 == 1 {
        put(i, xor_ror(pad_at(0), hi));
        i -= 1;
        put(i, xor_ror(at(pw.len() - 1), lo));
    }
    while i > 0 {
        i -= 1;
        put(i, xor_ror(at(i), hi));
        i -= 1;
        put(i, xor_ror(at(i), lo));
    }
    let (mut i, mut pad) = (15usize, 15 - pw.len());
    while pad > 0 {
        put(i, xor_ror(pad_at(pad), hi));
        i -= 1;
        pad -= 1;
        put(i, xor_ror(pad_at(pad), lo));
        if pad == 0 {
            break;
        }
        i -= 1;
        pad -= 1;
    }
    out
}

/// The XOR array of `password` when it matches the key and verifier FilePass stores.
fn xor_array_checked(password: &str, key: u16, verifier: u16) -> Option<[u8; 16]> {
    let pw = xor_password(password);
    (!pw.is_empty() && xor_key(&pw) == key && xor_verifier(&pw) == verifier).then(|| xor_array(&pw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use turaexcel_core::{CellRef, Value};

    fn rec(id: u16, data: &[u8]) -> Vec<u8> {
        [&id.to_le_bytes()[..], &(data.len() as u16).to_le_bytes(), data].concat()
    }

    /// A BIFF8 (or BIFF5) stream with an XOR FilePass for `password`, its record data
    /// obfuscated as [MS-OFFCRYPTO] 2.3.7.3 encrypts it.
    fn xor_book(password: &str, vers: u16) -> Vec<u8> {
        let pw = xor_password(password);
        let filepass = if vers == biff::BIFF5 {
            [xor_key(&pw).to_le_bytes(), xor_verifier(&pw).to_le_bytes()].concat()
        } else {
            [&[0u8, 0][..], &xor_key(&pw).to_le_bytes(), &xor_verifier(&pw).to_le_bytes()].concat()
        };
        let bof = |dt: u16| rec(biff::BOF, &[vers.to_le_bytes(), dt.to_le_bytes(), [0xBB, 0x0D], [0xCC, 0x07]].concat());
        let boundsheet = |pos: u32| {
            let name: &[u8] = if vers == biff::BIFF5 { b"\x06Sheet1" } else { b"\x06\x00Sheet1" };
            rec(0x0085, &[&pos.to_le_bytes()[..], &[0, 0], name].concat())
        };
        let globals = |pos: u32| [bof(5), rec(FILEPASS, &filepass), boundsheet(pos), rec(biff::EOF, &[])].concat();
        let number = rec(0x0203, &[&[0u8, 0, 0, 0, 0, 0][..], &7.5f64.to_le_bytes()].concat());
        let sheet = [bof(0x10), number, rec(biff::EOF, &[])].concat();
        let mut stream = [globals(globals(0).len() as u32), sheet].concat();
        let array = xor_array(&pw);
        transform(&mut stream, |pos, size, b| b.rotate_left(5) ^ array[(pos + size) % 16]);
        stream
    }

    fn file(stream: &[u8], name: &str) -> Vec<u8> {
        craft_cfb::write_streams(craft_cfb::Version::V3, &[(name, stream)]).unwrap()
    }

    #[test]
    fn opens_xor_obfuscated_workbooks_with_their_password() {
        for (vers, name) in [(0x0600, "Workbook"), (biff::BIFF5, "Book")] {
            let f = file(&xor_book("Passw0rd", vers), name);
            assert!(is_encrypted_xls(&f));
            assert_eq!(decrypt_xls(&f, Some("other")), Err(DecryptError::WrongPassword));
            assert_eq!(decrypt_xls(&f, None), Err(DecryptError::WrongPassword));
            let (wb, _) = crate::read_xls(&decrypt_xls(&f, Some("Passw0rd")).unwrap()).unwrap();
            assert_eq!(wb.sheets[0].name, "Sheet1");
            assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.5));
        }
        // The default password opens a workbook encrypted with it without asking.
        let (wb, _) = crate::read_xls(&file(&xor_book("VelvetSweatshop", 0x0600), "Workbook")).unwrap();
        assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(7.5));
    }

    #[test]
    fn xor_verifier_is_the_legacy_password_hash() {
        for pw in ["a", "test", "Passw0rd", "fifteen-chars!!"] {
            assert_eq!(xor_verifier(&xor_password(pw)), turaexcel_model::password::legacy_hash(pw), "{pw}");
        }
        assert_eq!(xor_password("0123456789abcdefgh").len(), 15);
        // Every byte of the array is set from the password or the pad, for odd and even lengths.
        assert_ne!(xor_array(b"abc"), xor_array(b"abcd"));
        assert_eq!(xor_array(b""), [0; 16]);
    }
}

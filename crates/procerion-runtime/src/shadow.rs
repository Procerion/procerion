//! Login with the device's own users: a name and password are checked against `/etc/shadow`,
//! the users the PFC's web-based management shows under Users. Nothing is stored by the
//! runtime; a password changed on the device applies to the next login.
//!
//! The hashes are SHA-crypt (`$6$` SHA-512, `$5$` SHA-256), written here from Ulrich
//! Drepper's public specification "Unix crypt using SHA-256 and SHA-512". Other kinds (MD5
//! `$1$`, bcrypt, yescrypt) are refused and named in the log, without any secret.
use sha2::{Digest, Sha256, Sha512};
use std::path::Path;

/// The system's password file.
pub const SHADOW: &str = "/etc/shadow";

/// Why a login with a system user did not succeed. The password never appears in it.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// The name is not one of the allowed users, has no entry, a locked account or a wrong
    /// password. One answer for all, so a client cannot tell them apart.
    Denied,
    /// The account's hash is of a kind this runtime cannot check (for the log).
    Unsupported(String),
    /// The password file could not be read (for the log).
    Unreadable(String),
}

/// Checks `user` and `password` against `shadow` for one of `allowed`.
pub fn check(shadow: &Path, allowed: &[String], user: &str, password: &str) -> Result<(), Refusal> {
    if !allowed.iter().any(|a| a == user) {
        return Err(Refusal::Denied);
    }
    let text = std::fs::read_to_string(shadow).map_err(|e| Refusal::Unreadable(format!("{}: {e}", shadow.display())))?;
    let hash = text
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            (fields.next() == Some(user)).then(|| fields.next().unwrap_or("").to_owned())
        })
        .ok_or(Refusal::Denied)?;
    verify(&hash, password)
}

/// Whether `password` matches a `/etc/shadow` hash field.
pub fn verify(hash: &str, password: &str) -> Result<(), Refusal> {
    let kind = match hash.split('$').nth(1) {
        Some("6") if hash.starts_with("$6$") => Kind::Sha512,
        Some("5") if hash.starts_with("$5$") => Kind::Sha256,
        // Locked or passwordless accounts ("!", "*", "") never log in.
        _ if !hash.starts_with('$') => return Err(Refusal::Denied),
        Some(other) => return Err(Refusal::Unsupported(format!("${other}$"))),
        None => return Err(Refusal::Denied),
    };
    let mut rest = &hash[3..];
    let mut rounds = 5000;
    if let Some(after) = rest.strip_prefix("rounds=") {
        let (number, tail) = after.split_once('$').ok_or(Refusal::Denied)?;
        rounds = number.parse::<u32>().map_err(|_| Refusal::Denied)?.clamp(1000, 999_999_999);
        rest = tail;
    }
    let (salt, expected) = rest.split_once('$').ok_or(Refusal::Denied)?;
    let salt = &salt.as_bytes()[..salt.len().min(16)];
    let computed = match kind {
        Kind::Sha512 => encode(&sha_crypt::<Sha512>(password.as_bytes(), salt, rounds), &SHA512_ORDER),
        Kind::Sha256 => encode(&sha_crypt::<Sha256>(password.as_bytes(), salt, rounds), &SHA256_ORDER),
    };
    // Constant time over the encoded hash.
    let (a, b) = (computed.as_bytes(), expected.as_bytes());
    let mut difference = (a.len() != b.len()) as u8;
    for i in 0..a.len().min(b.len()) {
        difference |= a[i] ^ b[i];
    }
    if difference == 0 {
        Ok(())
    } else {
        Err(Refusal::Denied)
    }
}

/// Rounds for a hash the runtime makes itself (its own users, runtime v0.70.0): about a tenth of
/// a second on a PFC200, so guessing is slow while a login stays quick.
pub const ROUNDS: u32 = 50_000;

/// A SHA-512 crypt hash of `password` with a random salt, in the `/etc/shadow` form that
/// [`verify`] reads.
pub fn hash(password: &str) -> Result<String, String> {
    const ALPHABET: &[u8; 64] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random).map_err(|e| format!("no random numbers: {e}"))?;
    let salt: String = random.iter().map(|b| ALPHABET[(*b & 63) as usize] as char).collect();
    let digest = sha_crypt::<Sha512>(password.as_bytes(), salt.as_bytes(), ROUNDS);
    Ok(format!("$6$rounds={ROUNDS}${salt}${}", encode(&digest, &SHA512_ORDER)))
}

enum Kind {
    Sha512,
    Sha256,
}

/// The digest of SHA-crypt (steps 1–21 of the specification).
fn sha_crypt<D: Digest>(key: &[u8], salt: &[u8], rounds: u32) -> Vec<u8> {
    let size = <D as Digest>::output_size();
    let b = D::new().chain_update(key).chain_update(salt).chain_update(key).finalize();
    let mut a = D::new().chain_update(key).chain_update(salt);
    let mut left = key.len();
    while left > size {
        a.update(&b);
        left -= size;
    }
    a.update(&b[..left]);
    let mut bits = key.len();
    while bits > 0 {
        if bits & 1 != 0 {
            a.update(&b);
        } else {
            a.update(key);
        }
        bits >>= 1;
    }
    let a = a.finalize();
    let mut dp = D::new();
    for _ in 0..key.len() {
        dp.update(key);
    }
    let p = repeat(&dp.finalize(), key.len());
    let mut ds = D::new();
    for _ in 0..16 + a[0] as usize {
        ds.update(salt);
    }
    let s = repeat(&ds.finalize(), salt.len());
    let mut c = a.to_vec();
    for round in 0..rounds {
        let mut ctx = D::new();
        if round & 1 != 0 {
            ctx.update(&p);
        } else {
            ctx.update(&c);
        }
        if round % 3 != 0 {
            ctx.update(&s);
        }
        if round % 7 != 0 {
            ctx.update(&p);
        }
        if round & 1 != 0 {
            ctx.update(&c);
        } else {
            ctx.update(&p);
        }
        c = ctx.finalize().to_vec();
    }
    c
}

fn repeat(digest: &[u8], length: usize) -> Vec<u8> {
    digest.iter().copied().cycle().take(length).collect()
}

/// The byte triples of the final encoding (step 22), most significant first. A missing byte
/// is written as `None`.
type Order = [(Option<usize>, Option<usize>, usize, usize)];

const SHA512_ORDER: [(Option<usize>, Option<usize>, usize, usize); 22] = {
    let mut order = [(None, None, 63, 2); 22];
    let triples = [
        (0, 21, 42), (22, 43, 1), (44, 2, 23), (3, 24, 45), (25, 46, 4), (47, 5, 26), (6, 27, 48),
        (28, 49, 7), (50, 8, 29), (9, 30, 51), (31, 52, 10), (53, 11, 32), (12, 33, 54),
        (34, 55, 13), (56, 14, 35), (15, 36, 57), (37, 58, 16), (59, 17, 38), (18, 39, 60),
        (40, 61, 19), (62, 20, 41),
    ];
    let mut i = 0;
    while i < 21 {
        order[i] = (Some(triples[i].0), Some(triples[i].1), triples[i].2, 4);
        i += 1;
    }
    order
};

const SHA256_ORDER: [(Option<usize>, Option<usize>, usize, usize); 11] = [
    (Some(0), Some(10), 20, 4), (Some(21), Some(1), 11, 4), (Some(12), Some(22), 2, 4),
    (Some(3), Some(13), 23, 4), (Some(24), Some(4), 14, 4), (Some(15), Some(25), 5, 4),
    (Some(6), Some(16), 26, 4), (Some(27), Some(7), 17, 4), (Some(18), Some(28), 8, 4),
    (Some(9), Some(19), 29, 4), (None, Some(31), 30, 3),
];

fn encode(digest: &[u8], order: &Order) -> String {
    const ALPHABET: &[u8; 64] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut out = String::new();
    for &(high, middle, low, count) in order {
        let byte = |i: Option<usize>| i.map_or(0, |i| digest[i] as u32);
        let mut word = (byte(high) << 16) | (byte(middle) << 8) | digest[low] as u32;
        for _ in 0..count {
            out.push(ALPHABET[(word & 0x3f) as usize] as char);
            word >>= 6;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples from the specification.
    #[test]
    fn sha_crypt_matches_the_specification() {
        for (hash, password) in [
            ("$6$saltstring$svn8UoSVapNtMuq1ukKS4tPQd8iKwSMHWjl/O817G3uBnIFNjnQJuesI68u4OTLiBFdcbYEdFCoEOfaS35inz1", "Hello world!"),
            ("$6$rounds=10000$saltstringsaltst$OW1/O6BYHV6BcXZu8QVeXbDWra3Oeqh0sbHbbMCVNSnCM/UrjmM0Dp8vOuZeHBy/YTBmSK6H9qs/y3RnOaw5v.", "Hello world!"),
            ("$6$rounds=5000$toolongsaltstrin$lQ8jolhgVRVhY4b5pZKaysCLi0QBxGoNeKQzQ3glMhwllF7oGDZxUhx1yxdYcz/e1JSbq3y6JMxxl8audkUEm0", "This is just a test"),
            ("$5$saltstring$5B8vYYiY.CVt1RlTTf8KbXBH3hsxY/GNooZaBBGWEc5", "Hello world!"),
            ("$5$rounds=10000$saltstringsaltst$3xv.VbSHBb41AL9AvLeujZkZRBAwqFMz2.opqey6IcA", "Hello world!"),
            ("$5$rounds=5000$toolongsaltstrin$Un/5jzAHMgOGZ5.mWJpuVolil07guHPvOW8mGRcvxa5", "This is just a test"),
            ("$5$rounds=77777$short$JiO1O3ZpDAxGJeaDIuqCoEFysAe1mZNJRs3pw0KQRd/", "we have a short salt string but not a short password"),
            ("$5$rounds=1000$roundstoolow$yfvwcWrQ8l/K0DAWyuPMDNHpIVlTQebY9l/gL972bIC", "the minimum number is still observed"),
        ] {
            assert_eq!(verify(hash, password), Ok(()), "{hash}");
            assert_eq!(verify(hash, "wrong"), Err(Refusal::Denied), "{hash}");
        }
    }

    #[test]
    fn a_hash_made_here_is_checked_and_salted() {
        let one = hash("korrekt hest").unwrap();
        let two = hash("korrekt hest").unwrap();
        assert!(one.starts_with("$6$rounds=50000$"));
        assert_ne!(one, two);
        assert_eq!(verify(&one, "korrekt hest"), Ok(()));
        assert_eq!(verify(&two, "korrekt hest"), Ok(()));
        assert_eq!(verify(&one, "korrekt hest!"), Err(Refusal::Denied));
    }

    #[test]
    fn locked_unknown_and_unsupported_accounts_do_not_log_in() {
        assert_eq!(verify("!", ""), Err(Refusal::Denied));
        assert_eq!(verify("*", "x"), Err(Refusal::Denied));
        assert_eq!(verify("", ""), Err(Refusal::Denied));
        assert_eq!(verify("$y$j9T$abc$def", "x"), Err(Refusal::Unsupported("$y$".into())));
        assert_eq!(verify("$1$abc$def", "x"), Err(Refusal::Unsupported("$1$".into())));
    }

    #[test]
    fn only_allowed_users_are_looked_up() {
        let dir = tempfile::tempdir().unwrap();
        let shadow = dir.path().join("shadow");
        std::fs::write(
            &shadow,
            "root:$5$saltstring$5B8vYYiY.CVt1RlTTf8KbXBH3hsxY/GNooZaBBGWEc5:19000:0:99999:7:::\n\
             admin:$5$saltstring$5B8vYYiY.CVt1RlTTf8KbXBH3hsxY/GNooZaBBGWEc5:19000:0:99999:7:::\n\
             user:!:19000::::::\n",
        )
        .unwrap();
        let allowed = vec!["admin".to_owned(), "user".to_owned(), "ghost".to_owned()];
        assert_eq!(check(&shadow, &allowed, "admin", "Hello world!"), Ok(()));
        assert_eq!(check(&shadow, &allowed, "admin", "hello world!"), Err(Refusal::Denied));
        // root has the same password but is not allowed.
        assert_eq!(check(&shadow, &allowed, "root", "Hello world!"), Err(Refusal::Denied));
        assert_eq!(check(&shadow, &allowed, "user", ""), Err(Refusal::Denied));
        assert_eq!(check(&shadow, &allowed, "ghost", "x"), Err(Refusal::Denied));
        assert!(matches!(
            check(&dir.path().join("missing"), &allowed, "admin", "x"),
            Err(Refusal::Unreadable(_))
        ));
    }
}

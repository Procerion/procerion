//! Plugin API v1.15: the certificates a runtime presents on its control port
//! (`runtime.certificate`), so a user can see and trust them before the first login. The
//! adapter connects without trusting anything, records the chain, sends nothing and closes.
//! The host shows each certificate (names, validity, SHA-256 fingerprint) and, when the user
//! accepts, keeps the chain's own CA as the trusted one, as if it had been chosen as a file.
use serde::{Deserialize, Serialize};

pub const CERTIFICATE_METHOD: &str = "runtime.certificate";
/// Most certificates one chain may have.
pub const MAX_CERTIFICATES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateRequest {
    /// The runtime's endpoint, as for `runtime.connect` (`tls://host:port`).
    pub endpoint: String,
}

/// One certificate as the runtime presented it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentedCertificate {
    /// The certificate itself, PEM.
    pub pem: String,
    /// Common names (or the whole name when it has none).
    pub subject: String,
    pub issuer: String,
    /// Validity, `YYYY-MM-DD`.
    pub not_before: String,
    pub not_after: String,
    /// It may sign other certificates (basic constraints).
    pub ca: bool,
    /// SHA-256 of the DER bytes, `AB:CD:…`.
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateChain {
    /// The server's certificate first, then those that signed it.
    pub certificates: Vec<PresentedCertificate>,
}

impl CertificateChain {
    pub fn check(&self) -> Result<(), String> {
        if self.certificates.is_empty() || self.certificates.len() > MAX_CERTIFICATES {
            return Err(procerion_i18n::tr("Invalid certificate chain").into());
        }
        if self
            .certificates
            .iter()
            .any(|c| c.pem.len() > 64 * 1024 || !c.pem.contains("BEGIN CERTIFICATE"))
        {
            return Err(procerion_i18n::tr("Invalid certificate in the chain").into());
        }
        Ok(())
    }

    /// The certificate to trust: the chain's own CA (a CA that signed itself), if the
    /// runtime sent it.
    pub fn authority(&self) -> Option<&PresentedCertificate> {
        self.certificates
            .iter()
            .skip(1)
            .rev()
            .find(|c| c.ca && c.subject == c.issuer)
    }
}

/// One DER element: its tag, its content and what follows it.
fn element(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first & 0x80 == 0 {
        (first as usize, rest)
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 3 || rest.len() < count {
            return None;
        }
        let length = rest[..count].iter().fold(0usize, |n, b| (n << 8) | *b as usize);
        (length, &rest[count..])
    };
    if rest.len() < length {
        return None;
    }
    Some((tag, &rest[..length], &rest[length..]))
}

/// The elements of a SEQUENCE's or SET's content.
fn elements(mut data: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let (tag, content, rest) = element(data)?;
        found.push((tag, content));
        data = rest;
    }
    Some(found)
}

/// A Name's common names, joined; the other values when it has none.
fn name(data: &[u8]) -> Option<String> {
    const COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03];
    let mut common = Vec::new();
    let mut other = Vec::new();
    for (_, set) in elements(data)? {
        for (_, pair) in elements(set)? {
            let parts = elements(pair)?;
            let (oid, value) = (parts.first()?.1, parts.get(1)?.1);
            let text = String::from_utf8_lossy(value).into_owned();
            if oid == COMMON_NAME {
                common.push(text);
            } else {
                other.push(text);
            }
        }
    }
    Some(if common.is_empty() { other } else { common }.join(", "))
}

/// The first common name in a DER certificate's subject, if it is text. OPC UA names the files
/// of its certificate lists by it (`CN=<name> [<SHA-1>].der`).
pub fn common_name(der: &[u8]) -> Option<String> {
    const COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03];
    let (_, certificate, _) = element(der)?;
    let (_, tbs, _) = element(certificate)?;
    let mut fields = elements(tbs)?.into_iter();
    let mut field = fields.next()?;
    if field.0 == 0xa0 {
        field = fields.next()?;
    }
    let _serial = field;
    let (_algorithm, _issuer, _validity) = (fields.next()?, fields.next()?, fields.next()?);
    let subject = fields.next()?.1;
    for (_, set) in elements(subject)? {
        for (_, pair) in elements(set)? {
            let parts = elements(pair)?;
            if parts.first()?.1 == COMMON_NAME {
                // PrintableString, UTF8String, IA5String, TeletexString; other kinds are not
                // read as text.
                let (tag, value) = *parts.get(1)?;
                return [0x13, 0x0c, 0x16, 0x14]
                    .contains(&tag)
                    .then(|| String::from_utf8(value.to_vec()).ok())
                    .flatten();
            }
        }
    }
    None
}

/// UTCTime or GeneralizedTime as `YYYY-MM-DD`.
fn date(tag: u8, value: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(value).ok()?;
    let (year, rest) = match tag {
        0x17 => {
            let short: u32 = text.get(..2)?.parse().ok()?;
            (if short < 50 { 2000 + short } else { 1900 + short }, text.get(2..)?)
        }
        0x18 => (text.get(..4)?.parse().ok()?, text.get(4..)?),
        _ => return None,
    };
    Some(format!("{year:04}-{}-{}", rest.get(..2)?, rest.get(2..4)?))
}

/// Names, validity and CA flag of a DER certificate. The PEM and fingerprint are filled in by
/// the caller.
pub fn describe(der: &[u8]) -> Result<PresentedCertificate, String> {
    let broken = || procerion_i18n::tr("The certificate cannot be read").to_owned();
    let (_, certificate, _) = element(der).ok_or_else(broken)?;
    let (_, tbs, _) = element(certificate).ok_or_else(broken)?;
    let mut fields = elements(tbs).ok_or_else(broken)?.into_iter();
    let mut field = fields.next().ok_or_else(broken)?;
    if field.0 == 0xa0 {
        field = fields.next().ok_or_else(broken)?; // version
    }
    let _serial = field;
    let _algorithm = fields.next().ok_or_else(broken)?;
    let issuer = name(fields.next().ok_or_else(broken)?.1).ok_or_else(broken)?;
    let validity = elements(fields.next().ok_or_else(broken)?.1).ok_or_else(broken)?;
    let not_before = validity.first().and_then(|(t, v)| date(*t, v)).ok_or_else(broken)?;
    let not_after = validity.get(1).and_then(|(t, v)| date(*t, v)).ok_or_else(broken)?;
    let subject = name(fields.next().ok_or_else(broken)?.1).ok_or_else(broken)?;
    let mut ca = false;
    for (tag, content) in fields {
        if tag != 0xa3 {
            continue;
        }
        const BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1d, 0x13];
        let (_, list, _) = element(content).ok_or_else(broken)?;
        for (_, extension) in elements(list).ok_or_else(broken)? {
            let parts = elements(extension).ok_or_else(broken)?;
            if parts.first().map(|p| p.1) != Some(BASIC_CONSTRAINTS) {
                continue;
            }
            // The value is the last part (an OCTET STRING) after an optional critical flag.
            let value = parts.last().ok_or_else(broken)?.1;
            let (_, constraints, _) = element(value).ok_or_else(broken)?;
            ca = elements(constraints)
                .ok_or_else(broken)?
                .first()
                .is_some_and(|(tag, flag)| *tag == 0x01 && flag.first() == Some(&0xff));
        }
    }
    Ok(PresentedCertificate {
        pem: String::new(),
        subject,
        issuer,
        not_before,
        not_after,
        ca,
        sha256: String::new(),
    })
}

/// Plugin API v1.39: the runtime's certificate store (`runtime.certificates.*`). The runtime
/// keeps its control port's certificate and key, the CA that signs them (with its key, so a
/// renewal keeps the CA Studio trusts) and the lists of certificates it trusts, has refused or
/// takes as issuers, laid out as OPC UA servers lay out their PKI folder. Private keys never
/// leave the device: a certificate from a customer's CA goes through a signing request.
pub const CERTIFICATES_LIST_METHOD: &str = "runtime.certificates.list";
/// A new control port certificate from the runtime's own CA (administrator).
pub const CERTIFICATES_RENEW_METHOD: &str = "runtime.certificates.renew";
/// A signing request for a certificate from another CA; the key stays on the device.
pub const CERTIFICATES_REQUEST_METHOD: &str = "runtime.certificates.request";
/// Installs the certificate the other CA issued for the pending request.
pub const CERTIFICATES_INSTALL_METHOD: &str = "runtime.certificates.install";
/// Trusts a certificate: one the runtime refused (by fingerprint) or a new one (PEM).
pub const CERTIFICATES_TRUST_METHOD: &str = "runtime.certificates.trust";
/// Moves a trusted certificate to the refused ones.
pub const CERTIFICATES_REJECT_METHOD: &str = "runtime.certificates.reject";
/// Removes a certificate from the lists.
pub const CERTIFICATES_DELETE_METHOD: &str = "runtime.certificates.delete";

/// A certificate this close to its end is warned about, in the runtime's log and in Studio.
pub const EXPIRY_WARNING_DAYS: i64 = 30;
/// At most this many names and addresses in one certificate.
pub const MAX_HOSTS: usize = 16;
/// The longest a renewed certificate may be valid, and the default.
pub const MAX_DAYS: u32 = 3650;
/// At most this many certificates in each list.
pub const MAX_LISTED: usize = 256;

/// A certificate in the store, with the days until it ends (negative when it has).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredCertificate {
    pub certificate: PresentedCertificate,
    pub days_left: i64,
}

/// The control port's certificate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlCertificate {
    /// As the port presents it: the certificate, then those that signed it.
    pub chain: Vec<PresentedCertificate>,
    /// The names and addresses it is for (subject alternative names).
    pub hosts: Vec<String>,
    pub days_left: i64,
    /// The runtime holds the key of the CA that signed it, so it renews it alone and the CA
    /// stays the same.
    pub own_authority: bool,
}

/// A signing request waiting for its certificate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingRequest {
    pub hosts: Vec<String>,
    /// PKCS #10, PEM: what goes to the CA.
    pub csr: String,
    /// When it was made, milliseconds since 1970.
    pub created_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateList {
    /// None when the control port runs without TLS.
    pub control: Option<ControlCertificate>,
    pub request: Option<PendingRequest>,
    pub trusted: Vec<StoredCertificate>,
    pub rejected: Vec<StoredCertificate>,
    pub issuers: Vec<StoredCertificate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenewRequest {
    pub hosts: Vec<String>,
    /// Days the certificate is valid ([`MAX_DAYS`] when left out); never past the CA's end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
}

/// The answer to a renewal or an installation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renewed {
    /// The CA a client must trust from now on, PEM (the top of the new chain).
    pub authority: String,
    /// It is another CA than the port presented before: Studio must trust the new one.
    pub new_authority: bool,
    /// New connections get the new certificate; open ones keep theirs.
    pub control: ControlCertificate,
}

impl RenewRequest {
    /// Valid hosts, and 1 to [`MAX_DAYS`] days.
    pub fn check(&self) -> Result<(), String> {
        check_hosts(&self.hosts)?;
        if self.days.is_some_and(|days| days == 0 || days > MAX_DAYS) {
            return Err(procerion_i18n::format(
                "A certificate is valid 1 to {} days",
                &[&MAX_DAYS.to_string()],
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SigningRequest {
    pub hosts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallRequest {
    /// The issued certificate first, then the CAs above it, PEM.
    pub pem: String,
}

/// Which certificate: by fingerprint, or (for `trust`) a new one as PEM.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pem: Option<String>,
    /// Trust it as an issuer (a CA whose certificates are taken) rather than by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub issuer: bool,
}

/// A name or address a certificate may be issued for: an IP address, or a DNS name of letters,
/// digits, `-` and `.` (with `*.` first for a wildcard).
pub fn check_host(host: &str) -> Result<(), String> {
    let bad = || procerion_i18n::format("Not a name or address for a certificate: {}", &[host]);
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    let name = host.strip_prefix("*.").unwrap_or(host);
    let label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if name.is_empty() || host.len() > 253 || !name.split('.').all(label) {
        return Err(bad());
    }
    Ok(())
}

/// The hosts of a request: one to [`MAX_HOSTS`], each valid, none twice.
pub fn check_hosts(hosts: &[String]) -> Result<(), String> {
    if hosts.is_empty() || hosts.len() > MAX_HOSTS {
        return Err(procerion_i18n::format(
            "Name one to {} names or addresses",
            &[&MAX_HOSTS.to_string()],
        ));
    }
    for (i, host) in hosts.iter().enumerate() {
        check_host(host)?;
        if hosts[..i].iter().any(|h| h.eq_ignore_ascii_case(host)) {
            return Err(procerion_i18n::format("{} is named twice", &[host]));
        }
    }
    Ok(())
}

/// Days since 1970-01-01 of a civil date.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = month as i64;
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day as i64 - 1;
    let of_era_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_day - 719_468
}

/// The civil date of a day since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// Days from `now_s` (seconds since 1970) to a `YYYY-MM-DD` date, rounded down; None when
/// the date cannot be read.
pub fn days_until(date: &str, now_s: u64) -> Option<i64> {
    let mut parts = date.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day) - (now_s / 86_400) as i64)
}

/// One DER field: its tag, its content and the whole element.
type Field<'a> = (u8, &'a [u8], &'a [u8]);

/// The fields of a certificate's TBSCertificate after the optional version.
fn tbs_fields(der: &[u8]) -> Option<Vec<Field<'_>>> {
    let (_, certificate, _) = element(der)?;
    let (_, tbs, _) = element(certificate)?;
    let mut found = Vec::new();
    let mut data = tbs;
    while !data.is_empty() {
        let (tag, content, rest) = element(data)?;
        found.push((tag, content, &data[..data.len() - rest.len()]));
        data = rest;
    }
    if found.first().is_some_and(|f| f.0 == 0xa0) {
        found.remove(0);
    }
    Some(found)
}

/// The certificate's SubjectPublicKeyInfo, whole (tag and length included): what a key
/// pair's public key must equal for the two to belong together.
pub fn public_key(der: &[u8]) -> Option<Vec<u8>> {
    // serial, signature, issuer, validity, subject, subjectPublicKeyInfo
    tbs_fields(der)?.get(5).map(|f| f.2.to_vec())
}

/// The DNS names and IP addresses a certificate is for (subject alternative names).
pub fn hosts(der: &[u8]) -> Vec<String> {
    const ALTERNATIVE_NAMES: &[u8] = &[0x55, 0x1d, 0x11];
    let mut found = Vec::new();
    let Some(fields) = tbs_fields(der) else {
        return found;
    };
    for (tag, content, _) in fields {
        if tag != 0xa3 {
            continue;
        }
        let Some(list) = element(content).and_then(|(_, list, _)| elements(list)) else {
            continue;
        };
        for (_, extension) in list {
            let Some(parts) = elements(extension) else { continue };
            if parts.first().map(|p| p.1) != Some(ALTERNATIVE_NAMES) {
                continue;
            }
            let Some(names) = parts.last().and_then(|p| element(p.1)).and_then(|(_, n, _)| elements(n)) else {
                continue;
            };
            for (tag, value) in names {
                match tag {
                    0x82 => found.push(String::from_utf8_lossy(value).into_owned()),
                    0x87 if value.len() == 4 => {
                        found.push(std::net::Ipv4Addr::new(value[0], value[1], value[2], value[3]).to_string())
                    }
                    0x87 if value.len() == 16 => {
                        let bytes: [u8; 16] = value.try_into().unwrap_or([0; 16]);
                        found.push(std::net::Ipv6Addr::from(bytes).to_string())
                    }
                    _ => {}
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny DER builder for the test certificate.
    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if content.len() < 128 {
            out.push(content.len() as u8);
        } else {
            out.push(0x82);
            out.extend_from_slice(&(content.len() as u16).to_be_bytes());
        }
        out.extend_from_slice(content);
        out
    }

    fn common_name(text: &str) -> Vec<u8> {
        let pair = [der(0x06, &[0x55, 0x04, 0x03]), der(0x0c, text.as_bytes())].concat();
        der(0x30, &der(0x31, &der(0x30, &pair)))
    }

    fn certificate(subject: &str, issuer: &str, ca: bool) -> Vec<u8> {
        let validity = [der(0x17, b"260101000000Z"), der(0x18, b"20360101000000Z")].concat();
        let mut extensions = Vec::new();
        if ca {
            let constraints = der(0x04, &der(0x30, &der(0x01, &[0xff])));
            let extension = der(0x30, &[der(0x06, &[0x55, 0x1d, 0x13]), der(0x01, &[0xff]), constraints].concat());
            extensions = der(0xa3, &der(0x30, &extension));
        }
        let tbs = [
            der(0xa0, &der(0x02, &[2])),
            der(0x02, &[1]),
            der(0x30, &der(0x06, &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02])),
            common_name(issuer),
            der(0x30, &validity),
            common_name(subject),
            der(0x30, &[]),
            extensions,
        ]
        .concat();
        der(0x30, &[der(0x30, &tbs), der(0x30, &[]), der(0x03, &[0])].concat())
    }

    #[test]
    fn a_certificate_tells_its_names_validity_and_whether_it_is_a_ca() {
        let ca = describe(&certificate("Procerion runtime CA 192.168.10.90", "Procerion runtime CA 192.168.10.90", true)).unwrap();
        assert_eq!(ca.subject, "Procerion runtime CA 192.168.10.90");
        assert_eq!((ca.not_before.as_str(), ca.not_after.as_str()), ("2026-01-01", "2036-01-01"));
        assert!(ca.ca);
        let server = describe(&certificate("192.168.10.90", "Procerion runtime CA 192.168.10.90", false)).unwrap();
        assert!(!server.ca);
        assert!(describe(&[0x30, 0x05, 1, 2]).is_err());
        // The chain's own CA is what to trust; a chain without it has none.
        let pem = |mut c: PresentedCertificate| {
            c.pem = "-----BEGIN CERTIFICATE-----\n".into();
            c
        };
        let chain = CertificateChain { certificates: vec![pem(server.clone()), pem(ca.clone())] };
        chain.check().unwrap();
        assert_eq!(chain.authority().map(|c| c.subject.as_str()), Some("Procerion runtime CA 192.168.10.90"));
        assert!(CertificateChain { certificates: vec![pem(server)] }.authority().is_none());
        assert!(CertificateChain { certificates: Vec::new() }.check().is_err());
    }

    #[test]
    fn dates_and_hosts_are_checked() {
        for days in [-800_000, -1, 0, 1, 10_957, 20_454, 2_932_896] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_until("2026-12-21", 20_798 * 86_400 + 5), Some(10));
        assert_eq!(days_until("2026-13-01", 0), None);
        check_hosts(&["192.168.10.90".into(), "plc-1.local".into(), "fe80::1".into(), "*.plant.example".into()]).unwrap();
        for bad in ["", "-a", "a_b", "a..b", "a b"] {
            assert!(check_host(bad).is_err(), "{bad}");
        }
        assert!(check_hosts(&[]).is_err());
        assert!(check_hosts(&["a".into(), "A".into()]).is_err());
    }
}

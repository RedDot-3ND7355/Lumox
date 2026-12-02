//! The certificate viewer (padlock › Certificate). Servo doesn't hand the
//! page's certificate to Lumox, so Lumox opens a short TLS connection of its
//! own to the same site, accepts whatever it's shown, and reads the chain the
//! server sends. Whether it's trusted comes from Servo: a page that loaded
//! without Servo's certificate-error page passed Servo's checks.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

/// One certificate of the chain, ready to show.
#[derive(Clone, Debug)]
pub struct CertInfo {
    /// Short name for the chain chips.
    pub name: String,
    pub subject: String,
    pub subject_org: String,
    pub issuer: String,
    pub issuer_org: String,
    /// Validity, as seconds since 1970.
    pub not_before: i64,
    pub not_after: i64,
    /// Other names it covers (DNS names and addresses).
    pub sans: Vec<String>,
    pub serial: String,
    /// SHA-256 of the certificate, as colon-separated hex.
    pub sha256: String,
    pub key: String,
    pub signature: String,
    pub self_signed: bool,
    pub der: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct CertReport {
    pub host: String,
    /// As the server sent it: the site's own certificate first.
    pub chain: Vec<CertInfo>,
}

/// What Lumox shows while it reads a site's certificate.
#[derive(Clone, Debug)]
pub enum CertState {
    Loading,
    Failed(String),
    Ready(Arc<CertReport>),
}

/// Accepts any certificate: this connection only reads what the server
/// presents (no page data is sent over it).
#[derive(Debug)]
struct ReadOnly(Arc<CryptoProvider>);

impl ServerCertVerifier for ReadOnly {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Connect to `host:port` and read the certificate chain it presents.
/// Blocking (up to ~10 s): run it on a worker thread.
pub fn fetch(host: &str, port: u16) -> Result<CertReport, String> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(ReadOnly(provider)))
        .with_no_client_auth();
    // Addresses in brackets ([::1]) come without them for the TLS name.
    let bare = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let name = ServerName::try_from(bare.clone())
        .map_err(|_| "That isn't a valid host name".to_string())?;
    let mut conn =
        rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
    // Every address the name has, IPv4 first: an IPv6 address on a network
    // without IPv6 would only time out.
    let mut addrs: Vec<std::net::SocketAddr> = (bare.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Couldn't find {host}: {e}"))?
        .collect();
    addrs.sort_by_key(|a| a.is_ipv6());
    if addrs.is_empty() {
        return Err(format!("Couldn't find {host}"));
    }
    let mut last = String::new();
    let mut sock = None;
    for addr in addrs.iter().take(6) {
        match TcpStream::connect_timeout(addr, Duration::from_secs(4)) {
            Ok(s) => {
                sock = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let mut sock = sock.ok_or_else(|| format!("Couldn't connect to {host}: {last}"))?;
    let _ = sock.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(6)));
    while conn.is_handshaking() {
        conn.complete_io(&mut sock)
            .map_err(|e| format!("The secure connection failed: {e}"))?;
    }
    let certs: Vec<Vec<u8>> = conn
        .peer_certificates()
        .map(|c| c.iter().map(|d| d.as_ref().to_vec()).collect())
        .unwrap_or_default();
    // Say goodbye politely; nothing else is sent.
    conn.send_close_notify();
    let _ = conn.complete_io(&mut sock);
    let _ = sock.flush();
    let mut sink = [0u8; 1];
    let _ = sock.read(&mut sink);
    if certs.is_empty() {
        return Err("The site didn't send a certificate".into());
    }
    let chain = certs
        .iter()
        .filter_map(|der| parse(der))
        .collect::<Vec<_>>();
    if chain.is_empty() {
        return Err("Lumox couldn't read the site's certificate".into());
    }
    Ok(CertReport {
        host: host.to_string(),
        chain,
    })
}

fn colon_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn sig_name(oid: &str) -> String {
    match oid {
        "1.2.840.113549.1.1.5" => "SHA-1 with RSA",
        "1.2.840.113549.1.1.11" => "SHA-256 with RSA",
        "1.2.840.113549.1.1.12" => "SHA-384 with RSA",
        "1.2.840.113549.1.1.13" => "SHA-512 with RSA",
        "1.2.840.113549.1.1.10" => "RSA-PSS",
        "1.2.840.10045.4.3.2" => "ECDSA with SHA-256",
        "1.2.840.10045.4.3.3" => "ECDSA with SHA-384",
        "1.2.840.10045.4.3.4" => "ECDSA with SHA-512",
        "1.3.101.112" => "Ed25519",
        "1.3.101.113" => "Ed448",
        other => return other.to_string(),
    }
    .to_string()
}

fn parse(der: &[u8]) -> Option<CertInfo> {
    use sha2::Digest;
    use x509_parser::prelude::*;
    let (_, cert) = parse_x509_certificate(der).ok()?;
    let cn = |name: &X509Name<'_>| {
        name.iter_common_name()
            .next()
            .and_then(|a| a.as_str().ok())
            .map(str::to_string)
    };
    let org = |name: &X509Name<'_>| {
        name.iter_organization()
            .next()
            .and_then(|a| a.as_str().ok())
            .map(str::to_string)
            .unwrap_or_default()
    };
    let subject = cn(cert.subject()).unwrap_or_else(|| cert.subject().to_string());
    let issuer = cn(cert.issuer()).unwrap_or_else(|| cert.issuer().to_string());
    let mut sans = Vec::new();
    if let Ok(Some(ext)) = cert.subject_alternative_name() {
        for name in &ext.value.general_names {
            match name {
                GeneralName::DNSName(d) => sans.push(d.to_string()),
                GeneralName::IPAddress(ip) => match ip.len() {
                    4 => sans.push(format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])),
                    16 => {
                        let mut a = [0u8; 16];
                        a.copy_from_slice(ip);
                        sans.push(std::net::Ipv6Addr::from(a).to_string());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    let key = match cert.public_key().parsed() {
        Ok(x509_parser::public_key::PublicKey::RSA(rsa)) => format!("RSA {}", rsa.key_size()),
        Ok(x509_parser::public_key::PublicKey::EC(ec)) => match ec.key_size() {
            256 => "EC P-256".to_string(),
            384 => "EC P-384".to_string(),
            521 | 528 => "EC P-521".to_string(),
            n => format!("EC {n}-bit"),
        },
        Ok(_) | Err(_) => {
            let oid = cert.public_key().algorithm.algorithm.to_id_string();
            match oid.as_str() {
                "1.3.101.112" => "Ed25519".to_string(),
                "1.3.101.113" => "Ed448".to_string(),
                _ => oid,
            }
        }
    };
    let digest = sha2::Sha256::digest(der);
    let self_signed = cert.subject().as_raw() == cert.issuer().as_raw();
    Some(CertInfo {
        name: subject.clone(),
        subject_org: org(cert.subject()),
        issuer_org: org(cert.issuer()),
        subject,
        issuer,
        not_before: cert.validity().not_before.timestamp(),
        not_after: cert.validity().not_after.timestamp(),
        sans,
        serial: cert.raw_serial_as_string().to_ascii_uppercase(),
        sha256: colon_hex(digest.as_slice()),
        key,
        signature: sig_name(&cert.signature_algorithm.algorithm.to_id_string()),
        self_signed,
        der: der.to_vec(),
    })
}

/// "-----BEGIN CERTIFICATE-----" text for every certificate of the chain.
pub fn pem(chain: &[CertInfo]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in chain {
        let mut b64 = String::new();
        for chunk in c.der.chunks(3) {
            let n = (chunk[0] as u32) << 16
                | (*chunk.get(1).unwrap_or(&0) as u32) << 8
                | *chunk.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= chunk.len() {
                    b64.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    b64.push('=');
                }
            }
        }
        out.push_str("-----BEGIN CERTIFICATE-----\n");
        for line in b64.as_bytes().chunks(64) {
            out.push_str(std::str::from_utf8(line).unwrap_or(""));
            out.push('\n');
        }
        out.push_str("-----END CERTIFICATE-----\n");
    }
    out
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// "Mar 3, 2027" (UTC).
pub fn date(secs: i64) -> String {
    // Days since 1970 → civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

/// "in 92 days", "11 years ago".
pub fn span(secs: i64) -> String {
    let d = secs.unsigned_abs() / 86_400;
    let text = match d {
        0 => "less than a day".to_string(),
        1 => "1 day".to_string(),
        2..=59 => format!("{d} days"),
        60..=729 => format!("{} months", d / 30),
        _ => format!("{} years", d / 365),
    };
    if secs >= 0 {
        format!("in {text}")
    } else {
        format!("{text} ago")
    }
}

/// Does the certificate cover `host` (exact name or one-level wildcard)?
pub fn covers(cert: &CertInfo, host: &str) -> bool {
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let names: Vec<String> = if cert.sans.is_empty() {
        vec![cert.subject.to_ascii_lowercase()]
    } else {
        cert.sans.iter().map(|s| s.to_ascii_lowercase()).collect()
    };
    names.iter().any(|n| {
        if let Some(rest) = n.strip_prefix("*.") {
            host.split_once('.').is_some_and(|(_, tail)| tail == rest)
        } else {
            *n == host
        }
    })
}

/// The verdict for the header pill, and what's wrong (if anything).
/// `servo_rejected`: Servo showed its certificate-error page for this site.
pub fn verdict(report: &CertReport, servo_rejected: bool) -> (&'static str, Option<String>) {
    let Some(leaf) = report.chain.first() else {
        return ("Unknown", None);
    };
    let now = now_secs();
    if now > leaf.not_after {
        return (
            "Expired",
            Some(format!(
                "This certificate expired on {}.",
                date(leaf.not_after)
            )),
        );
    }
    if now < leaf.not_before {
        return (
            "Not yet valid",
            Some(format!(
                "This certificate only becomes valid on {}.",
                date(leaf.not_before)
            )),
        );
    }
    if !covers(leaf, &report.host) {
        return (
            "Wrong site",
            Some(format!(
                "This certificate is for {}, not {}.",
                if leaf.sans.is_empty() {
                    leaf.subject.clone()
                } else {
                    leaf.sans.join(", ")
                },
                report.host
            )),
        );
    }
    if servo_rejected {
        if leaf.self_signed {
            return (
                "Self-signed",
                Some("The site signed this certificate itself, so no trusted authority vouches for it.".into()),
            );
        }
        return (
            "Not trusted",
            Some("Its issuer isn't trusted, or the certificate was revoked.".into()),
        );
    }
    ("Valid", None)
}

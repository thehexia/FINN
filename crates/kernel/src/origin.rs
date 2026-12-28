use std::fmt;

use url::{Host, Url};

/// The website a request came from, e.g. `https://example.com`.
///
/// Only trustworthy origins can be constructed: `https`, or `http` on loopback
/// for local development. Plain `http` sites can be tampered with on the
/// network, and opaque (`null`) origins cannot be told apart.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Origin(String);

#[derive(Debug, thiserror::Error)]
#[error("origin must be https, or http on localhost")]
pub struct InvalidOrigin;

impl Origin {
    /// Parses the value of an HTTP `Origin` header.
    ///
    /// # Errors
    /// If the header is not a canonical, trustworthy origin.
    pub fn parse(header: &str) -> Result<Self, InvalidOrigin> {
        let url = Url::parse(header).map_err(|_| InvalidOrigin)?;
        let trusted = match url.scheme() {
            "https" => true,
            "http" => is_loopback(&url),
            _ => false,
        };
        let serialized = url.origin().ascii_serialization();
        // Browsers send the canonical form, so anything else (a path,
        // credentials, odd casing) did not come from one.
        if trusted && serialized == header {
            Ok(Self(serialized))
        } else {
            Err(InvalidOrigin)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_secure_and_loopback_origins() {
        for origin in [
            "https://example.com",
            "https://example.com:8443",
            "http://localhost:8000",
            "http://127.0.0.1:8000",
            "http://[::1]:8000",
        ] {
            assert_eq!(Origin::parse(origin).unwrap().as_str(), origin);
        }
    }

    #[test]
    fn rejects_everything_else() {
        for origin in [
            "",
            "null",
            "http://example.com",
            "http://localhost.example.com",
            "file:///tmp/index.html",
            "https://example.com/path",
            "https://user@example.com",
        ] {
            assert!(Origin::parse(origin).is_err(), "accepted {origin:?}");
        }
    }
}

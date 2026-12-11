use std::convert::TryFrom;
use std::fmt;

use bytes::Bytes;
use http::uri::{Authority, Scheme};
use http::HeaderValue;

use crate::util::{IterExt, TryFromValues};
use crate::Error;

/// The `Origin` header.
///
/// The `Origin` header is a version of the `Referer` header that is used for all HTTP fetches and `POST`s whose CORS flag is set.
/// This header is often used to inform recipients of the security context of where the request was initiated.
///
/// Following the spec, [https://fetch.spec.whatwg.org/#origin-header][url], the value of this header is composed of
/// a String (scheme), Host (host/port)
///
/// [url]: https://fetch.spec.whatwg.org/#origin-header
///
/// # Examples
///
/// ```
/// use headers::Origin;
///
/// let origin = Origin::NULL;
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin(OriginOrNull);

derive_header! {
    Origin(_),
    name: ORIGIN
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum OriginOrNull {
    Origin(Scheme, Authority),
    Null,
}

impl Origin {
    /// The literal `null` Origin header.
    pub const NULL: Origin = Origin(OriginOrNull::Null);

    /// Checks if `Origin` is `null`.
    #[inline]
    pub fn is_null(&self) -> bool {
        matches!(self.0, OriginOrNull::Null)
    }

    /// Get the "scheme" part of this origin.
    #[inline]
    pub fn scheme(&self) -> &str {
        match self.0 {
            OriginOrNull::Origin(ref scheme, _) => scheme.as_str(),
            OriginOrNull::Null => "",
        }
    }

    /// Get the "hostname" part of this origin.
    #[inline]
    pub fn hostname(&self) -> &str {
        match self.0 {
            OriginOrNull::Origin(_, ref auth) => auth.host(),
            OriginOrNull::Null => "",
        }
    }

    /// Get the "port" part of this origin.
    #[inline]
    pub fn port(&self) -> Option<u16> {
        match self.0 {
            OriginOrNull::Origin(_, ref auth) => auth.port_u16(),
            OriginOrNull::Null => None,
        }
    }

    /// Tries to build a `Origin` from three parts, the scheme, the host and an optional port.
    pub fn try_from_parts(
        scheme: &str,
        host: &str,
        port: impl Into<Option<u16>>,
    ) -> Result<Self, InvalidOrigin> {
        struct MaybePort(Option<u16>);

        impl fmt::Display for MaybePort {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                if let Some(port) = self.0 {
                    write!(f, ":{}", port)
                } else {
                    Ok(())
                }
            }
        }

        let bytes = Bytes::from(format!("{}://{}{}", scheme, host, MaybePort(port.into())));
        HeaderValue::from_maybe_shared(bytes)
            .ok()
            .and_then(|val| Self::try_from_value(&val))
            .ok_or(InvalidOrigin { _inner: () })
    }

    // Used in AccessControlAllowOrigin
    pub(super) fn try_from_value(value: &HeaderValue) -> Option<Self> {
        OriginOrNull::try_from_value(value).map(Origin)
    }

    pub(super) fn to_value(&self) -> HeaderValue {
        (&self.0).into()
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            OriginOrNull::Origin(ref scheme, ref auth) => write!(f, "{}://{}", scheme, auth),
            OriginOrNull::Null => f.write_str("null"),
        }
    }
}

error_type!(InvalidOrigin);

impl OriginOrNull {
    fn try_from_value(value: &HeaderValue) -> Option<Self> {
        if value == "null" {
            return Some(OriginOrNull::Null);
        }

        // Serialized origins are strictly `scheme "://" host [ ":" port ]`
        // with no path, query, fragment, userinfo, or uppercase scheme.
        let bytes = value.as_bytes();
        let pos = bytes.windows(3).position(|w| w == b"://")?;
        let (scheme_bytes, rest) = bytes.split_at(pos);
        let auth_bytes = &rest[3..];

        if !scheme_bytes
            .first()
            .map_or(false, |b| b.is_ascii_alphabetic())
            || scheme_bytes.iter().any(|b| b.is_ascii_uppercase())
        {
            return None;
        }
        let scheme = Scheme::try_from(scheme_bytes).ok()?;

        let auth = Authority::try_from(auth_bytes).ok()?;
        if auth.as_str().contains('@') || auth.host().is_empty() {
            return None;
        }
        match &auth.as_str()[auth.host().len()..] {
            "" => {}
            port_part => {
                let port_str = port_part.strip_prefix(':')?;
                if port_str.is_empty()
                    || !port_str.bytes().all(|b| b.is_ascii_digit())
                    || auth.port_u16().is_none()
                {
                    return None;
                }
            }
        }

        Some(OriginOrNull::Origin(scheme, auth))
    }
}

impl TryFromValues for OriginOrNull {
    fn try_from_values<'i, I>(values: &mut I) -> Result<Self, Error>
    where
        I: Iterator<Item = &'i HeaderValue>,
    {
        values
            .just_one()
            .and_then(OriginOrNull::try_from_value)
            .ok_or_else(Error::invalid)
    }
}

impl<'a> From<&'a OriginOrNull> for HeaderValue {
    fn from(origin: &'a OriginOrNull) -> HeaderValue {
        match origin {
            OriginOrNull::Origin(ref scheme, ref auth) => {
                let s = format!("{}://{}", scheme, auth);
                let bytes = Bytes::from(s);
                HeaderValue::from_maybe_shared(bytes)
                    .expect("Scheme and Authority are valid header values")
            }
            // Serialized as "null" per ASCII serialization of an origin
            // https://html.spec.whatwg.org/multipage/browsers.html#ascii-serialisation-of-an-origin
            OriginOrNull::Null => HeaderValue::from_static("null"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{test_decode, test_encode};
    use super::*;

    #[test]
    fn origin() {
        let s = "http://web-platform.test:8000";
        let origin = test_decode::<Origin>(&[s]).unwrap();
        assert_eq!(origin.scheme(), "http");
        assert_eq!(origin.hostname(), "web-platform.test");
        assert_eq!(origin.port(), Some(8000));

        let headers = test_encode(origin);
        assert_eq!(headers["origin"], s);
    }

    #[test]
    fn null() {
        assert_eq!(test_decode::<Origin>(&["null"]), Some(Origin::NULL),);

        let headers = test_encode(Origin::NULL);
        assert_eq!(headers["origin"], "null");
    }

    #[test]
    fn reject_invalid_origins() {
        let invalid = [
            "",
            "null ",
            " null",
            "NULL",
            "example.com",
            "//example.com",
            "://example.com",
            "1http://example.com",
            "http:/example.com",
            "http:example.com",
            "http://example.com/",
            "http://example.com/path",
            "http://example.com?",
            "http://example.com?query=1",
            "http://example.com#",
            "http://example.com#fragment",
            "http://example.com /",
            " http://example.com",
            "http://example.com ",
            "HTTP://example.com",
            "Https://example.com",
            "HTTP://EXAMPLE.COM",
            "http://user@example.com",
            "http://user:pass@example.com",
            "http://example.com:",
            "http://example.com:abc",
            "http://example.com:99999",
            "http://:80",
            "http://[::1]:",
            "http://[::1]abc",
            "http://example.com:80:80",
        ];

        for s in &invalid {
            assert_eq!(
                test_decode::<Origin>(&[s]),
                None,
                "expected Origin decode to reject {:?}",
                s
            );
        }

        assert!(Origin::try_from_parts("HTTP", "example.com", None).is_err());
        assert!(Origin::try_from_parts("http", "example.com/", None).is_err());
        assert!(Origin::try_from_parts("http", "example.com#", None).is_err());
        assert!(Origin::try_from_parts("http", "user@example.com", None).is_err());
        assert!(Origin::try_from_parts("http", "example.com\0", None).is_err());
    }

    #[test]
    fn valid_origins() {
        let ipv6 = test_decode::<Origin>(&["http://[::1]:8080"]).unwrap();
        assert_eq!(ipv6.scheme(), "http");
        assert_eq!(ipv6.hostname(), "[::1]");
        assert_eq!(ipv6.port(), Some(8080));

        let custom_scheme = test_decode::<Origin>(&["ws+tls://example.com"]).unwrap();
        assert_eq!(custom_scheme.scheme(), "ws+tls");
        assert_eq!(custom_scheme.hostname(), "example.com");
        assert_eq!(custom_scheme.port(), None);

        let from_parts = Origin::try_from_parts("https", "example.com", 443).unwrap();
        assert_eq!(from_parts.to_string(), "https://example.com:443");
    }
}

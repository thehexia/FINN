//! The messages between FINN and the helper process.
//!
//! FINN writes one [`Request`] as JSON to the helper's stdin. The helper
//! writes exactly one [`Response`] as a JSON line to its stdout and exits.
//!
//! ```text
//! {"op":"list"}                     -> {"sources":["Scanner A","Scanner B"]}
//! {"op":"scan","source":"Scanner A"} -> {"image":{"png":"iVBOR...","width":850,"height":1100}}
//!                                    -> {"error":"cancelled"}
//! ```

use std::io::BufRead;

use serde::{Deserialize, Serialize};

/// The most bytes of a request the helper reads. Product names are at most
/// 32 bytes, so a real request is far smaller.
const MAX_REQUEST_BYTES: u64 = 4096;

/// What FINN asks the helper to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", from = "StrictRequest")]
pub enum Request {
    /// List the installed sources by product name.
    List,
    /// Scan one image from the source with this exact product name.
    Scan { source: String },
}

/// [`Request`] as it is read. Serde ignores unknown fields next to a unit
/// variant's tag, so `List` is an empty struct here to reject them.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum StrictRequest {
    List {},
    Scan { source: String },
}

impl From<StrictRequest> for Request {
    fn from(request: StrictRequest) -> Self {
        match request {
            StrictRequest::List {} => Self::List,
            StrictRequest::Scan { source } => Self::Scan { source },
        }
    }
}

impl Request {
    /// Reads one request: the first line of `input`, or all of it if it has
    /// no newline.
    ///
    /// # Errors
    /// [`ErrorCode::NotSupported`] if the input is not a request this helper
    /// knows.
    pub fn read(input: impl BufRead) -> Result<Self, ErrorCode> {
        let mut line = String::new();
        input
            .take(MAX_REQUEST_BYTES)
            .read_line(&mut line)
            .map_err(|_| ErrorCode::NotSupported)?;
        // Serde would also accept a tagged enum written as an array.
        match serde_json::from_str(&line) {
            Ok(object @ serde_json::Value::Object(_)) => {
                serde_json::from_value(object).map_err(|_| ErrorCode::NotSupported)
            }
            Ok(_) | Err(_) => Err(ErrorCode::NotSupported),
        }
    }
}

/// The helper's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    /// The product names of the installed sources, without duplicates. May be
    /// empty.
    Sources(Vec<String>),
    /// The first image the source scanned.
    Image(ScannedImage),
    /// Why the request failed.
    Error(ErrorCode),
}

impl Response {
    /// The response as one line of JSON, newline included.
    pub fn to_line(&self) -> String {
        // Serializing these types cannot fail: every map key is a string.
        let mut line = serde_json::to_string(self)
            .unwrap_or_else(|_| r#"{"error":"driver_error"}"#.to_owned());
        line.push('\n');
        line
    }
}

/// A scanned image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScannedImage {
    /// The image as a PNG file, base64-encoded (standard alphabet, padded).
    pub png: String,
    pub width: u32,
    pub height: u32,
}

/// Why a request failed. The set is closed: the helper never sends driver
/// text, operating system messages or paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// TWAIN is not available on this platform, or the request is not one
    /// this helper understands.
    NotSupported,
    /// The TWAIN data source manager is not installed.
    TwainMissing,
    /// No sources are installed.
    NoSources,
    /// No installed source has the requested name.
    UnknownSource,
    /// The user cancelled the scan.
    Cancelled,
    /// The source could not show its window, so nothing was scanned.
    UiRefused,
    /// The source produced an image in a format FINN cannot convert.
    UnsupportedImage,
    /// The data source manager or the source failed.
    DriverError,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(text: &str) -> Result<Request, ErrorCode> {
        Request::read(text.as_bytes())
    }

    #[test]
    fn requests_parse() {
        assert_eq!(read(r#"{"op":"list"}"#), Ok(Request::List));
        assert_eq!(
            read("{\"op\":\"scan\",\"source\":\"Scanner A\"}\n"),
            Ok(Request::Scan {
                source: "Scanner A".to_owned()
            })
        );
    }

    #[test]
    fn only_the_first_line_is_read() {
        assert_eq!(read("{\"op\":\"list\"}\ngarbage"), Ok(Request::List));
    }

    #[test]
    fn malformed_requests_are_not_supported() {
        for text in [
            "",
            "\n",
            "not json",
            "{}",
            r#"{"op":"delete"}"#,
            r#"{"op":"scan"}"#,
            r#"{"op":"scan","source":3}"#,
            r#"{"op":"list","path":"/etc/passwd"}"#,
            "[\"list\"]",
        ] {
            assert_eq!(read(text), Err(ErrorCode::NotSupported), "{text:?}");
        }
    }

    #[test]
    fn oversized_requests_are_cut_off() {
        let name = "a".repeat(10_000);
        let text = format!("{{\"op\":\"scan\",\"source\":\"{name}\"}}");
        assert_eq!(read(&text), Err(ErrorCode::NotSupported));
    }

    #[test]
    fn invalid_utf8_is_not_supported() {
        assert_eq!(
            Request::read(&[0xff, 0xfe, b'\n'][..]),
            Err(ErrorCode::NotSupported)
        );
    }

    #[test]
    fn responses_are_one_json_line() {
        let cases = [
            (
                Response::Sources(vec!["A".to_owned(), "B".to_owned()]),
                json!({"sources": ["A", "B"]}),
            ),
            (Response::Sources(Vec::new()), json!({"sources": []})),
            (
                Response::Image(ScannedImage {
                    png: "iVBO".to_owned(),
                    width: 2,
                    height: 3,
                }),
                json!({"image": {"png": "iVBO", "width": 2, "height": 3}}),
            ),
            (
                Response::Error(ErrorCode::UnknownSource),
                json!({"error": "unknown_source"}),
            ),
        ];
        for (response, expected) in cases {
            let line = response.to_line();
            assert!(line.ends_with('\n'));
            assert_eq!(line.matches('\n').count(), 1);
            let value: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(value, expected);
            let back: Response = serde_json::from_str(&line).unwrap();
            assert_eq!(back, response);
        }
    }

    #[test]
    fn error_codes_are_the_fixed_set() {
        let codes = [
            (ErrorCode::NotSupported, "not_supported"),
            (ErrorCode::TwainMissing, "twain_missing"),
            (ErrorCode::NoSources, "no_sources"),
            (ErrorCode::UnknownSource, "unknown_source"),
            (ErrorCode::Cancelled, "cancelled"),
            (ErrorCode::UiRefused, "ui_refused"),
            (ErrorCode::UnsupportedImage, "unsupported_image"),
            (ErrorCode::DriverError, "driver_error"),
        ];
        for (code, text) in codes {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(text));
        }
        assert!(serde_json::from_value::<ErrorCode>(json!("crashed")).is_err());
    }
}

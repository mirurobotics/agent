// internal crates
use crate::http::errors::{HTTPErr, InvalidURLErr};
use crate::trace;

// external crates
use reqwest::Url;

/// Percent-encodes each segment, and rejects empty, `.` and `..`, so none can change the path.
pub fn url(base: &str, segments: &[&str]) -> Result<String, HTTPErr> {
    let invalid = |msg: String| {
        HTTPErr::InvalidURLErr(InvalidURLErr {
            url: base.to_string(),
            msg,
            trace: trace!(),
        })
    };
    if let Some(seg) = segments
        .iter()
        .find(|segment| matches!(**segment, "" | "." | ".."))
    {
        return Err(invalid(format!("'{seg}' is not a valid path segment")));
    }
    let mut url = Url::parse(base).map_err(|err| invalid(err.to_string()))?;
    url.path_segments_mut()
        .map_err(|_| invalid("base URL cannot have a path".to_string()))?
        .pop_if_empty()
        .extend(segments);
    Ok(url.into())
}

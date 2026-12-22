// standard crates
use std::fmt;

// internal crates
use crate::http::{
    errors::{BuildReqwestErr, HTTPErr, InvalidHeaderValueErr, InvalidURLErr, MarshalJSONErr},
    query::QueryParams,
};
use crate::telemetry::SystemInfo;
use crate::trace;
use crate::version;

// external crates
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde::Serialize;
use tokio::time::Duration;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, PartialEq)]
pub struct Params<'a> {
    pub method: reqwest::Method,
    pub url: &'a str,
    pub query: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout: Duration,
    pub token: Option<&'a str>,
}

impl fmt::Debug for Params<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Destructure so a new field fails to compile until it is listed here.
        let Params {
            method,
            url,
            query,
            body,
            timeout,
            token,
        } = self;
        f.debug_struct("Params")
            .field("method", method)
            .field("url", url)
            .field("query", query)
            .field("body", body)
            .field("timeout", timeout)
            .field("token", &token.map(|_| "[REDACTED]"))
            .finish()
    }
}

impl<'a> Params<'a> {
    pub fn meta(&self) -> Result<Meta, HTTPErr> {
        Ok(Meta {
            url: self.url_with_query()?,
            method: self.method.clone(),
            timeout: self.timeout,
        })
    }

    pub fn url_with_query(&self) -> Result<String, HTTPErr> {
        if self.query.is_empty() {
            return Ok(self.url.to_string());
        }

        let pairs: Vec<(&str, &str)> = self
            .query
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        reqwest::Url::parse_with_params(self.url, &pairs)
            .map(|url| url.to_string())
            .map_err(|source| {
                HTTPErr::InvalidURLErr(InvalidURLErr {
                    url: self.url.to_string(),
                    msg: source.to_string(),
                    trace: trace!(),
                })
            })
    }

    pub fn get(url: &'a str) -> Self {
        Self {
            method: reqwest::Method::GET,
            url,
            query: Vec::new(),
            body: None,
            timeout: DEFAULT_TIMEOUT,
            token: None,
        }
    }

    pub fn post(url: &'a str, body: String) -> Self {
        Self {
            method: reqwest::Method::POST,
            url,
            query: Vec::new(),
            body: Some(body),
            timeout: DEFAULT_TIMEOUT,
            token: None,
        }
    }

    pub fn patch(url: &'a str, body: String) -> Self {
        Self {
            method: reqwest::Method::PATCH,
            url,
            query: Vec::new(),
            body: Some(body),
            timeout: DEFAULT_TIMEOUT,
            token: None,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_token(mut self, token: &'a str) -> Self {
        self.token = Some(token);
        self
    }

    pub fn with_query(mut self, query: QueryParams) -> Self {
        self.query = query.into_pairs();
        self
    }
}

pub struct Request {
    pub meta: Meta,
    pub reqwest: reqwest::Request,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub url: String,
    pub method: reqwest::Method,
    pub timeout: Duration,
}

impl fmt::Display for Meta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} (timeout: {}ms)",
            self.method,
            self.url,
            self.timeout.as_millis(),
        )
    }
}

#[derive(Debug)]
pub struct Headers {
    // build information
    pub daemon_version: String,
    pub api_version: String,

    // host information
    pub host_name: String,
    pub arch: String,
    pub language: String,
    pub os: String,
}

impl Default for Headers {
    fn default() -> Self {
        Self {
            // build information
            daemon_version: version::VERSION.to_string(),
            api_version: backend_api::models::ApiVersion::API_VERSION.to_string(),

            // host information
            host_name: SystemInfo::host_name(),
            arch: SystemInfo::arch(),
            language: "rust".to_string(),
            os: SystemInfo::os(),
        }
    }
}

impl Headers {
    pub fn to_map(&self) -> Result<HeaderMap, HTTPErr> {
        let mut headers = HeaderMap::new();
        insert_header(&mut headers, "Miru-Version", &self.api_version)?;
        // (name, legacy name, value): the legacy Miru-Agent-* names stay until
        // nothing reads them.
        let rows = [
            (
                "Miru-Daemon-Version",
                "Miru-Agent-Version",
                &self.daemon_version,
            ),
            (
                "Miru-Daemon-Host-Name",
                "Miru-Agent-Host-Name",
                &self.host_name,
            ),
            ("Miru-Daemon-Arch", "Miru-Agent-Arch", &self.arch),
            (
                "Miru-Daemon-Language",
                "Miru-Agent-Language",
                &self.language,
            ),
            ("Miru-Daemon-OS", "Miru-Agent-OS", &self.os),
        ];
        for (name, legacy, value) in rows {
            insert_header(&mut headers, name, value)?;
            insert_header(&mut headers, legacy, value)?;
        }
        Ok(headers)
    }
}

fn insert_header(headers: &mut HeaderMap, key: &'static str, value: &str) -> Result<(), HTTPErr> {
    match HeaderValue::from_bytes(value.as_bytes()) {
        Ok(value) => {
            headers.insert(key, value);
            Ok(())
        }
        Err(source) => Err(HTTPErr::InvalidHeaderValueErr(InvalidHeaderValueErr {
            msg: format!("failed to set header {key}: {source}"),
            source,
            trace: trace!(),
        })),
    }
}

pub fn marshal_json<T>(payload: &T) -> Result<String, HTTPErr>
where
    T: Serialize,
{
    serde_json::to_string(payload).map_err(|err| {
        HTTPErr::MarshalJSONErr(MarshalJSONErr {
            source: err,
            trace: trace!(),
        })
    })
}

pub fn build(
    client: &reqwest::Client,
    headers: &Headers,
    params: Params,
) -> Result<Request, HTTPErr> {
    let meta = params.meta()?;
    let mut request = client.request(params.method.clone(), params.url);

    // query params
    if !params.query.is_empty() {
        request = request.query(&params.query);
    }
    // headers
    let mut header_map = headers.to_map()?;
    if let Some(token) = params.token {
        add_token_to_headers(&mut header_map, token)?;
    }
    request = request.headers(header_map);
    // body
    if let Some(body) = params.body {
        request = request.body(body);
    }
    // timeout
    request = request.timeout(params.timeout);

    // build
    let reqwest = request.build().map_err(|err| {
        HTTPErr::BuildReqwestErr(BuildReqwestErr {
            source: err,
            trace: trace!(),
        })
    })?;
    Ok(Request { meta, reqwest })
}

fn add_token_to_headers(headers: &mut HeaderMap, token: &str) -> Result<(), HTTPErr> {
    let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|err| {
        HTTPErr::InvalidHeaderValueErr(InvalidHeaderValueErr {
            msg: err.to_string(),
            source: err,
            trace: trace!(),
        })
    })?;
    value.set_sensitive(true);
    headers.insert(AUTHORIZATION, value);
    Ok(())
}

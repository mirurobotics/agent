// standard crates
use std::time::Duration;

// internal crates
use miru_daemon::http::request::{self, Headers, Params};
use miru_daemon::http::HTTPErr;

#[path = "request_params.rs"]
pub mod params;

pub mod meta {
    use super::*;

    #[test]
    fn display() {
        let params =
            Params::get("https://example.com/test").with_timeout(Duration::from_millis(500));
        let meta = params.meta().unwrap();
        let display = format!("{meta}");
        assert_eq!(display, "GET https://example.com/test (timeout: 500ms)");
    }
}

pub mod headers {
    use super::*;

    #[test]
    fn to_map_returns_all_expected_keys() {
        let headers = Headers::default();
        let map = headers.to_map().unwrap();
        assert!(map.contains_key("Miru-Version"));
        for prefix in ["Miru-Daemon", "Miru-Agent"] {
            for suffix in ["Version", "Host-Name", "Arch", "Language", "OS"] {
                let key = format!("{prefix}-{suffix}");
                assert!(map.contains_key(key.as_str()), "missing {key}");
            }
        }
        assert_eq!(map.len(), 11);
    }

    #[test]
    fn to_map_keeps_non_ascii_host_name_bytes() {
        let headers = Headers {
            host_name: "robot-café".to_string(),
            ..Headers::default()
        };
        let map = headers.to_map().unwrap();
        for key in ["Miru-Daemon-Host-Name", "Miru-Agent-Host-Name"] {
            assert_eq!(
                "robot-café".as_bytes(),
                map.get(key).unwrap().as_bytes(),
                "{key}"
            );
        }
    }

    #[test]
    fn to_map_rejects_a_line_break() {
        let headers = Headers {
            host_name: "robot\n1".to_string(),
            ..Headers::default()
        };
        let err = headers.to_map().unwrap_err();
        assert!(matches!(err, HTTPErr::InvalidHeaderValueErr(_)));
    }

    #[test]
    fn miru_version_contains_api_version() {
        let headers = Headers::default();
        let map = headers.to_map().unwrap();
        let api_version = map.get("Miru-Version").unwrap().to_str().unwrap();
        assert_eq!(api_version, &headers.api_version);
        assert_ne!(
            api_version, &headers.daemon_version,
            "Miru-Version must be the API version, not the daemon version"
        );
    }

    #[test]
    fn each_header_carries_its_field() {
        let headers = Headers {
            daemon_version: "v1.2.3".to_string(),
            api_version: "2026-01-01".to_string(),
            host_name: "robot-1".to_string(),
            arch: "aarch64".to_string(),
            language: "rust".to_string(),
            os: "linux".to_string(),
        };
        let map = headers.to_map().unwrap();
        let expected = [
            ("Version", "v1.2.3"),
            ("Host-Name", "robot-1"),
            ("Arch", "aarch64"),
            ("Language", "rust"),
            ("OS", "linux"),
        ];
        for prefix in ["Miru-Daemon", "Miru-Agent"] {
            for (suffix, value) in expected {
                let key = format!("{prefix}-{suffix}");
                assert_eq!(map.get(key.as_str()).unwrap(), value, "{key}");
            }
        }
    }
}

pub mod marshal_json {
    use super::*;

    #[test]
    fn serializable_struct_produces_expected_json() {
        #[derive(serde::Serialize)]
        struct Payload {
            key: String,
        }
        let payload = Payload {
            key: "value".into(),
        };
        let json = request::marshal_json(&payload).unwrap();
        assert_eq!(json, r#"{"key":"value"}"#);
    }

    #[test]
    fn unserializable_value_returns_marshal_error() {
        struct AlwaysFails;
        impl serde::Serialize for AlwaysFails {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("intentional failure"))
            }
        }
        let err = request::marshal_json(&AlwaysFails).unwrap_err();
        assert!(matches!(err, HTTPErr::MarshalJSONErr { .. }));
    }
}

pub mod build {
    use super::*;

    #[test]
    fn get_request_has_correct_method_and_url() {
        let client = make_client();
        let headers = Headers::default();
        let params = Params::get("https://example.com/test");
        let req = request::build(&client, &headers, params).unwrap();
        assert_eq!(req.reqwest.method(), reqwest::Method::GET);
        assert_eq!(req.reqwest.url().as_str(), "https://example.com/test");
    }

    #[test]
    fn post_request_includes_body() {
        let client = make_client();
        let headers = Headers::default();
        let params = Params::post("https://example.com/test", "hello".into());
        let req = request::build(&client, &headers, params).unwrap();
        assert_eq!(req.reqwest.method(), reqwest::Method::POST);
        let body = req.reqwest.body().unwrap().as_bytes().unwrap();
        assert_eq!(body, b"hello");
    }

    #[test]
    fn token_adds_authorization_header() {
        let client = make_client();
        let headers = Headers::default();
        let params = Params::get("https://example.com/test").with_token("tok123");
        let req = request::build(&client, &headers, params).unwrap();
        let auth = req.reqwest.headers().get("authorization").unwrap();
        assert_eq!(auth, "Bearer tok123");
        assert!(auth.is_sensitive());
    }

    #[test]
    fn unsendable_params_are_rejected() {
        let url = "https://example.com/test";
        let line_break_in_host = Headers {
            host_name: "robot\n1".to_string(),
            ..Headers::default()
        };
        let cases = [
            ("host name", line_break_in_host, Params::get(url)),
            (
                "token",
                Headers::default(),
                Params::get(url).with_token("tok\n123"),
            ),
        ];
        for (name, headers, params) in cases {
            let result = request::build(&make_client(), &headers, params);
            assert!(
                matches!(result, Err(HTTPErr::InvalidHeaderValueErr(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn query_params_set_on_request() {
        let client = make_client();
        let headers = Headers::default();
        let params = Params::get("https://example.com/test")
            .with_query(miru_daemon::http::query::QueryParams::new().add("k", "v"));
        let req = request::build(&client, &headers, params).unwrap();
        assert!(req.reqwest.url().as_str().contains("k=v"));
    }

    #[test]
    fn get_request_has_all_custom_headers() {
        let client = make_client();
        let headers = Headers::default();
        let params = Params::get("https://example.com/test");
        let req = request::build(&client, &headers, params).unwrap();
        let headers = req.reqwest.headers();
        assert!(headers.contains_key("Miru-Version"));
        for prefix in ["Miru-Daemon", "Miru-Agent"] {
            for suffix in ["Version", "Host-Name", "Arch", "Language", "OS"] {
                let key = format!("{prefix}-{suffix}");
                assert!(headers.contains_key(key.as_str()), "missing {key}");
            }
        }
    }

    fn make_client() -> reqwest::Client {
        reqwest::Client::new()
    }
}

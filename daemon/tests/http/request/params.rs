// internal crates
use super::*;

pub mod meta {
    use super::*;

    #[test]
    fn correct_meta_fields() {
        let params = Params::get("https://example.com/api");
        let actual = params.meta().unwrap();
        let expected = request::Meta {
            method: reqwest::Method::GET,
            url: "https://example.com/api".to_string(),
            timeout: Duration::from_secs(10),
        };
        assert_eq!(actual, expected);
    }

    #[test]
    fn meta_with_query_params() {
        let params = Params::get("https://example.com/api")
            .with_query(miru_daemon::http::query::QueryParams::new().add("k", "v"));
        let actual = params.meta().unwrap();
        let expected = request::Meta {
            method: reqwest::Method::GET,
            url: "https://example.com/api?k=v".to_string(),
            timeout: Duration::from_secs(10),
        };
        assert_eq!(actual, expected);
    }
}

pub mod url_with_query {
    use super::*;

    #[test]
    fn empty_query_returns_url_unchanged() {
        let params = Params::get("https://example.com/api");
        let url = params.url_with_query().unwrap();
        assert_eq!(url, "https://example.com/api");
    }

    #[test]
    fn single_param() {
        let params = Params::get("https://example.com/api");
        let params =
            params.with_query(miru_daemon::http::query::QueryParams::new().add("key", "value"));
        let url = params.url_with_query().unwrap();
        assert_eq!(url, "https://example.com/api?key=value");
    }

    #[test]
    fn multiple_params() {
        let params = Params::get("https://example.com/api");
        let params = params.with_query(
            miru_daemon::http::query::QueryParams::new()
                .add("a", "1")
                .add("b", "2"),
        );
        let url = params.url_with_query().unwrap();
        assert_eq!(url, "https://example.com/api?a=1&b=2");
    }

    #[test]
    fn special_chars_are_percent_encoded() {
        let params = Params::get("https://example.com/api");
        let params = params.with_query(
            miru_daemon::http::query::QueryParams::new().add("q", "hello world&more"),
        );
        let url = params.url_with_query().unwrap();
        assert!(url.contains("hello+world"));
        assert!(url.contains("%26more"));
    }

    #[test]
    fn invalid_base_url_returns_error() {
        let params = Params::get("not-a-url");
        let params = params.with_query(miru_daemon::http::query::QueryParams::new().add("k", "v"));
        let result = params.url_with_query();
        assert!(matches!(result, Err(HTTPErr::InvalidURLErr(_))));
    }
}

pub mod constructors {
    use super::*;

    #[test]
    fn get() {
        let actual = Params::get("https://example.com");
        let expected = Params {
            method: reqwest::Method::GET,
            url: "https://example.com",
            query: Vec::new(),
            body: None,
            timeout: Duration::from_secs(10),
            token: None,
        };
        assert_eq!(actual, expected);
    }

    #[test]
    fn post() {
        let actual = Params::post("https://example.com", "body".into());
        let expected = Params {
            method: reqwest::Method::POST,
            url: "https://example.com",
            query: Vec::new(),
            body: Some("body".into()),
            timeout: Duration::from_secs(10),
            token: None,
        };
        assert_eq!(actual, expected);
    }

    #[test]
    fn patch() {
        let actual = Params::patch("https://example.com", "data".into());
        let expected = Params {
            method: reqwest::Method::PATCH,
            url: "https://example.com",
            query: Vec::new(),
            body: Some("data".into()),
            timeout: Duration::from_secs(10),
            token: None,
        };
        assert_eq!(actual, expected);
    }
}

pub mod builders {
    use super::*;

    #[test]
    fn with_token_sets_token() {
        let params = Params::get("https://example.com").with_token("my-token");
        assert_eq!(params.token, Some("my-token"));
    }

    #[test]
    fn with_query_sets_pairs() {
        let params = Params::get("https://example.com").with_query(
            miru_daemon::http::query::QueryParams::new()
                .add("a", "1")
                .add("b", "2"),
        );
        assert_eq!(params.query.len(), 2);
    }

    #[test]
    fn with_timeout_sets_timeout() {
        let params = Params::get("https://example.com").with_timeout(Duration::from_secs(30));
        assert_eq!(params.timeout, Duration::from_secs(30));
    }
}

#[test]
fn debug_redacts_token() {
    let params = Params::get("https://example.com").with_token("secret-value");
    let debug_output = format!("{:?}", params);
    assert!(debug_output.contains("[REDACTED]"));
    assert!(!debug_output.contains("secret-value"));
}

#[test]
fn debug_shows_absent_token_as_none() {
    let debug_output = format!("{:?}", Params::get("https://example.com"));
    assert!(debug_output.contains("token: None"));
    assert!(!debug_output.contains("[REDACTED]"));
}

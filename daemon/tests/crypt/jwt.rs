// internal crates
use miru_daemon::crypt::{base64, jwt, jwt::Claims, CryptErr};

// external crates
use chrono::Utc;
use serde_json::json;

pub mod decode {
    use super::*;

    #[test]
    fn invalid_jwt_format() {
        let cases = vec![
            ("", "empty string"),
            ("single_part", "one part"),
            ("two.parts", "two parts"),
            ("eyJ.eyJ.sig.extra", "four parts"),
        ];
        for (token, label) in cases {
            let result = jwt::decode(token);
            assert!(
                matches!(result, Err(CryptErr::InvalidJWTErr { .. })),
                "expected InvalidJWTErr for {label}, got {result:?}"
            );
        }
    }

    #[test]
    fn payload_not_decodable() {
        let payload = "arglechargle";
        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{payload}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
        );
        let result = jwt::decode(&token);
        println!("Result: {result:?}");
        assert!(result.is_err());
        assert!(matches!(
            result,
            Err(CryptErr::ConvertBytesToStringErr { .. })
        ));
    }

    #[test]
    fn invalid_payload_format() {
        for missing in ["iss", "aud", "sub", "exp", "iat"] {
            let mut payload = json!({
                "iss": "miru",
                "aud": "device",
                "exp": 1721517034,
                "iat": 1721495434,
                "sub": "75899aa4-b08a-4047-8526-880b1b832973"
            });
            payload.as_object_mut().unwrap().remove(missing);
            let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
            base64::encode_string_url_safe_no_pad(&payload.to_string())
            );
            let result = jwt::decode(&token);
            assert!(
                matches!(result, Err(CryptErr::InvalidJWTPayloadErr { .. })),
                "missing {missing}: {result:?}"
            );
        }
    }

    #[test]
    fn success() {
        let payload = json!({
            "iss": "miru",
            "aud": "device",
            "exp": 1721517034,
            "iat": 1721495434,
            "sub": "75899aa4-b08a-4047-8526-880b1b832973"
        })
        .to_string();

        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
            base64::encode_string_url_safe_no_pad(&payload)
        );
        let claims = jwt::decode(&token).unwrap();
        let expected = Claims {
            iss: "miru".to_string(),
            aud: "device".to_string(),
            exp: 1721517034,
            iat: 1721495434,
            sub: "75899aa4-b08a-4047-8526-880b1b832973".to_string(),
        };
        assert_eq!(claims, expected);
    }
}

pub mod extract_device_id {
    use super::*;

    #[test]
    fn payload_not_decodable() {
        let payload = "arglechargle";
        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{payload}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
        );
        let result = jwt::extract_device_id(&token).unwrap_err();
        println!("Result: {result:?}");
        assert!(matches!(result, CryptErr::ConvertBytesToStringErr { .. }));
    }

    #[test]
    fn success() {
        let payload = json!({
            "iss": "miru",
            "aud": "device",
            "exp": 1721517034,
            "iat": 1721495434,
            "sub": "75899aa4-b08a-4047-8526-880b1b832973"
        })
        .to_string();

        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
            base64::encode_string_url_safe_no_pad(&payload)
        );
        let device_id = jwt::extract_device_id(&token).unwrap();
        assert_eq!(device_id, "75899aa4-b08a-4047-8526-880b1b832973");
    }
}

pub mod validate_claims {
    use super::*;

    #[test]
    fn device_claims_invalid() {
        let now = Utc::now().timestamp();
        let invalid_claims = vec![
            Claims {
                iss: "Uncle Sam".to_string(),
                ..valid_claims(now)
            },
            Claims {
                aud: "user".to_string(),
                ..valid_claims(now)
            },
            Claims {
                iat: now + 1000,
                ..valid_claims(now)
            },
            Claims {
                exp: now - 1,
                ..valid_claims(now)
            },
        ];
        for claims in invalid_claims {
            let label = format!("{claims:?}");
            let result = jwt::validate_claims(claims);
            assert!(
                matches!(result, Err(CryptErr::InvalidJWTErr { .. })),
                "{label}: {result:?}"
            );
        }
    }

    fn valid_claims(now: i64) -> Claims {
        Claims {
            iss: "miru".to_string(),
            aud: "device".to_string(),
            iat: now,
            exp: now + 1000,
            sub: "75899aa4-b08a-4047-8526-880b1b832973".to_string(),
        }
    }

    #[test]
    fn device_claims_valid() {
        let now = Utc::now().timestamp();
        let device_id = jwt::validate_claims(valid_claims(now)).unwrap();
        assert_eq!(device_id, "75899aa4-b08a-4047-8526-880b1b832973");
    }

    #[test]
    fn iat_within_tolerance_is_valid() {
        let now = Utc::now().timestamp();
        let claim = Claims {
            iat: now + 10,
            ..valid_claims(now)
        };
        assert!(jwt::validate_claims(claim).is_ok());
    }
}

pub mod validate {
    use super::*;

    // NOTE: jwt::validate performs claims validation only (issuer, audience, expiry, iat).
    // It does NOT verify the cryptographic signature — that is the backend's responsibility.
    // The fabricated signature in these tests is therefore intentional.
    #[test]
    fn success() {
        let now = Utc::now().timestamp();
        let payload = json!({
            "iss": "miru",
            "aud": "device",
            "exp": now + 1000,
            "iat": now,
            "sub": "75899aa4-b08a-4047-8526-880b1b832973"
        })
        .to_string();

        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
            base64::encode_string_url_safe_no_pad(&payload)
        );
        let device_id = jwt::validate(&token).unwrap();
        assert_eq!(device_id, "75899aa4-b08a-4047-8526-880b1b832973");
    }

    #[test]
    fn expired_token() {
        let now = Utc::now().timestamp();
        let payload = json!({
            "iss": "miru",
            "aud": "device",
            "exp": now - 100,
            "iat": now - 200,
            "sub": "75899aa4-b08a-4047-8526-880b1b832973"
        })
        .to_string();

        let token = format!(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.{}.UIqAz_V-ZuZLIHUXwLHw-A2CrXBQrpXnJAMlVfmMXYY",
            base64::encode_string_url_safe_no_pad(&payload)
        );
        let result = jwt::validate(&token);
        assert!(matches!(result, Err(CryptErr::InvalidJWTErr { .. })));
    }

    #[test]
    fn invalid_format() {
        let result = jwt::validate("not.a.valid-token");
        assert!(result.is_err());
    }
}

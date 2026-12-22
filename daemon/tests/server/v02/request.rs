// internal crates
use device_api_v02::models as openapi;
use miru_daemon::calibrations::Filter;
use miru_daemon::models::InstanceFormat;
use miru_daemon::server::v02::request::LatestCalibrationsQuery;
use miru_daemon::services::calibration::CreateParams;

fn calibration_request(format: openapi::InstanceFormat) -> openapi::CreateCalibrationRequest {
    openapi::CreateCalibrationRequest {
        component: "arm".into(),
        role: Some("left".into()),
        serial_number: Some("SN-1".into()),
        reported_by: Some("Ada Lovelace".into()),
        aspect: Some("pose".into()),
        content: Box::new(openapi::InstanceContent::new(format, "offset: 1\n".into())),
    }
}

pub mod create_calibration_request {
    use super::*;

    #[test]
    fn converts_every_field() {
        let request = calibration_request(openapi::InstanceFormat::INSTANCE_FORMAT_YAML);

        let expected = CreateParams {
            component: "arm".into(),
            role: Some("left".into()),
            aspect: Some("pose".into()),
            serial_number: Some("SN-1".into()),
            reported_by: Some("Ada Lovelace".into()),
            format: InstanceFormat::Yaml,
            data: "offset: 1\n".into(),
        };
        assert_eq!(CreateParams::try_from(request).unwrap(), expected);
    }

    #[test]
    fn accepts_a_missing_role_and_aspect() {
        let mut request = calibration_request(openapi::InstanceFormat::INSTANCE_FORMAT_JSON);
        request.role = None;
        request.aspect = None;

        let params = CreateParams::try_from(request).unwrap();
        assert_eq!((params.role, params.aspect), (None, None));
    }

    #[test]
    fn maps_each_known_format() {
        let cases = [
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_JSON,
                InstanceFormat::Json,
            ),
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_YAML,
                InstanceFormat::Yaml,
            ),
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_JSONC,
                InstanceFormat::Jsonc,
            ),
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_XML,
                InstanceFormat::Xml,
            ),
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_CSV,
                InstanceFormat::Csv,
            ),
            (
                openapi::InstanceFormat::INSTANCE_FORMAT_TEXT,
                InstanceFormat::Text,
            ),
        ];
        for (format, want) in cases {
            let params = CreateParams::try_from(calibration_request(format)).unwrap();
            assert_eq!(params.format, want, "{format:?}");
        }
    }

    #[test]
    fn rejects_an_unknown_format() {
        let request = calibration_request(openapi::InstanceFormat::InstanceFormatUnknown);

        assert!(CreateParams::try_from(request).is_err());
    }

    #[test]
    fn rejects_a_null_role_or_aspect() {
        let mut role = calibration_request(openapi::InstanceFormat::INSTANCE_FORMAT_JSON);
        role.role = Some("null".into());
        let mut aspect = calibration_request(openapi::InstanceFormat::INSTANCE_FORMAT_JSON);
        aspect.aspect = Some("null".into());

        assert!(CreateParams::try_from(role).is_err());
        assert!(CreateParams::try_from(aspect).is_err());
    }
}

pub mod latest_calibrations_query {
    use super::*;

    #[test]
    fn splits_comma_separated_values() {
        let query = LatestCalibrationsQuery {
            component: Some("arm, leg,,".into()),
            role: Some("left,right".into()),
            aspect: Some(" pose ".into()),
        };

        let expected = Filter {
            legacy_component: vec!["arm".into(), "leg".into()],
            role: vec![Some("left".into()), Some("right".into())],
            aspect: vec![Some("pose".into())],
            component: vec![],
        };
        assert_eq!(Filter::from(query), expected);
    }

    #[test]
    fn maps_a_null_role_or_aspect_to_none() {
        let query = LatestCalibrationsQuery {
            component: Some("null".into()),
            role: Some("null,left".into()),
            aspect: Some("null".into()),
        };

        // lint:allow(funccomment) — a component is never missing, so `null` is only a slug there
        let expected = Filter {
            legacy_component: vec!["null".into()],
            role: vec![None, Some("left".into())],
            aspect: vec![None],
            component: vec![],
        };
        assert_eq!(Filter::from(query), expected);
    }

    #[test]
    fn an_empty_query_filters_nothing() {
        let filter = Filter::from(LatestCalibrationsQuery::default());

        assert_eq!(filter, Filter::default());
    }
}

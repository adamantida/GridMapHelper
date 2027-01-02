//! Модульные тесты доменной модели (Task 2): serde-контракт `.gridmap` v1,
//! дефолты новых полей, лимиты, разбор длительности, newtype-ID и геометрия
//! относительных координат `PathWaypoint`.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Debug;

use serde_json::json;

use crate::model::*;

const POINT_EPS: f32 = 1e-3;
const PARAM_EPS: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (tolerance {eps})"
    );
}

fn assert_point_close(actual: [f32; 2], expected: [f32; 2], context: &str) {
    assert_close(actual[0], expected[0], POINT_EPS, &format!("{context} (x)"));
    assert_close(actual[1], expected[1], POINT_EPS, &format!("{context} (y)"));
}

/// Проверяет, что enum сериализуется в lowercase wire-строку, переживает
/// roundtrip и отвергает неизвестное значение.
fn assert_wire_enum<T>(cases: &[(T, &str)])
where
    T: Debug + PartialEq + serde::Serialize + serde::de::DeserializeOwned,
{
    for (variant, wire) in cases {
        let json = serde_json::to_string(variant).expect("enum variant must serialize");
        assert_eq!(
            json,
            format!("\"{wire}\""),
            "enum variant must serialize as a lowercase wire string"
        );
        let decoded: T = serde_json::from_str(&json).expect("enum variant must deserialize");
        assert_eq!(
            &decoded, variant,
            "serde roundtrip must preserve the enum variant"
        );
    }
    assert!(
        serde_json::from_str::<T>("\"unknown\"").is_err(),
        "unknown enum value must be rejected"
    );
}

macro_rules! id_contract_tests {
    ($test_name:ident, $id_type:ty, $sample:literal, $other:literal) => {
        #[test]
        fn $test_name() {
            let from_str: $id_type = <$id_type>::from($sample);
            let from_string: $id_type = <$id_type>::from(String::from($sample));
            assert_eq!(
                from_str, from_string,
                "From<&str> and From<String> must agree"
            );
            assert_eq!(
                from_str.to_string(),
                $sample,
                "Display must print the raw ID"
            );
            let as_ref: &str = from_str.as_ref();
            assert_eq!(as_ref, $sample, "AsRef<str> must expose the raw ID");

            let json = serde_json::to_string(&from_str).expect("ID must serialize");
            assert_eq!(
                json,
                format!("\"{}\"", $sample),
                "ID newtype must serialize transparently as a JSON string"
            );
            let decoded: $id_type =
                serde_json::from_str(&json).expect("ID must deserialize from a JSON string");
            assert_eq!(decoded, from_str, "serde roundtrip must preserve the ID");

            let other: $id_type = <$id_type>::from($other);
            assert_ne!(from_str, other, "different ID strings must not be equal");

            let mut hashed = HashSet::new();
            assert!(hashed.insert(from_str.clone()));
            assert!(
                !hashed.insert(from_string.clone()),
                "equal IDs must hash identically"
            );
            assert!(hashed.insert(other.clone()));
            assert_eq!(
                hashed.len(),
                2,
                "distinct IDs must stay distinct in a HashSet"
            );

            let mut ordered = BTreeSet::new();
            ordered.insert(other.clone());
            ordered.insert(from_str.clone());
            let sorted: Vec<$id_type> = ordered.into_iter().collect();
            assert_eq!(
                sorted,
                vec![from_str, other],
                "Ord must order IDs lexicographically by their string"
            );
        }
    };
}

id_contract_tests!(location_id_contract, LocationId, "loc-a", "loc-b");
id_contract_tests!(anchor_id_contract, AnchorId, "pin-a", "pin-b");
id_contract_tests!(path_id_contract, PathId, "way-a", "way-b");
id_contract_tests!(note_id_contract, NoteId, "note-a", "note-b");
id_contract_tests!(group_id_contract, GroupId, "grp-a", "grp-b");
id_contract_tests!(asset_id_contract, AssetId, "asset-a", "asset-b");

fn sample_anchor() -> Anchor {
    Anchor {
        id: AnchorId::from("pin-pass-north"),
        name: "Северные ворота".to_owned(),
        u: 0.84,
        v: 0.3,
        size: None,
    }
}

fn sample_group() -> Group {
    Group {
        id: GroupId::from("grp-north"),
        name: "Северный путь".to_owned(),
        color: GroupColor::Gold,
        parent_id: None,
        hidden: false,
        locked: false,
    }
}

fn sample_location() -> Location {
    Location {
        id: LocationId::from("loc-pass"),
        title: "Старый перевал".to_owned(),
        description: "Горная тропа над облаками".to_owned(),
        image: AssetId::from("asset-pass"),
        x: -600.0,
        y: -250.0,
        width: 372.0,
        aspect: 1.4074,
        anchors: vec![
            sample_anchor(),
            Anchor {
                id: AnchorId::from("pin-pass-south"),
                name: "Южная тропа".to_owned(),
                u: 0.2,
                v: 0.9,
                size: None,
            },
        ],
        z_index: 7,
        group_id: Some(GroupId::from("grp-north")),
        hidden: false,
        locked: false,
    }
}

fn sample_path() -> Path {
    Path {
        id: PathId::from("way-salt"),
        from: AnchorId::from("pin-pass-north"),
        to: AnchorId::from("pin-harbor-market"),
        name: "Соляной тракт".to_owned(),
        duration: "3 дня".to_owned(),
        travel_hours: 72.0,
        kind: PathKind::Secret,
        shape: PathShape::Flex,
        routing: PathRouting::Around,
        bidirectional: false,
        bend: -0.2,
        waypoints: vec![
            PathWaypoint {
                along: 0.25,
                across: -0.125,
            },
            PathWaypoint {
                along: 0.75,
                across: 0.375,
            },
        ],
        description: "Тайный обход соляных лагун".to_owned(),
        z_index: 9,
        hidden: false,
        locked: false,
    }
}

fn sample_note() -> Note {
    Note {
        id: NoteId::from("note-rumor"),
        x: -604.0,
        y: 96.0,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Ink,
        title: "Слух из таверны".to_owned(),
        text: "В порту видели корабль без флага.".to_owned(),
        z_index: 12,
        group_id: Some(GroupId::from("grp-north")),
        attachment: Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: 0.25,
            v: 0.5,
        }),
        hidden: false,
        locked: false,
    }
}

#[test]
fn path_kind_wire_names_are_lowercase() {
    assert_wire_enum(&[
        (PathKind::Road, "road"),
        (PathKind::Trail, "trail"),
        (PathKind::Secret, "secret"),
    ]);
}

#[test]
fn path_shape_wire_names_are_lowercase() {
    assert_wire_enum(&[
        (PathShape::Curved, "curved"),
        (PathShape::Flex, "flex"),
        (PathShape::Angular, "angular"),
    ]);
}

#[test]
fn path_routing_wire_names_are_lowercase() {
    assert_wire_enum(&[(PathRouting::Over, "over"), (PathRouting::Around, "around")]);
}

#[test]
fn note_tone_wire_names_are_lowercase() {
    assert_wire_enum(&[
        (NoteTone::Parchment, "parchment"),
        (NoteTone::Ink, "ink"),
        (NoteTone::Wine, "wine"),
    ]);
}

#[test]
fn group_color_wire_names_are_lowercase() {
    assert_wire_enum(&[
        (GroupColor::Gold, "gold"),
        (GroupColor::Mint, "mint"),
        (GroupColor::Rose, "rose"),
        (GroupColor::Sky, "sky"),
        (GroupColor::Violet, "violet"),
        (GroupColor::Slate, "slate"),
    ]);
}

#[test]
fn limits_match_the_v1_contract() {
    assert_eq!(DEFAULT_BLOCK_Z, 0);
    assert_eq!(DEFAULT_PATH_Z, 5);
    assert_eq!(MAX_WAYPOINTS, 8);
    assert_eq!(MAX_ROUTE_ALTERNATIVES, 5);
    assert_eq!(DEFAULT_TRAVEL_HOURS, 24.0);
    assert_eq!(MAX_GROUP_NAME_CHARS, 60);
    assert_eq!(MIN_WAYPOINT_ALONG, -1.0);
    assert_eq!(MAX_WAYPOINT_ALONG, 2.0);
    assert_eq!(MIN_WAYPOINT_ACROSS, -2.0);
    assert_eq!(MAX_WAYPOINT_ACROSS, 2.0);
    assert_eq!(MIN_ATTACH, -2.0);
    assert_eq!(MAX_ATTACH, 3.0);
    assert_eq!(MIN_ANCHOR_SIZE, 4.0);
    assert_eq!(MAX_ANCHOR_SIZE, 32.0);
}

#[test]
fn default_impls_match_the_contract() {
    assert_eq!(PathKind::default(), PathKind::Road);
    assert_eq!(PathShape::default(), PathShape::Curved);
    assert_eq!(PathRouting::default(), PathRouting::Over);
    assert_eq!(NoteTone::default(), NoteTone::Parchment);
    assert_eq!(GroupColor::default(), GroupColor::Gold);
    assert_eq!(
        PathWaypoint::default(),
        PathWaypoint {
            along: 0.0,
            across: 0.0
        }
    );

    let project = Project::default();
    assert!(project.title.is_empty());
    assert!(project.locations.is_empty());
    assert!(project.paths.is_empty());
    assert!(project.notes.is_empty());
    assert!(project.groups.is_empty());
}

#[test]
fn max_waypoints_fit_into_a_path() {
    let waypoints: Vec<PathWaypoint> = (0..MAX_WAYPOINTS)
        .map(|index| PathWaypoint {
            along: index as f32 / MAX_WAYPOINTS as f32,
            across: (index as f32 - 4.0) / 8.0,
        })
        .collect();
    assert_eq!(waypoints.len(), MAX_WAYPOINTS);
    assert_eq!(waypoints.len(), 8);

    let mut path = sample_path();
    path.waypoints = waypoints;
    let json = serde_json::to_string(&path).expect("Path with MAX_WAYPOINTS must serialize");
    let decoded: Path =
        serde_json::from_str(&json).expect("Path with MAX_WAYPOINTS must deserialize");
    assert_eq!(decoded.waypoints.len(), MAX_WAYPOINTS);
    assert_eq!(decoded, path);
}

#[test]
fn parse_duration_hours_handles_contract_examples() {
    assert_eq!(parse_duration_hours("3 дня"), Some(72.0));
    assert_eq!(parse_duration_hours("2 дня"), Some(48.0));
    assert_eq!(parse_duration_hours("1 ночь"), Some(8.0));
    assert_eq!(parse_duration_hours("4 часа"), Some(4.0));
}

#[test]
fn parse_duration_hours_supports_all_unit_forms() {
    assert_eq!(parse_duration_hours("1 день"), Some(24.0));
    assert_eq!(parse_duration_hours("2 дня"), Some(48.0));
    assert_eq!(parse_duration_hours("5 дней"), Some(120.0));
    assert_eq!(parse_duration_hours("1 ночь"), Some(8.0));
    assert_eq!(parse_duration_hours("2 ночи"), Some(16.0));
    assert_eq!(parse_duration_hours("5 ночей"), Some(40.0));
    assert_eq!(parse_duration_hours("1 час"), Some(1.0));
    assert_eq!(parse_duration_hours("2 часа"), Some(2.0));
    assert_eq!(parse_duration_hours("5 часов"), Some(5.0));
}

#[test]
fn parse_duration_hours_accepts_decimals_case_and_edge_whitespace() {
    assert_eq!(parse_duration_hours("1.5 дня"), Some(36.0));
    assert_eq!(parse_duration_hours("1,5 дня"), Some(36.0));
    assert_eq!(parse_duration_hours("2.5 часа"), Some(2.5));
    assert_eq!(parse_duration_hours("2,5 часа"), Some(2.5));
    assert_eq!(parse_duration_hours("0.5 ночи"), Some(4.0));
    assert_eq!(parse_duration_hours("1,25 часа"), Some(1.25));
    assert_eq!(parse_duration_hours("0.75 дня"), Some(18.0));
    assert_eq!(parse_duration_hours("3,5 ночи"), Some(28.0));
    assert_eq!(parse_duration_hours("3 ДНЯ"), Some(72.0));
    assert_eq!(parse_duration_hours("1 Ночь"), Some(8.0));
    assert_eq!(parse_duration_hours("4 Часа"), Some(4.0));
    assert_eq!(parse_duration_hours("  3 дня  "), Some(72.0));
    assert_eq!(parse_duration_hours("\t2 дня\n"), Some(48.0));
    assert_eq!(parse_duration_hours("3дня"), Some(72.0));
    assert_eq!(parse_duration_hours("2  дня"), Some(48.0));
}

#[test]
fn parse_duration_hours_rejects_empty_garbage_and_non_positive() {
    for input in [
        "",
        "   ",
        "\t\n",
        "abc",
        "дня",
        "три дня",
        "3",
        "3 недели",
        "3.5.1 дня",
        "1,2,3 часа",
        "+3 дня",
        "3. дня",
        "3, дня",
        ".5 дня",
        ",5 дня",
        "3 дня назад",
        "1e2 дня",
        "inf часа",
        "NaN дня",
    ] {
        assert_eq!(
            parse_duration_hours(input),
            None,
            "input {input:?} must be rejected"
        );
    }

    for input in [
        "0 дней",
        "0 часа",
        "0.0 дня",
        "0,0 ночи",
        "+0 часов",
        "-1 дня",
        "-0.5 часа",
        "999999999999999999999999999999999999999999 дня",
        "99999999999999999999999999999999999999 дня",
        "50000000000000000000000000000000000000 ночей",
    ] {
        assert_eq!(
            parse_duration_hours(input),
            None,
            "non-positive or non-finite duration {input:?} must be rejected"
        );
    }
}

#[test]
fn time_units_format_and_parse_minutes_seconds_hours_and_days() {
    use crate::model::{TimeUnit, parse_duration_to_unit};

    assert_eq!(TimeUnit::Second.label(), "сек");
    assert_eq!(TimeUnit::Minute.label(), "мин");
    assert_eq!(TimeUnit::Hour.label(), "час");
    assert_eq!(TimeUnit::Day.label(), "день");
    assert_eq!(TimeUnit::Second.format_duration(1.0), "1 секунда");
    assert_eq!(TimeUnit::Second.format_duration(2.0), "2 секунды");
    assert_eq!(TimeUnit::Second.format_duration(5.0), "5 секунд");
    assert_eq!(TimeUnit::Minute.format_duration(1.0), "1 минута");
    assert_eq!(TimeUnit::Minute.format_duration(2.0), "2 минуты");
    assert_eq!(TimeUnit::Minute.format_duration(5.0), "5 минут");
    assert_eq!(TimeUnit::Hour.format_duration(1.0), "1 час");
    assert_eq!(TimeUnit::Hour.format_duration(2.0), "2 часа");
    assert_eq!(TimeUnit::Hour.format_duration(5.0), "5 часов");
    assert_eq!(TimeUnit::Hour.format_duration(0.5), "0,5 часа");
    assert_eq!(TimeUnit::Hour.format_duration(1.5), "1,5 часа");
    assert_eq!(TimeUnit::Day.format_duration(1.0), "1 день");
    assert_eq!(TimeUnit::Day.format_duration(2.0), "2 дня");
    assert_eq!(TimeUnit::Day.format_duration(5.0), "5 дней");

    assert_eq!(
        parse_duration_to_unit("30 сек"),
        Some((30.0, TimeUnit::Second))
    );
    assert_eq!(
        parse_duration_to_unit("45 секунд"),
        Some((45.0, TimeUnit::Second))
    );
    assert_eq!(
        parse_duration_to_unit("15 мин"),
        Some((15.0, TimeUnit::Minute))
    );
    assert_eq!(
        parse_duration_to_unit("2,5 минуты"),
        Some((2.5, TimeUnit::Minute))
    );
    assert_eq!(parse_duration_to_unit("1 ч"), Some((1.0, TimeUnit::Hour)));
    assert_eq!(parse_duration_to_unit("3 дня"), Some((3.0, TimeUnit::Day)));
    assert_eq!(
        parse_duration_to_unit("1 ночь"),
        Some((8.0, TimeUnit::Hour))
    );
    assert_eq!(
        parse_duration_to_unit("5 минут"),
        Some((5.0, TimeUnit::Minute))
    );
    assert!((parse_duration_hours("30 мин").unwrap() - 0.5).abs() < 1e-6);
    assert!((parse_duration_hours("45 сек").unwrap() - 45.0 / 3600.0).abs() < 1e-6);
    assert!((parse_duration_hours("2 дня").unwrap() - 48.0).abs() < 1e-6);
    for unit in TimeUnit::ALL {
        let text = unit.format_duration(2.0);
        let parsed = parse_duration_to_unit(&text).expect("formatted duration must parse");
        assert_eq!(parsed.1, unit);
        assert!((parsed.0 - 2.0).abs() < 1e-6, "{text}");
    }
}

#[test]
fn location_deserializes_with_defaults_for_new_fields() {
    let json = r#"{
        "id": "loc-pass",
        "title": "Старый перевал",
        "description": "Горная тропа над облаками",
        "image": "asset-pass",
        "x": -600.0,
        "y": -250.0,
        "width": 372.0,
        "aspect": 1.4074,
        "anchors": []
    }"#;
    let location: Location =
        serde_json::from_str(json).expect("minimal Location JSON must deserialize");
    assert_eq!(location.id, LocationId::from("loc-pass"));
    assert_eq!(location.image, AssetId::from("asset-pass"));
    assert!(location.anchors.is_empty());
    assert_eq!(location.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(location.z_index, 0);
    assert_eq!(location.group_id, None);
    assert!(
        !location.hidden,
        "legacy Location must default hidden=false"
    );
    assert!(
        !location.locked,
        "legacy Location must default locked=false"
    );
}

#[test]
fn path_deserializes_with_defaults_for_new_fields() {
    let json = r#"{
        "id": "way-salt",
        "from": "pin-pass-north",
        "to": "pin-harbor-market",
        "name": "Соляной тракт",
        "duration": "3 дня",
        "description": "Тайный обход соляных лагун"
    }"#;
    let path: Path = serde_json::from_str(json).expect("minimal Path JSON must deserialize");
    assert_eq!(path.id, PathId::from("way-salt"));
    assert_eq!(path.from, AnchorId::from("pin-pass-north"));
    assert_eq!(path.to, AnchorId::from("pin-harbor-market"));
    // Модель не разбирает duration: это делает загрузка (Task 5); дефолт — 24 часа.
    assert_eq!(path.travel_hours, DEFAULT_TRAVEL_HOURS);
    assert_eq!(path.travel_hours, 24.0);
    assert_eq!(path.kind, PathKind::Road);
    assert_eq!(path.shape, PathShape::Curved);
    assert_eq!(path.routing, PathRouting::Over);
    assert_eq!(path.bend, 0.0);
    assert!(path.waypoints.is_empty());
    assert_eq!(path.z_index, DEFAULT_PATH_Z);
    assert_eq!(path.z_index, 5);
    assert!(!path.hidden, "legacy Path must default hidden=false");
    assert!(!path.locked, "legacy Path must default locked=false");
}

#[test]
fn note_deserializes_with_defaults_for_new_fields() {
    let json = r#"{
        "id": "note-rumor",
        "x": -604.0,
        "y": 96.0,
        "tone": "parchment",
        "title": "Слух из таверны",
        "text": "В порту видели корабль без флага."
    }"#;
    let note: Note = serde_json::from_str(json).expect("minimal Note JSON must deserialize");
    assert_eq!(note.id, NoteId::from("note-rumor"));
    assert_eq!(note.tone, NoteTone::Parchment);
    assert_eq!(note.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(note.z_index, 0);
    assert_eq!(note.group_id, None);
    assert_eq!(note.attachment, None);
    assert!(!note.hidden, "legacy Note must default hidden=false");
    assert!(!note.locked, "legacy Note must default locked=false");
}

#[test]
fn group_deserializes_with_defaults_for_new_fields() {
    let json = r#"{
        "id": "grp-north",
        "name": "Северный путь",
        "color": "gold"
    }"#;
    let group: Group = serde_json::from_str(json).expect("minimal Group JSON must deserialize");
    assert_eq!(group.id, GroupId::from("grp-north"));
    assert_eq!(group.name, "Северный путь");
    assert_eq!(group.color, GroupColor::Gold);
    assert_eq!(
        group.parent_id, None,
        "legacy Group must default parentId=null"
    );
    assert!(!group.hidden, "legacy Group must default hidden=false");
    assert!(!group.locked, "legacy Group must default locked=false");

    let explicit: Group = serde_json::from_str(
        r#"{
            "id": "grp-child",
            "name": "Дочерняя",
            "color": "mint",
            "parentId": "grp-north",
            "hidden": true,
            "locked": true
        }"#,
    )
    .expect("explicit new Group fields must deserialize");
    assert_eq!(explicit.parent_id, Some(GroupId::from("grp-north")));
    assert!(explicit.hidden);
    assert!(explicit.locked);
}

#[test]
fn project_deserializes_with_empty_groups_by_default() {
    let json = r#"{
        "title": "Земли Семи Ветров",
        "locations": [],
        "paths": [],
        "notes": []
    }"#;
    let project: Project =
        serde_json::from_str(json).expect("minimal Project JSON must deserialize");
    assert_eq!(project.title, "Земли Семи Ветров");
    assert!(project.locations.is_empty());
    assert!(project.paths.is_empty());
    assert!(project.notes.is_empty());
    assert!(project.groups.is_empty());
}

#[test]
fn location_roundtrip_uses_camel_case_and_nested_anchors() {
    let location = sample_location();
    let value = serde_json::to_value(&location).expect("Location must serialize");

    assert_eq!(value["id"], json!("loc-pass"));
    assert_eq!(value["title"], json!("Старый перевал"));
    assert_eq!(value["image"], json!("asset-pass"));
    assert_eq!(value["zIndex"], json!(7));
    assert_eq!(value["groupId"], json!("grp-north"));
    assert_eq!(value["anchors"][0]["id"], json!("pin-pass-north"));
    assert_eq!(value["anchors"][0]["name"], json!("Северные ворота"));
    assert_eq!(value["anchors"][1]["id"], json!("pin-pass-south"));
    assert!(
        value.get("z_index").is_none(),
        "Rust field name z_index must not leak"
    );
    assert!(
        value.get("group_id").is_none(),
        "Rust field name group_id must not leak"
    );
    assert!(
        value.get("src").is_none(),
        "domain field must be `image`, not DTO `src`"
    );
    assert!(
        value.get("hidden").is_none(),
        "hidden=false must be omitted from Location JSON: {value}"
    );
    assert!(
        value.get("locked").is_none(),
        "locked=false must be omitted from Location JSON: {value}"
    );

    let decoded: Location =
        serde_json::from_value(value).expect("serialized Location must deserialize");
    assert_eq!(decoded, location);
}

#[test]
fn path_roundtrip_uses_camel_case_and_waypoints() {
    let path = sample_path();
    let value = serde_json::to_value(&path).expect("Path must serialize");

    assert_eq!(value["id"], json!("way-salt"));
    assert_eq!(value["from"], json!("pin-pass-north"));
    assert_eq!(value["to"], json!("pin-harbor-market"));
    assert_eq!(value["name"], json!("Соляной тракт"));
    assert_eq!(value["duration"], json!("3 дня"));
    assert_eq!(value["travelHours"], json!(72.0));
    assert_eq!(value["kind"], json!("secret"));
    assert_eq!(value["shape"], json!("flex"));
    assert_eq!(value["routing"], json!("around"));
    let bend = value["bend"]
        .as_f64()
        .expect("bend must serialize as a number");
    assert!(
        (bend - (-0.2)).abs() < 1e-6,
        "bend must serialize under its camelCase name with the original value"
    );
    assert_eq!(value["waypoints"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        value["waypoints"][0],
        json!({"along": 0.25, "across": -0.125})
    );
    assert_eq!(value["waypoints"][1]["along"], json!(0.75));
    assert_eq!(value["waypoints"][1]["across"], json!(0.375));
    assert_eq!(value["description"], json!("Тайный обход соляных лагун"));
    assert_eq!(value["zIndex"], json!(9));
    assert!(
        value.get("travel_hours").is_none(),
        "Rust field name travel_hours must not leak"
    );
    assert!(
        value.get("z_index").is_none(),
        "Rust field name z_index must not leak"
    );
    assert!(
        value.get("hidden").is_none(),
        "hidden=false must be omitted from Path JSON: {value}"
    );
    assert!(
        value.get("locked").is_none(),
        "locked=false must be omitted from Path JSON: {value}"
    );

    let decoded: Path = serde_json::from_value(value).expect("serialized Path must deserialize");
    assert_eq!(decoded, path);
}

#[test]
fn note_roundtrip_uses_nested_attachment_and_camel_case() {
    let note = sample_note();
    let value = serde_json::to_value(&note).expect("Note must serialize");

    assert_eq!(value["id"], json!("note-rumor"));
    assert_eq!(value["tone"], json!("ink"));
    assert_eq!(value["title"], json!("Слух из таверны"));
    assert_eq!(value["zIndex"], json!(12));
    assert_eq!(value["groupId"], json!("grp-north"));
    assert_eq!(
        value["attachment"],
        json!({"location": {"locationId": "loc-pass", "u": 0.25, "v": 0.5}})
    );
    assert!(
        value["attachment"].get("locationId").is_none(),
        "domain attachment is an enum with a camelCase variant wrapper: {value}"
    );
    assert!(
        value["attachment"]["location"].get("location_id").is_none(),
        "Rust field name location_id must not leak"
    );
    assert!(
        value.get("z_index").is_none(),
        "Rust field name z_index must not leak"
    );
    assert!(
        value.get("group_id").is_none(),
        "Rust field name group_id must not leak"
    );
    assert!(
        value.get("attachedTo").is_none(),
        "flat attachedTo is a persistence DTO field, not a domain field"
    );
    assert!(value.get("attachU").is_none(), "flat attachU is DTO-only");
    assert!(value.get("attachV").is_none(), "flat attachV is DTO-only");
    assert!(
        value.get("hidden").is_none(),
        "hidden=false must be omitted from Note JSON: {value}"
    );
    assert!(
        value.get("locked").is_none(),
        "locked=false must be omitted from Note JSON: {value}"
    );

    let decoded: Note = serde_json::from_value(value).expect("serialized Note must deserialize");
    assert_eq!(decoded, note);
}

#[test]
fn note_without_attachment_roundtrips() {
    let json = r#"{
        "id": "note-free",
        "x": 10.0,
        "y": 20.0,
        "tone": "wine",
        "title": "Свободная заметка",
        "text": "Текст заметки"
    }"#;
    let note: Note = serde_json::from_str(json).expect("minimal Note JSON must deserialize");
    assert_eq!(note.attachment, None);
    assert_eq!(note.group_id, None);

    let encoded = serde_json::to_string(&note).expect("Note must serialize");
    let decoded: Note = serde_json::from_str(&encoded).expect("Note must deserialize");
    assert_eq!(decoded, note);
    assert_eq!(decoded.attachment, None);
}

#[test]
fn group_roundtrip_uses_lowercase_color() {
    let group = sample_group();
    let value = serde_json::to_value(&group).expect("Group must serialize");
    assert_eq!(value["id"], json!("grp-north"));
    assert_eq!(value["name"], json!("Северный путь"));
    assert_eq!(value["color"], json!("gold"));
    assert!(
        value.get("parentId").is_none(),
        "parentId=None must be omitted from Group JSON: {value}"
    );
    assert!(
        value.get("hidden").is_none(),
        "hidden=false must be omitted from Group JSON: {value}"
    );
    assert!(
        value.get("locked").is_none(),
        "locked=false must be omitted from Group JSON: {value}"
    );

    let decoded: Group = serde_json::from_value(value).expect("serialized Group must deserialize");
    assert_eq!(decoded, group);
}

#[test]
fn hidden_locked_and_group_parent_serialize_only_when_set_and_roundtrip() {
    // Group: parentId/hidden/locked появляются только при заданных значениях.
    let mut group = sample_group();
    group.parent_id = Some(GroupId::from("grp-root"));
    group.hidden = true;
    group.locked = true;
    let value = serde_json::to_value(&group).expect("Group must serialize");
    assert_eq!(value["parentId"], json!("grp-root"));
    assert_eq!(value["hidden"], json!(true));
    assert_eq!(value["locked"], json!(true));
    assert!(
        value.get("parent_id").is_none(),
        "Rust field name parent_id must not leak"
    );
    let decoded: Group = serde_json::from_value(value).expect("Group must deserialize");
    assert_eq!(decoded, group);

    // Location: true-флаги пишутся и переживают roundtrip.
    let mut location = sample_location();
    location.hidden = true;
    location.locked = true;
    let value = serde_json::to_value(&location).expect("Location must serialize");
    assert_eq!(value["hidden"], json!(true));
    assert_eq!(value["locked"], json!(true));
    let decoded: Location = serde_json::from_value(value).expect("Location must deserialize");
    assert_eq!(decoded, location);

    // Path: true-флаги пишутся и переживают roundtrip.
    let mut path = sample_path();
    path.hidden = true;
    path.locked = true;
    let value = serde_json::to_value(&path).expect("Path must serialize");
    assert_eq!(value["hidden"], json!(true));
    assert_eq!(value["locked"], json!(true));
    let decoded: Path = serde_json::from_value(value).expect("Path must deserialize");
    assert_eq!(decoded, path);

    // Note: true-флаги пишутся и переживают roundtrip.
    let mut note = sample_note();
    note.hidden = true;
    note.locked = true;
    let value = serde_json::to_value(&note).expect("Note must serialize");
    assert_eq!(value["hidden"], json!(true));
    assert_eq!(value["locked"], json!(true));
    let decoded: Note = serde_json::from_value(value).expect("Note must deserialize");
    assert_eq!(decoded, note);

    // Явные false в старом/новом JSON читаются как false и снова опускаются.
    let location: Location = serde_json::from_value(json!({
        "id": "loc-explicit",
        "title": "Явные флаги",
        "description": "",
        "image": "asset-x",
        "x": 0.0,
        "y": 0.0,
        "width": 100.0,
        "aspect": 1.0,
        "anchors": [],
        "hidden": false,
        "locked": false
    }))
    .expect("explicit false flags must deserialize");
    assert!(!location.hidden && !location.locked);
    let value = serde_json::to_value(&location).expect("Location must serialize");
    assert!(value.get("hidden").is_none() && value.get("locked").is_none());
}

#[test]
fn viewport_roundtrip_keeps_x_y_zoom() {
    let viewport = Viewport {
        x: 644.97,
        y: 290.48,
        zoom: 0.8159,
    };
    let value = serde_json::to_value(viewport).expect("Viewport must serialize");
    assert!(value.get("x").is_some(), "Viewport must serialize x");
    assert!(value.get("y").is_some(), "Viewport must serialize y");
    assert!(value.get("zoom").is_some(), "Viewport must serialize zoom");

    let decoded: Viewport =
        serde_json::from_value(value).expect("serialized Viewport must deserialize");
    assert_eq!(decoded, viewport);
}

#[test]
fn project_roundtrip_keeps_all_collections() {
    let project = Project {
        title: "Земли Семи Ветров".to_owned(),
        locations: vec![sample_location()],
        paths: vec![sample_path()],
        notes: vec![sample_note()],
        groups: vec![sample_group()],
    };
    let json = serde_json::to_string(&project).expect("Project must serialize");
    let value: serde_json::Value = serde_json::from_str(&json).expect("Project JSON must parse");

    assert_eq!(value["title"], json!("Земли Семи Ветров"));
    assert_eq!(value["locations"][0]["id"], json!("loc-pass"));
    assert_eq!(value["paths"][0]["id"], json!("way-salt"));
    assert_eq!(value["paths"][0]["travelHours"], json!(72.0));
    assert_eq!(value["notes"][0]["id"], json!("note-rumor"));
    assert_eq!(
        value["notes"][0]["attachment"]["location"]["locationId"],
        json!("loc-pass")
    );
    assert_eq!(value["groups"][0]["id"], json!("grp-north"));
    assert_eq!(value["groups"][0]["color"], json!("gold"));
    assert!(
        value.get("nodes").is_none(),
        "domain uses `locations`, not DTO `nodes`"
    );
    assert!(
        value.get("roads").is_none(),
        "domain uses `paths`, not DTO `roads`"
    );

    let decoded: Project = serde_json::from_str(&json).expect("Project must deserialize");
    assert_eq!(decoded, project);
}

#[test]
fn path_waypoint_roundtrips_through_json() {
    let waypoint = PathWaypoint {
        along: 0.25,
        across: -0.5,
    };
    let json = serde_json::to_string(&waypoint).expect("PathWaypoint must serialize");
    assert_eq!(json, r#"{"along":0.25,"across":-0.5}"#);

    let decoded: PathWaypoint = serde_json::from_str(&json).expect("PathWaypoint must deserialize");
    assert_eq!(decoded, waypoint);
    assert_eq!(decoded.along, 0.25);
    assert_eq!(decoded.across, -0.5);
}

#[test]
fn waypoint_to_world_matches_the_chord_formula() {
    let a = [10.0, 20.0];
    let b = [110.0, 70.0];
    // d = (100, 50), perp(d) = (-50, 100).
    assert_point_close(
        PathWaypoint {
            along: 0.0,
            across: 0.0,
        }
        .to_world(a, b),
        [10.0, 20.0],
        "along=0, across=0 must return A",
    );
    assert_point_close(
        PathWaypoint {
            along: 1.0,
            across: 0.0,
        }
        .to_world(a, b),
        [110.0, 70.0],
        "along=1, across=0 must return B",
    );
    assert_point_close(
        PathWaypoint {
            along: 0.5,
            across: 0.0,
        }
        .to_world(a, b),
        [60.0, 45.0],
        "along=0.5, across=0 must return the chord midpoint",
    );
    assert_point_close(
        PathWaypoint {
            along: 0.25,
            across: 0.5,
        }
        .to_world(a, b),
        [10.0, 82.5],
        "along=0.25, across=0.5 must follow A + along*d + across*perp(d)",
    );
    assert_point_close(
        PathWaypoint {
            along: 0.5,
            across: -1.0,
        }
        .to_world(a, b),
        [110.0, -55.0],
        "negative across must move to the opposite side of the chord",
    );
    assert_point_close(
        PathWaypoint {
            along: 0.5,
            across: 0.25,
        }
        .to_world([0.0, 0.0], [0.0, 100.0]),
        [-25.0, 50.0],
        "perp(dx, dy) must be (-dy, dx)",
    );
}

#[test]
fn waypoint_from_world_matches_the_exact_formula() {
    let a = [10.0, 20.0];
    let b = [110.0, 70.0];
    let waypoint = PathWaypoint::from_world(a, b, [10.0, 82.5]);
    assert_close(
        waypoint.along,
        0.25,
        PARAM_EPS,
        "along for the exact formula point",
    );
    assert_close(
        waypoint.across,
        0.5,
        PARAM_EPS,
        "across for the exact formula point",
    );

    let vertical = PathWaypoint::from_world([0.0, 0.0], [0.0, 100.0], [-25.0, 50.0]);
    assert_close(vertical.along, 0.5, PARAM_EPS, "along on a vertical chord");
    assert_close(
        vertical.across,
        0.25,
        PARAM_EPS,
        "across on a vertical chord",
    );
}

#[test]
fn waypoint_world_and_relative_coordinates_are_inverse() {
    let a = [-40.0, 15.0];
    let b = [160.0, -85.0];
    for (along, across) in [
        (0.0, 0.0),
        (1.0, 0.0),
        (0.25, 0.5),
        (0.5, -1.0),
        (1.0 / 3.0, 0.12),
        (-1.0, 0.5),
        (-0.5, -1.25),
        (1.5, 2.0),
        (2.0, -2.0),
    ] {
        let waypoint = PathWaypoint { along, across };
        let world = waypoint.to_world(a, b);
        let restored = PathWaypoint::from_world(a, b, world);
        assert_close(
            restored.along,
            along,
            PARAM_EPS,
            "along must survive the roundtrip",
        );
        assert_close(
            restored.across,
            across,
            PARAM_EPS,
            "across must survive the roundtrip",
        );
    }
}

#[test]
fn waypoint_world_position_follows_chord_endpoints() {
    let start = [0.0, 0.0];
    let end = [100.0, 0.0];
    let waypoint = PathWaypoint {
        along: 0.5,
        across: 0.25,
    };

    let original = waypoint.to_world(start, end);
    assert_point_close(original, [50.0, 25.0], "reference world point");

    let moved_start = [0.0, 20.0];
    let after_start_move = waypoint.to_world(moved_start, end);
    assert_point_close(
        after_start_move,
        [55.0, 35.0],
        "moving A must move the waypoint with the new chord",
    );
    assert_ne!(
        after_start_move, original,
        "moving A must change the world point"
    );
    let restored_after_start_move = PathWaypoint::from_world(moved_start, end, after_start_move);
    assert_close(
        restored_after_start_move.along,
        waypoint.along,
        PARAM_EPS,
        "along must stay relative after moving A",
    );
    assert_close(
        restored_after_start_move.across,
        waypoint.across,
        PARAM_EPS,
        "across must stay relative after moving A",
    );

    let moved_end = [120.0, 40.0];
    let after_end_move = waypoint.to_world(start, moved_end);
    assert_point_close(
        after_end_move,
        [50.0, 50.0],
        "moving B must move the waypoint with the new chord",
    );
    assert_ne!(
        after_end_move, original,
        "moving B must change the world point"
    );
    let restored_after_end_move = PathWaypoint::from_world(start, moved_end, after_end_move);
    assert_close(
        restored_after_end_move.along,
        waypoint.along,
        PARAM_EPS,
        "along must stay relative after moving B",
    );
    assert_close(
        restored_after_end_move.across,
        waypoint.across,
        PARAM_EPS,
        "across must stay relative after moving B",
    );
}

#[test]
fn waypoint_from_world_handles_degenerate_chord_without_nan() {
    let a = [5.0, 7.0];
    let degenerate = PathWaypoint::from_world(a, a, [123.0, -45.0]);
    assert_eq!(
        degenerate,
        PathWaypoint {
            along: 0.0,
            across: 0.0
        }
    );
    assert_eq!(degenerate.along, 0.0);
    assert_eq!(degenerate.across, 0.0);
    assert!(degenerate.along.is_finite() && degenerate.across.is_finite());

    let world = degenerate.to_world(a, a);
    assert!(world[0].is_finite() && world[1].is_finite());
    assert_point_close(world, a, "zero chord must map to A");
}

// ---------------------------------------------------------------------------
// QA: скрытие, блокировка, дерево групп и видимый проект
// ---------------------------------------------------------------------------

fn group_with(id: &str, parent: Option<&str>, hidden: bool, locked: bool) -> Group {
    Group {
        id: GroupId::from(id),
        name: id.to_owned(),
        color: GroupColor::Gold,
        parent_id: parent.map(GroupId::from),
        hidden,
        locked,
    }
}

fn location_with(
    id: &str,
    anchor_ids: &[&str],
    group_id: Option<&str>,
    hidden: bool,
    locked: bool,
) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        aspect: 1.0,
        anchors: anchor_ids
            .iter()
            .map(|anchor_id| Anchor {
                id: AnchorId::from(*anchor_id),
                name: (*anchor_id).to_owned(),
                u: 0.5,
                v: 0.5,
                size: None,
            })
            .collect(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: group_id.map(GroupId::from),
        hidden,
        locked,
    }
}

fn note_with(id: &str, group_id: Option<&str>, hidden: bool, locked: bool) -> Note {
    Note {
        id: NoteId::from(id),
        x: 0.0,
        y: 0.0,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: id.to_owned(),
        text: String::new(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: group_id.map(GroupId::from),
        attachment: None,
        hidden,
        locked,
    }
}

fn path_with(id: &str, from: &str, to: &str, hidden: bool, locked: bool) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: id.to_owned(),
        duration: String::new(),
        travel_hours: DEFAULT_TRAVEL_HOURS,
        kind: PathKind::Road,
        shape: PathShape::Curved,
        routing: PathRouting::Over,
        bidirectional: false,
        bend: 0.0,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden,
        locked,
    }
}

#[test]
fn group_tree_helpers_walk_ancestors_roots_and_descendants() {
    let project = Project {
        title: "Дерево".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes: Vec::new(),
        groups: vec![
            group_with("grp-root", None, false, false),
            group_with("grp-child", Some("grp-root"), false, false),
            group_with("grp-grand", Some("grp-child"), false, false),
            group_with("grp-sibling", Some("grp-root"), false, false),
            group_with("grp-other", None, false, false),
        ],
    };
    let ancestors = |id: &str| -> Vec<String> {
        group_ancestor_ids(&project, &GroupId::from(id))
            .into_iter()
            .map(|group_id| group_id.to_string())
            .collect()
    };
    let descendants = |id: &str| -> Vec<String> {
        group_descendant_ids(&project, &GroupId::from(id))
            .into_iter()
            .map(|group_id| group_id.to_string())
            .collect()
    };

    assert_eq!(ancestors("grp-root"), vec!["grp-root"]);
    assert_eq!(ancestors("grp-child"), vec!["grp-child", "grp-root"]);
    assert_eq!(
        ancestors("grp-grand"),
        vec!["grp-grand", "grp-child", "grp-root"]
    );
    assert_eq!(ancestors("grp-sibling"), vec!["grp-sibling", "grp-root"]);
    assert_eq!(ancestors("grp-other"), vec!["grp-other"]);
    assert!(ancestors("grp-missing").is_empty());

    assert_eq!(
        group_root_id(&project, &GroupId::from("grp-root")),
        Some(GroupId::from("grp-root"))
    );
    assert_eq!(
        group_root_id(&project, &GroupId::from("grp-grand")),
        Some(GroupId::from("grp-root"))
    );
    assert_eq!(
        group_root_id(&project, &GroupId::from("grp-sibling")),
        Some(GroupId::from("grp-root"))
    );
    assert_eq!(
        group_root_id(&project, &GroupId::from("grp-other")),
        Some(GroupId::from("grp-other"))
    );
    assert_eq!(group_root_id(&project, &GroupId::from("grp-missing")), None);

    assert_eq!(
        descendants("grp-root"),
        vec!["grp-root", "grp-child", "grp-sibling", "grp-grand"],
        "BFS order: subtree root, then children in project order"
    );
    assert_eq!(descendants("grp-child"), vec!["grp-child", "grp-grand"]);
    assert_eq!(descendants("grp-grand"), vec!["grp-grand"]);
    assert_eq!(descendants("grp-sibling"), vec!["grp-sibling"]);
    assert!(descendants("grp-missing").is_empty());
}

#[test]
fn group_tree_helpers_are_cycle_safe() {
    let mut project = Project {
        title: "Цикл".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes: Vec::new(),
        groups: vec![
            group_with("grp-a", Some("grp-b"), false, false),
            group_with("grp-b", Some("grp-a"), false, false),
        ],
    };
    let a = GroupId::from("grp-a");
    let b = GroupId::from("grp-b");
    assert_eq!(
        group_ancestor_ids(&project, &a)
            .iter()
            .map(GroupId::as_str)
            .collect::<Vec<_>>(),
        ["grp-a", "grp-b"]
    );
    assert_eq!(group_root_id(&project, &a), Some(b.clone()));
    assert_eq!(
        group_descendant_ids(&project, &a)
            .iter()
            .map(GroupId::as_str)
            .collect::<Vec<_>>(),
        ["grp-a", "grp-b"]
    );
    assert!(!effective_group_hidden(&project, &a));
    assert!(!effective_group_locked(&project, &b));

    project.groups[0].hidden = true;
    project.groups[1].locked = true;
    assert!(effective_group_hidden(&project, &b));
    assert!(effective_group_locked(&project, &a));
}

#[test]
fn effective_hidden_and_locked_inherit_through_nested_groups() {
    let project = Project {
        title: "Наследование".to_owned(),
        locations: vec![
            location_with(
                "loc-in-grand",
                &["pin-in-grand"],
                Some("grp-grand"),
                false,
                false,
            ),
            location_with(
                "loc-in-other",
                &["pin-in-other"],
                Some("grp-other"),
                false,
                false,
            ),
            location_with("loc-un-grouped", &["pin-un-grouped"], None, false, false),
            location_with("loc-own-flags", &[], None, true, true),
        ],
        paths: Vec::new(),
        notes: vec![
            note_with("note-in-child", Some("grp-child"), false, false),
            note_with("note-in-other", Some("grp-other"), false, false),
            note_with("note-own-flags", None, true, true),
        ],
        groups: vec![
            group_with("grp-root", None, true, false),
            group_with("grp-child", Some("grp-root"), false, true),
            group_with("grp-grand", Some("grp-child"), false, false),
            group_with("grp-other", None, false, false),
        ],
    };
    assert!(effective_group_hidden(&project, &GroupId::from("grp-root")));
    assert!(effective_group_hidden(
        &project,
        &GroupId::from("grp-child")
    ));
    assert!(effective_group_hidden(
        &project,
        &GroupId::from("grp-grand")
    ));
    assert!(!effective_group_hidden(
        &project,
        &GroupId::from("grp-other")
    ));
    assert!(!effective_group_locked(
        &project,
        &GroupId::from("grp-root")
    ));
    assert!(effective_group_locked(
        &project,
        &GroupId::from("grp-child")
    ));
    assert!(effective_group_locked(
        &project,
        &GroupId::from("grp-grand")
    ));
    assert!(!effective_group_locked(
        &project,
        &GroupId::from("grp-other")
    ));

    let location = |id: &str| {
        project
            .locations
            .iter()
            .find(|location| location.id.as_str() == id)
            .expect("location must exist")
    };
    assert!(effective_location_hidden(
        &project,
        location("loc-in-grand")
    ));
    assert!(effective_location_locked(
        &project,
        location("loc-in-grand")
    ));
    assert!(!effective_location_hidden(
        &project,
        location("loc-in-other")
    ));
    assert!(!effective_location_locked(
        &project,
        location("loc-in-other")
    ));
    assert!(!effective_location_hidden(
        &project,
        location("loc-un-grouped")
    ));
    assert!(!effective_location_locked(
        &project,
        location("loc-un-grouped")
    ));
    assert!(effective_location_hidden(
        &project,
        location("loc-own-flags")
    ));
    assert!(effective_location_locked(
        &project,
        location("loc-own-flags")
    ));

    let note = |id: &str| {
        project
            .notes
            .iter()
            .find(|note| note.id.as_str() == id)
            .expect("note must exist")
    };
    assert!(effective_note_hidden(&project, note("note-in-child")));
    assert!(effective_note_locked(&project, note("note-in-child")));
    assert!(!effective_note_hidden(&project, note("note-in-other")));
    assert!(!effective_note_locked(&project, note("note-in-other")));
    assert!(effective_note_hidden(&project, note("note-own-flags")));
    assert!(effective_note_locked(&project, note("note-own-flags")));
}

#[test]
fn effective_path_hidden_checks_own_flag_endpoint_locations_and_missing_anchors() {
    let project = Project {
        title: "Пути".to_owned(),
        locations: vec![
            location_with("loc-a", &["pin-a"], None, false, false),
            location_with("loc-b", &["pin-b"], None, false, false),
            location_with("loc-hidden", &["pin-hidden"], None, true, false),
            location_with(
                "loc-group-hidden",
                &["pin-group-hidden"],
                Some("grp-hidden"),
                false,
                false,
            ),
        ],
        paths: vec![
            path_with("way-visible", "pin-a", "pin-b", false, false),
            path_with("way-own-hidden", "pin-a", "pin-b", true, false),
            path_with("way-own-locked", "pin-a", "pin-b", false, true),
            path_with("way-to-hidden", "pin-a", "pin-hidden", false, false),
            path_with("way-from-hidden", "pin-hidden", "pin-a", false, false),
            path_with("way-missing-from", "pin-missing", "pin-a", false, false),
            path_with("way-missing-to", "pin-a", "pin-missing", false, false),
            path_with(
                "way-group-hidden",
                "pin-a",
                "pin-group-hidden",
                false,
                false,
            ),
        ],
        notes: Vec::new(),
        groups: vec![group_with("grp-hidden", None, true, false)],
    };
    let path = |id: &str| {
        project
            .paths
            .iter()
            .find(|path| path.id.as_str() == id)
            .expect("path must exist")
    };

    assert!(!effective_path_hidden(&project, path("way-visible")));
    assert!(!effective_path_locked(&project, path("way-visible")));
    assert!(effective_path_hidden(&project, path("way-own-hidden")));
    assert!(!effective_path_hidden(&project, path("way-own-locked")));
    assert!(effective_path_locked(&project, path("way-own-locked")));
    assert!(effective_path_hidden(&project, path("way-to-hidden")));
    assert!(effective_path_hidden(&project, path("way-from-hidden")));
    assert!(effective_path_hidden(&project, path("way-missing-from")));
    assert!(effective_path_hidden(&project, path("way-missing-to")));
    assert!(effective_path_hidden(&project, path("way-group-hidden")));
}

#[test]
fn visible_project_filters_hidden_objects_and_keeps_groups() {
    let project = Project {
        title: "Видимый".to_owned(),
        locations: vec![
            location_with("loc-visible", &["pin-a"], None, false, false),
            location_with("loc-hidden", &["pin-hidden"], None, true, false),
            location_with(
                "loc-ghost",
                &["pin-ghost"],
                Some("grp-hidden"),
                false,
                false,
            ),
        ],
        paths: vec![
            path_with("way-visible", "pin-a", "pin-a", false, false),
            path_with("way-to-hidden", "pin-a", "pin-hidden", false, false),
            path_with("way-own-hidden", "pin-a", "pin-a", true, false),
            path_with("way-ghost", "pin-a", "pin-ghost", false, false),
        ],
        notes: vec![
            note_with("note-visible", None, false, false),
            note_with("note-hidden", None, true, false),
            note_with("note-ghost", Some("grp-hidden"), false, false),
        ],
        groups: vec![
            group_with("grp-visible", None, false, false),
            group_with("grp-hidden", Some("grp-visible"), true, false),
        ],
    };

    let visible = visible_project(&project);
    assert_eq!(visible.title, "Видимый");
    assert_eq!(
        visible
            .locations
            .iter()
            .map(|location| location.id.as_str())
            .collect::<Vec<_>>(),
        ["loc-visible"]
    );
    assert_eq!(
        visible
            .paths
            .iter()
            .map(|path| path.id.as_str())
            .collect::<Vec<_>>(),
        ["way-visible"]
    );
    assert_eq!(
        visible
            .notes
            .iter()
            .map(|note| note.id.as_str())
            .collect::<Vec<_>>(),
        ["note-visible"]
    );
    assert_eq!(
        visible.groups, project.groups,
        "groups are preserved as-is in visible_project"
    );
    assert_eq!(project.locations.len(), 3, "source project is not mutated");
    assert_eq!(project.paths.len(), 4, "source project is not mutated");
    assert_eq!(project.notes.len(), 3, "source project is not mutated");
}

// ---------------------------------------------------------------------------
// QA: размер якоря, цели привязки заметок и подписи
// ---------------------------------------------------------------------------

#[test]
fn anchor_size_defaults_none_serializes_only_when_set_and_roundtrips() {
    let legacy: Anchor = serde_json::from_str(r#"{"id":"pin-a","name":"Ворота","u":0.84,"v":0.3}"#)
        .expect("legacy Anchor JSON without size must deserialize");
    assert_eq!(legacy.size, None, "legacy Anchor must default size=None");

    let anchor = sample_anchor();
    let value = serde_json::to_value(&anchor).expect("Anchor must serialize");
    assert_eq!(value["id"], json!("pin-pass-north"));
    assert!(
        value.get("size").is_none(),
        "size=None must be omitted from Anchor JSON: {value}"
    );
    let decoded: Anchor = serde_json::from_value(value).expect("Anchor must deserialize");
    assert_eq!(decoded, anchor);

    let mut sized = sample_anchor();
    sized.size = Some(12.5);
    let value = serde_json::to_value(&sized).expect("sized Anchor must serialize");
    assert_eq!(value["size"], json!(12.5_f32));
    let decoded: Anchor = serde_json::from_value(value).expect("sized Anchor must deserialize");
    assert_eq!(decoded, sized);
    assert_eq!(decoded.size, Some(12.5));

    // Size внутри Location: пишется только у якорей с заданным размером.
    let mut location = sample_location();
    location.anchors[0].size = Some(MAX_ANCHOR_SIZE);
    let value = serde_json::to_value(&location).expect("Location must serialize");
    assert_eq!(value["anchors"][0]["size"], json!(32.0_f32));
    assert!(
        value["anchors"][1].get("size").is_none(),
        "anchor with size=None must omit size: {value}"
    );
    let decoded: Location = serde_json::from_value(value).expect("Location must deserialize");
    assert_eq!(decoded, location);

    // Явный null читается как None.
    let explicit_null: Anchor =
        serde_json::from_str(r#"{"id":"pin-b","name":"Точка","u":0.1,"v":0.2,"size":null}"#)
            .expect("explicit null size must deserialize");
    assert_eq!(explicit_null.size, None);
}

fn assert_note_attachment_roundtrip(attachment: NoteAttachment, expected: serde_json::Value) {
    let value = serde_json::to_value(&attachment).expect("NoteAttachment must serialize");
    assert_eq!(value, expected);
    let decoded: NoteAttachment =
        serde_json::from_value(value).expect("NoteAttachment must deserialize");
    assert_eq!(decoded, attachment);
}

#[test]
fn note_attachment_enum_wire_format_covers_all_targets_and_roundtrips() {
    assert_note_attachment_roundtrip(
        NoteAttachment::Location {
            location_id: LocationId::from("loc-a"),
            u: 0.25,
            v: -1.5,
        },
        json!({"location": {"locationId": "loc-a", "u": 0.25, "v": -1.5}}),
    );
    assert_note_attachment_roundtrip(
        NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            offset_x: 12.5,
            offset_y: -7.25,
        },
        json!({"anchor": {"anchorId": "pin-a", "offsetX": 12.5, "offsetY": -7.25}}),
    );
    assert_note_attachment_roundtrip(
        NoteAttachment::Path {
            path_id: PathId::from("way-a"),
        },
        json!({"path": {"pathId": "way-a"}}),
    );
    assert_note_attachment_roundtrip(
        NoteAttachment::Group {
            group_id: GroupId::from("grp-a"),
        },
        json!({"group": {"groupId": "grp-a"}}),
    );

    // Note с каждой целью переживает serde-roundtrip.
    for attachment in [
        NoteAttachment::Location {
            location_id: LocationId::from("loc-a"),
            u: 0.25,
            v: 0.5,
        },
        NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            offset_x: 8.0,
            offset_y: -3.0,
        },
        NoteAttachment::Path {
            path_id: PathId::from("way-a"),
        },
        NoteAttachment::Group {
            group_id: GroupId::from("grp-a"),
        },
    ] {
        let mut note = sample_note();
        note.attachment = Some(attachment);
        let json = serde_json::to_string(&note).expect("Note must serialize");
        let value: serde_json::Value = serde_json::from_str(&json).expect("Note JSON must parse");
        assert!(
            value["attachment"].get("location_id").is_none()
                && value["attachment"].get("offset_x").is_none()
                && value["attachment"].get("path_id").is_none()
                && value["attachment"].get("group_id").is_none(),
            "Rust field names must not leak into Note JSON: {value}"
        );
        let decoded: Note = serde_json::from_str(&json).expect("Note must deserialize");
        assert_eq!(decoded, note);
    }
}

#[test]
fn note_attachment_label_covers_every_target_and_missing_targets() {
    let mut project = Project {
        title: "Подписи".to_owned(),
        locations: vec![
            location_with(
                "loc-a",
                &["pin-blank", "pin-named", "pin-whitespace"],
                None,
                false,
                false,
            ),
            location_with(
                "loc-blank",
                &["pin-in-blank", "pin-blank-in-blank"],
                None,
                false,
                false,
            ),
        ],
        paths: vec![
            path_with("way-named", "pin-named", "pin-blank", false, false),
            path_with("way-blank", "pin-blank", "pin-named", false, false),
        ],
        notes: Vec::new(),
        groups: vec![
            group_with("grp-named", None, false, false),
            group_with("grp-blank", None, false, false),
        ],
    };
    project.locations[0].title = "Старый перевал".to_owned();
    project.locations[0].anchors[0].name = String::new();
    project.locations[0].anchors[1].name = "Северные ворота".to_owned();
    project.locations[0].anchors[2].name = "   	 ".to_owned();
    project.locations[1].title = String::new();
    project.locations[1].anchors[0].name = "Тайная тропа".to_owned();
    project.locations[1].anchors[1].name = "  ".to_owned();
    project.paths[0].name = "Соляной тракт".to_owned();
    project.paths[1].name = String::new();
    project.groups[0].name = "Северный путь".to_owned();
    project.groups[1].name = String::new();

    let location = |id: &str| NoteAttachment::Location {
        location_id: LocationId::from(id),
        u: 0.0,
        v: 0.0,
    };
    let anchor = |id: &str| NoteAttachment::Anchor {
        anchor_id: AnchorId::from(id),
        offset_x: 0.0,
        offset_y: 0.0,
    };

    assert_eq!(
        note_attachment_label(&project, &location("loc-a")),
        "Старый перевал"
    );
    assert_eq!(
        note_attachment_label(&project, &location("loc-blank")),
        "Без названия"
    );
    assert_eq!(
        note_attachment_label(&project, &location("loc-missing")),
        "Локация"
    );

    assert_eq!(
        note_attachment_label(&project, &anchor("pin-named")),
        "Старый перевал · Северные ворота"
    );
    assert_eq!(
        note_attachment_label(&project, &anchor("pin-blank")),
        "Старый перевал · Точка 1",
        "пустое имя якоря даёт 1-based индекс якоря в локации"
    );
    assert_eq!(
        note_attachment_label(&project, &anchor("pin-whitespace")),
        "Старый перевал · Точка 3",
        "пробельное имя считается пустым и нумеруется по индексу"
    );
    assert_eq!(
        note_attachment_label(&project, &anchor("pin-in-blank")),
        "Без названия · Тайная тропа"
    );
    assert_eq!(
        note_attachment_label(&project, &anchor("pin-blank-in-blank")),
        "Без названия · Точка 2"
    );
    assert_eq!(
        note_attachment_label(&project, &anchor("pin-missing")),
        "Точка"
    );

    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Path {
                path_id: PathId::from("way-named"),
            },
        ),
        "Путь · Соляной тракт"
    );
    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Path {
                path_id: PathId::from("way-blank"),
            },
        ),
        "Путь · Без названия"
    );
    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Path {
                path_id: PathId::from("way-missing"),
            },
        ),
        "Путь"
    );

    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Group {
                group_id: GroupId::from("grp-named"),
            },
        ),
        "Группа · Северный путь"
    );
    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Group {
                group_id: GroupId::from("grp-blank"),
            },
        ),
        "Группа · Без названия"
    );
    assert_eq!(
        note_attachment_label(
            &project,
            &NoteAttachment::Group {
                group_id: GroupId::from("grp-missing"),
            },
        ),
        "Группа"
    );
}

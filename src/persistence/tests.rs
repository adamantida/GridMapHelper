//! Модульные тесты Task 5 для `.gridmap` v1: serde DTO, валидация, mapping и ошибки.

use std::io::Cursor;

use chrono::DateTime;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::json;

use crate::assets::{AssetStatus, DecodeError, encode_data_url};
use crate::model::*;
use crate::persistence::*;

fn png_data_url() -> String {
    let image = RgbaImage::from_pixel(2, 2, Rgba([200, 40, 40, 255]));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    encode_data_url("image/png", cursor.get_ref())
}

fn group(id: &str, name: &str, color: GroupColor) -> Group {
    Group {
        id: GroupId::from(id),
        name: name.to_owned(),
        color,
        parent_id: None,
        hidden: false,
        locked: false,
    }
}

fn anchor(id: &str, u: f32, v: f32) -> AnchorDto {
    AnchorDto {
        id: AnchorId::from(id),
        name: format!("Точка {id}"),
        u,
        v,
        size: None,
    }
}

fn node(id: &str, src: String, anchors: Vec<AnchorDto>) -> NodeDto {
    NodeDto {
        id: LocationId::from(id),
        title: "Локация".to_owned(),
        description: String::new(),
        src,
        x: 0.0,
        y: 0.0,
        w: 100.0,
        aspect: 1.0,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
        anchors,
    }
}

fn road(id: &str, from: &str, to: &str) -> RoadDto {
    RoadDto {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: "Путь".to_owned(),
        duration: "1 час".to_owned(),
        travel_hours: Some(1.0),
        kind: PathKind::Road,
        shape: PathShape::Curved,
        routing: PathRouting::Over,
        bidirectional: false,
        bend: 0.0,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden: false,
        locked: false,
    }
}

fn free_note(id: &str) -> NoteDto {
    NoteDto {
        id: NoteId::from(id),
        x: 0.0,
        y: 0.0,
        width: None,
        height: None,
        tone: NoteTone::Parchment,
        title: "Заметка".to_owned(),
        text: String::new(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attached_to: None,
        attach_u: 0.0,
        attach_v: 0.0,
        offset_x: 0.0,
        offset_y: 0.0,
        hidden: false,
        locked: false,
    }
}

fn valid_file() -> ProjectFile {
    ProjectFile {
        format: FORMAT_ID.to_owned(),
        version: FORMAT_VERSION_V1,
        saved_at: "2026-12-20T00:00:00Z".to_owned(),
        project: ProjectDto {
            title: "Земли Семи Ветров".to_owned(),
            groups: vec![group("grp-north", "Северный путь", GroupColor::Gold)],
            nodes: vec![
                NodeDto {
                    id: LocationId::from("loc-pass"),
                    title: "Старый перевал".to_owned(),
                    description: "Горный тракт.".to_owned(),
                    src: png_data_url(),
                    x: -600.0,
                    y: -250.0,
                    w: 372.0,
                    aspect: 1.4,
                    z_index: 0,
                    group_id: Some(GroupId::from("grp-north")),
                    hidden: false,
                    locked: false,
                    anchors: vec![anchor("pin-a", 0.84, 0.3), anchor("pin-b", 0.64, 0.8)],
                },
                NodeDto {
                    id: LocationId::from("loc-harbor"),
                    title: "Северная гавань".to_owned(),
                    description: "Вольный порт.".to_owned(),
                    src: png_data_url(),
                    x: 120.0,
                    y: -300.0,
                    w: 318.0,
                    aspect: 0.8,
                    z_index: 0,
                    group_id: None,
                    hidden: false,
                    locked: false,
                    anchors: vec![anchor("pin-c", 0.35, 0.4)],
                },
            ],
            roads: vec![RoadDto {
                id: PathId::from("way-salt"),
                from: AnchorId::from("pin-a"),
                to: AnchorId::from("pin-c"),
                name: "Соляной тракт".to_owned(),
                duration: "3 дня".to_owned(),
                travel_hours: None,
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: -0.2,
                waypoints: vec![PathWaypoint {
                    along: 0.25,
                    across: 0.125,
                }],
                description: "Караванная дорога.".to_owned(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            }],
            notes: vec![NoteDto {
                id: NoteId::from("note-rumor"),
                x: -604.0,
                y: 96.0,
                width: None,
                height: None,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "На перевале снова видели огни.".to_owned(),
                z_index: 0,
                group_id: Some(GroupId::from("grp-north")),
                attached_to: Some("loc-pass".to_owned()),
                attach_u: 0.25,
                attach_v: -1.5,
                offset_x: 0.0,
                offset_y: 0.0,
                hidden: false,
                locked: false,
            }],
        },
        viewport: Some(Viewport {
            x: 644.97,
            y: 290.48,
            zoom: 0.8159,
        }),
    }
}

fn expect_error(file: &ProjectFile) -> LoadError {
    validate_project_file(file).expect_err("mutated DTO must fail validation")
}

#[test]
fn task5_limits_match_the_contract() {
    assert_eq!(MAX_IMAGE_BYTES, 40 * 1024 * 1024);
    assert_eq!(MAX_LOCATIONS, 500);
    assert_eq!(MAX_ANCHORS_PER_LOCATION, 64);
    assert_eq!(MAX_PATHS, 2000);
    assert_eq!(MAX_NOTES, 1000);
    assert_eq!(MAX_GROUPS, 256);
    assert_eq!(MAX_ID_CHARS, 128);
    assert_eq!(MAX_TITLE_CHARS, 200);
    assert_eq!(MAX_TEXT_CHARS, 20_000);
}

#[test]
fn legacy_json_without_new_fields_uses_defaults_and_resolves_duration() {
    let legacy = json!({
        "format": FORMAT_ID,
        "version": FORMAT_VERSION_V1,
        "savedAt": "2026-12-20T00:00:00Z",
        "project": {
            "title": "Старый атлас",
            "nodes": [{
                "id": "loc-pass",
                "title": "Старый перевал",
                "description": "Горный тракт.",
                "src": png_data_url(),
                "x": -600.0,
                "y": -250.0,
                "w": 372.0,
                "aspect": 1.4074,
                "anchors": [
                    { "id": "pin-a", "name": "Ворота", "u": 0.84, "v": 0.3 },
                    { "id": "pin-b", "name": "Смотровая", "u": 0.64, "v": 0.8 }
                ]
            }],
            "roads": [{
                "id": "way-old",
                "from": "pin-a",
                "to": "pin-b",
                "name": "Старая тропа",
                "duration": "3 дня",
                "kind": "trail",
                "bend": 0.25,
                "description": "Описание."
            }],
            "notes": [{
                "id": "note-old",
                "x": 10.0,
                "y": 20.0,
                "tone": "ink",
                "title": "Заметка",
                "text": "Текст."
            }]
        }
    });
    let file: ProjectFile = serde_json::from_value(legacy).expect("legacy JSON must deserialize");
    assert_eq!(file.format, FORMAT_ID);
    assert_eq!(file.version, FORMAT_VERSION_V1);
    assert_eq!(file.saved_at, "2026-12-20T00:00:00Z");
    assert_eq!(file.viewport, None);

    let project = &file.project;
    assert!(project.groups.is_empty());
    let node = &project.nodes[0];
    assert_eq!(node.z_index, 0);
    assert_eq!(node.group_id, None);
    assert_eq!(node.anchors.len(), 2);
    assert!(!node.hidden, "legacy NodeDto must default hidden=false");
    assert!(!node.locked, "legacy NodeDto must default locked=false");

    let road = &project.roads[0];
    assert_eq!(road.travel_hours, None);
    assert_eq!(road.kind, PathKind::Trail);
    assert_eq!(road.shape, PathShape::Curved);
    assert_eq!(road.routing, PathRouting::Over);
    assert_eq!(road.bend, 0.25);
    assert!(road.waypoints.is_empty());
    assert_eq!(road.z_index, 5);
    assert_eq!(road.resolved_travel_hours(), 72.0);
    assert!(!road.hidden, "legacy RoadDto must default hidden=false");
    assert!(!road.locked, "legacy RoadDto must default locked=false");

    let note = &project.notes[0];
    assert_eq!(note.z_index, 0);
    assert_eq!(note.group_id, None);
    assert_eq!(note.attached_to, None);
    assert_eq!(note.attach_u, 0.0);
    assert_eq!(note.attach_v, 0.0);
    assert_eq!(note.offset_x, 0.0);
    assert_eq!(note.offset_y, 0.0);
    assert_eq!(note.width, None);
    assert_eq!(note.height, None);
    assert!(!note.hidden, "legacy NoteDto must default hidden=false");
    assert!(!note.locked, "legacy NoteDto must default locked=false");

    validate_project_file(&file).expect("legacy DTO must validate");
    let loaded = file.to_domain().expect("legacy DTO must convert to domain");
    assert_eq!(loaded.format, FileFormat::V1Json);
    assert_eq!(loaded.viewport, None);
    assert!(loaded.project.groups.is_empty());
    assert_eq!(loaded.project.paths[0].travel_hours, 72.0);
    assert_eq!(loaded.project.paths[0].kind, PathKind::Trail);
    assert_eq!(loaded.project.paths[0].z_index, 5);
    assert_eq!(loaded.project.notes[0].attachment, None);
    assert_eq!(loaded.project.notes[0].z_index, 0);
    assert_eq!(loaded.project.notes[0].width, NOTE_DEFAULT_WIDTH);
    assert_eq!(loaded.project.notes[0].height, None);
    assert_eq!(loaded.saved_at, "2026-12-20T00:00:00Z");
    assert!(!loaded.project.locations[0].hidden);
    assert!(!loaded.project.locations[0].locked);
    assert!(!loaded.project.paths[0].hidden);
    assert!(!loaded.project.paths[0].locked);
    assert!(!loaded.project.notes[0].hidden);
    assert!(!loaded.project.notes[0].locked);

    let value = serde_json::to_value(&file).expect("legacy DTO must serialize");
    assert!(value["project"]["nodes"][0].get("hidden").is_none());
    assert!(value["project"]["nodes"][0].get("locked").is_none());
    assert!(value["project"]["roads"][0].get("hidden").is_none());
    assert!(value["project"]["roads"][0].get("locked").is_none());
    assert!(value["project"]["notes"][0].get("hidden").is_none());
    assert!(value["project"]["notes"][0].get("locked").is_none());
}

// ---------------------------------------------------------------------------
// QA: размеры заметки (width/height) в DTO, JSON и валидации
// ---------------------------------------------------------------------------

#[test]
fn qa_note_width_height_serde_defaults_roundtrip_and_validation_bounds() {
    // Старый JSON без width/height валиден и получает дефолты.
    let legacy_note = json!({
        "id": "note-legacy",
        "x": 12.0,
        "y": 34.0,
        "tone": "parchment",
        "title": "Старая заметка",
        "text": "Текст."
    });
    let note_dto: NoteDto = serde_json::from_value(legacy_note.clone())
        .expect("legacy note without width/height must deserialize");
    assert_eq!(note_dto.width, None);
    assert_eq!(note_dto.height, None);
    assert_eq!(note_dto.x, 12.0);

    let mut file = valid_file();
    file.project.notes[0].width = None;
    file.project.notes[0].height = None;
    validate_project_file(&file).expect("legacy note without size must validate");
    let loaded = file.to_domain().expect("legacy note must convert");
    let legacy_domain = &loaded.project.notes[0];
    assert_eq!(legacy_domain.width, NOTE_DEFAULT_WIDTH);
    assert_eq!(legacy_domain.height, None);

    // Ресайзнутая заметка сохраняет width/height в DTO и JSON roundtrip.
    let mut file = valid_file();
    file.project.notes[0].width = Some(360.0);
    file.project.notes[0].height = Some(240.0);
    validate_project_file(&file).expect("resized note must validate");
    let loaded = file.to_domain().expect("resized note must convert");
    assert_eq!(loaded.project.notes[0].width, 360.0);
    assert_eq!(loaded.project.notes[0].height, Some(240.0));

    let value = serde_json::to_value(&file).expect("DTO must serialize");
    let saved_note = &value["project"]["notes"][0];
    assert_eq!(saved_note["width"], json!(360.0));
    assert_eq!(saved_note["height"], json!(240.0));
    let restored: ProjectFile = serde_json::from_value(value).expect("JSON must roundtrip");
    let restored_loaded = restored.to_domain().expect("restored DTO must convert");
    assert_eq!(restored_loaded.project.notes[0].width, 360.0);
    assert_eq!(restored_loaded.project.notes[0].height, Some(240.0));

    // from_domain: дефолтная ширина и None не пишутся; не-дефолтная ширина пишется.
    let roundtrip = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain must succeed");
    let roundtrip_note = &roundtrip.project.notes[0];
    assert_eq!(roundtrip_note.width, Some(360.0));
    assert_eq!(roundtrip_note.height, Some(240.0));

    let mut default_project = loaded.project.clone();
    default_project.notes[0].width = NOTE_DEFAULT_WIDTH;
    default_project.notes[0].height = None;
    let default_dto = ProjectFile::from_domain(&default_project, &loaded.assets, None)
        .expect("from_domain default note");
    assert_eq!(default_dto.project.notes[0].width, None);
    assert_eq!(default_dto.project.notes[0].height, None);
    let default_value = serde_json::to_value(&default_dto).expect("default DTO must serialize");
    let default_note_json = &default_value["project"]["notes"][0];
    assert!(
        default_note_json.get("width").is_none(),
        "default width must be omitted from JSON: {default_note_json}"
    );
    assert!(
        default_note_json.get("height").is_none(),
        "auto height must be omitted from JSON: {default_note_json}"
    );

    // Явная высота без изменения ширины: width опущен, height записан.
    let mut tall_project = default_project.clone();
    tall_project.notes[0].height = Some(320.0);
    let tall_dto = ProjectFile::from_domain(&tall_project, &loaded.assets, None)
        .expect("from_domain tall note");
    assert_eq!(tall_dto.project.notes[0].width, None);
    assert_eq!(tall_dto.project.notes[0].height, Some(320.0));
    let tall_value = serde_json::to_value(&tall_dto).expect("tall DTO must serialize");
    let tall_note_json = &tall_value["project"]["notes"][0];
    assert!(tall_note_json.get("width").is_none());
    assert_eq!(tall_note_json["height"], json!(320.0));

    // Границы включительно допустимы.
    for (width, height) in [
        (Some(MIN_NOTE_WIDTH), Some(MIN_NOTE_HEIGHT)),
        (Some(MAX_NOTE_WIDTH), Some(MAX_NOTE_HEIGHT)),
        (Some(NOTE_DEFAULT_WIDTH), Some(MIN_NOTE_HEIGHT)),
        (None, Some(MAX_NOTE_HEIGHT)),
    ] {
        let mut file = valid_file();
        file.project.notes[0].width = width;
        file.project.notes[0].height = height;
        validate_project_file(&file)
            .unwrap_or_else(|error| panic!("width={width:?}, height={height:?}: {error:?}"));
    }

    // Выход за диапазон отклоняется с именем поля.
    for (width, height, field) in [
        (Some(MIN_NOTE_WIDTH - 0.01), None, "notes.width"),
        (Some(MAX_NOTE_WIDTH + 0.01), None, "notes.width"),
        (Some(0.0), None, "notes.width"),
        (None, Some(MIN_NOTE_HEIGHT - 0.01), "notes.height"),
        (None, Some(MAX_NOTE_HEIGHT + 0.01), "notes.height"),
        (None, Some(0.0), "notes.height"),
    ] {
        let mut file = valid_file();
        file.project.notes[0].width = width;
        file.project.notes[0].height = height;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field: f, .. } if f.as_str() == field),
            "width={width:?}, height={height:?}: {error:?}"
        );
    }

    // NaN/бесконечности отклоняются как InvalidNumber.
    for (width, height, field) in [
        (Some(f32::NAN), None, "notes.width"),
        (Some(f32::INFINITY), None, "notes.width"),
        (Some(f32::NEG_INFINITY), None, "notes.width"),
        (None, Some(f32::NAN), "notes.height"),
        (None, Some(f32::INFINITY), "notes.height"),
        (None, Some(f32::NEG_INFINITY), "notes.height"),
    ] {
        let mut file = valid_file();
        file.project.notes[0].width = width;
        file.project.notes[0].height = height;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidNumber { field: f, .. } if f.as_str() == field),
            "width={width:?}, height={height:?}: {error:?}"
        );
    }
}

#[test]
fn resolved_travel_hours_prefers_parseable_duration_then_explicit_value() {
    let mut road = road("way-test", "pin-a", "pin-b");
    assert_eq!(road.travel_hours, Some(1.0));
    assert_eq!(road.resolved_travel_hours(), 1.0);

    road.travel_hours = None;
    road.duration = "3 дня".to_owned();
    assert_eq!(road.resolved_travel_hours(), 72.0);
    road.duration = "1 ночь".to_owned();
    assert_eq!(road.resolved_travel_hours(), 8.0);
    road.duration = "4 часа".to_owned();
    assert_eq!(road.resolved_travel_hours(), 4.0);
    road.duration = "1,5 дня".to_owned();
    assert_eq!(road.resolved_travel_hours(), 36.0);
    road.duration = "неизвестно".to_owned();
    assert_eq!(road.resolved_travel_hours(), DEFAULT_TRAVEL_HOURS);
    road.duration = "0 дней".to_owned();
    assert_eq!(road.resolved_travel_hours(), DEFAULT_TRAVEL_HOURS);

    road.duration = "3 дня".to_owned();
    road.travel_hours = Some(12.5);
    assert_eq!(
        road.resolved_travel_hours(),
        72.0,
        "подпись на стрелке синхронизирует часы для расчёта"
    );
    road.duration = "неизвестно".to_owned();
    assert_eq!(
        road.resolved_travel_hours(),
        12.5,
        "нераспознанная legacy-подпись оставляет резервный travelHours"
    );
}

#[test]
fn bidirectional_defaults_false_for_legacy_files_and_roundtrips_true() {
    let mut dto = road("way-bidi", "pin-a", "pin-b");
    assert!(!dto.bidirectional);
    dto.duration = "1 час".to_owned();
    dto.bidirectional = true;
    let value = serde_json::to_value(&dto).expect("serialize road");
    assert_eq!(value["bidirectional"], json!(true));
    let mut legacy = value.clone();
    legacy
        .as_object_mut()
        .expect("object")
        .remove("bidirectional");
    let from_legacy: RoadDto = serde_json::from_value(legacy).expect("legacy road");
    assert!(!from_legacy.bidirectional);
    let roundtrip: RoadDto = serde_json::from_value(value).expect("roundtrip road");
    assert!(roundtrip.bidirectional);
    assert_eq!(roundtrip.resolved_travel_hours(), 1.0);
}

#[test]
fn dto_serializes_in_layout_camel_case_and_roundtrips() {
    let file = valid_file();
    let value = serde_json::to_value(&file).expect("ProjectFile must serialize");

    assert_eq!(value["format"], json!(FORMAT_ID));
    assert_eq!(value["version"], json!(FORMAT_VERSION_V1));
    assert_eq!(value["savedAt"], json!("2026-12-20T00:00:00Z"));
    assert!(value.get("saved_at").is_none());
    assert!(value["viewport"].get("x").is_some());
    assert!(value["viewport"].get("y").is_some());
    assert!(value["viewport"].get("zoom").is_some());

    let project = &value["project"];
    assert_eq!(project["title"], json!("Земли Семи Ветров"));
    assert_eq!(project["groups"][0]["color"], json!("gold"));
    let node = &project["nodes"][0];
    assert_eq!(node["id"], json!("loc-pass"));
    assert_eq!(node["src"], json!(file.project.nodes[0].src.as_str()));
    assert_eq!(node["w"], json!(372.0));
    // serde_json serializes f32 via f64, so non-binary-exact values need f32 literals.
    assert_eq!(node["aspect"], json!(1.4_f32));
    assert_eq!(node["zIndex"], json!(0));
    assert_eq!(node["groupId"], json!("grp-north"));
    assert!(
        node.get("hidden").is_none(),
        "default hidden must be omitted: {node}"
    );
    assert!(
        node.get("locked").is_none(),
        "default locked must be omitted: {node}"
    );
    assert_eq!(node["anchors"][0]["u"], json!(0.84_f32));
    assert_eq!(node["anchors"][0]["v"], json!(0.3_f32));
    assert!(
        node["anchors"][0].get("size").is_none(),
        "default anchor size must be omitted: {node}"
    );
    assert!(node.get("z_index").is_none());
    assert!(node.get("group_id").is_none());

    let road = &project["roads"][0];
    assert_eq!(road["id"], json!("way-salt"));
    assert_eq!(road["travelHours"], serde_json::Value::Null);
    assert_eq!(road["kind"], json!("road"));
    assert_eq!(road["shape"], json!("curved"));
    assert_eq!(road["routing"], json!("over"));
    assert_eq!(road["waypoints"], json!([{"along": 0.25, "across": 0.125}]));
    assert_eq!(road["zIndex"], json!(5));
    assert!(road.get("travel_hours").is_none());
    assert!(road.get("z_index").is_none());
    assert!(
        road.get("hidden").is_none(),
        "default hidden must be omitted: {road}"
    );
    assert!(
        road.get("locked").is_none(),
        "default locked must be omitted: {road}"
    );

    let note = &project["notes"][0];
    assert_eq!(note["tone"], json!("parchment"));
    assert_eq!(note["zIndex"], json!(0));
    assert_eq!(note["groupId"], json!("grp-north"));
    assert_eq!(note["attachedTo"], json!("loc-pass"));
    assert_eq!(note["attachU"], json!(0.25));
    assert_eq!(note["attachV"], json!(-1.5));
    assert!(
        note.get("offsetX").is_none(),
        "Location attachment must not write offsetX: {note}"
    );
    assert!(
        note.get("offsetY").is_none(),
        "Location attachment must not write offsetY: {note}"
    );
    assert!(note.get("attached_to").is_none());
    assert!(note.get("attach_u").is_none());
    assert!(note.get("attach_v").is_none());
    assert!(note.get("attachment").is_none());
    assert!(
        note.get("hidden").is_none(),
        "default hidden must be omitted: {note}"
    );
    assert!(
        note.get("locked").is_none(),
        "default locked must be omitted: {note}"
    );
    let group_json = &project["groups"][0];
    assert_eq!(group_json["color"], json!("gold"));
    assert!(
        group_json.get("parentId").is_none(),
        "default parentId must be omitted: {group_json}"
    );
    assert!(
        group_json.get("parent_id").is_none(),
        "Rust field name parent_id must not leak"
    );
    assert!(
        group_json.get("hidden").is_none(),
        "default hidden must be omitted: {group_json}"
    );
    assert!(
        group_json.get("locked").is_none(),
        "default locked must be omitted: {group_json}"
    );

    let decoded: ProjectFile =
        serde_json::from_value(value).expect("serialized ProjectFile must deserialize");
    assert_eq!(decoded, file);
}

#[test]
fn invalid_enum_values_fail_at_json_parse() {
    let original = valid_file();
    let mut value = serde_json::to_value(&original).expect("valid file must serialize");

    value["project"]["roads"][0]["shape"] = json!("zigzag");
    assert!(serde_json::from_value::<ProjectFile>(value.clone()).is_err());

    value["project"]["roads"][0]["shape"] = json!("curved");
    value["project"]["roads"][0]["routing"] = json!("through");
    assert!(serde_json::from_value::<ProjectFile>(value.clone()).is_err());

    value["project"]["roads"][0]["routing"] = json!("over");
    value["project"]["roads"][0]["kind"] = json!("magic");
    assert!(serde_json::from_value::<ProjectFile>(value.clone()).is_err());

    value["project"]["roads"][0]["kind"] = json!("road");
    value["project"]["notes"][0]["tone"] = json!("gold");
    assert!(serde_json::from_value::<ProjectFile>(value.clone()).is_err());

    value["project"]["notes"][0]["tone"] = json!("parchment");
    value["project"]["groups"][0]["color"] = json!("black");
    assert!(serde_json::from_value::<ProjectFile>(value.clone()).is_err());

    value["project"]["groups"][0]["color"] = json!("gold");
    let restored: ProjectFile =
        serde_json::from_value(value).expect("restored JSON must parse again");
    assert_eq!(restored, original);
}

#[test]
fn valid_file_passes_and_maps_to_domain_with_deduplicated_assets() {
    let file = valid_file();
    validate_project_file(&file).expect("valid DTO must pass full validation");
    let loaded = file.to_domain().expect("valid DTO must convert to domain");

    assert_eq!(loaded.saved_at, file.saved_at);
    assert_eq!(loaded.viewport, file.viewport);
    assert_eq!(loaded.project.title, "Земли Семи Ветров");
    assert_eq!(loaded.project.groups.len(), 1);
    assert_eq!(loaded.project.groups[0].id, GroupId::from("grp-north"));
    assert_eq!(loaded.project.groups[0].color, GroupColor::Gold);

    assert_eq!(loaded.project.locations.len(), 2);
    let pass = &loaded.project.locations[0];
    assert_eq!(pass.id, LocationId::from("loc-pass"));
    assert_eq!(pass.title, "Старый перевал");
    assert_eq!(pass.description, "Горный тракт.");
    assert_eq!(pass.x, -600.0);
    assert_eq!(pass.y, -250.0);
    assert_eq!(pass.width, 372.0);
    assert_eq!(pass.aspect, 1.4);
    assert_eq!(pass.z_index, 0);
    assert_eq!(pass.group_id, Some(GroupId::from("grp-north")));
    assert_eq!(pass.anchors.len(), 2);
    assert_eq!(pass.anchors[0].id, AnchorId::from("pin-a"));
    assert_eq!(pass.anchors[0].name, "Точка pin-a");
    assert_eq!(pass.anchors[0].u, 0.84);
    assert_eq!(pass.anchors[0].v, 0.3);
    assert_eq!(pass.anchors[1].id, AnchorId::from("pin-b"));

    let harbor = &loaded.project.locations[1];
    assert_eq!(harbor.id, LocationId::from("loc-harbor"));
    assert_eq!(harbor.z_index, 0);
    assert_eq!(harbor.group_id, None);
    assert_eq!(
        pass.image, harbor.image,
        "identical image bytes must share one AssetId"
    );
    assert_eq!(
        loaded.assets.len(),
        1,
        "two nodes with identical images must deduplicate into one asset"
    );
    let asset = loaded
        .assets
        .get(&pass.image)
        .expect("location asset must exist");
    assert_eq!(asset.original_data_url, file.project.nodes[0].src);
    assert_eq!(asset.avif_data_url, None);
    assert_eq!(asset.status, AssetStatus::Pending);
    assert_eq!((asset.width, asset.height), (2, 2));
    assert!(asset.thumbnail.is_none());

    assert_eq!(loaded.project.paths.len(), 1);
    let path = &loaded.project.paths[0];
    assert_eq!(path.id, PathId::from("way-salt"));
    assert_eq!(path.from, AnchorId::from("pin-a"));
    assert_eq!(path.to, AnchorId::from("pin-c"));
    assert_eq!(path.name, "Соляной тракт");
    assert_eq!(path.duration, "3 дня");
    assert_eq!(
        path.travel_hours, 72.0,
        "missing travelHours must resolve from duration"
    );
    assert_eq!(path.kind, PathKind::Road);
    assert_eq!(path.shape, PathShape::Curved);
    assert_eq!(path.routing, PathRouting::Over);
    assert_eq!(path.bend, -0.2);
    assert_eq!(
        path.waypoints,
        vec![PathWaypoint {
            along: 0.25,
            across: 0.125
        }]
    );
    assert_eq!(path.description, "Караванная дорога.");
    assert_eq!(path.z_index, DEFAULT_PATH_Z);

    assert_eq!(loaded.project.notes.len(), 1);
    let note = &loaded.project.notes[0];
    assert_eq!(note.id, NoteId::from("note-rumor"));
    assert_eq!(note.x, -604.0);
    assert_eq!(note.y, 96.0);
    assert_eq!(note.tone, NoteTone::Parchment);
    assert_eq!(note.title, "Слух из таверны");
    assert_eq!(note.text, "На перевале снова видели огни.");
    assert_eq!(note.z_index, 0);
    assert_eq!(note.group_id, Some(GroupId::from("grp-north")));
    assert_eq!(
        note.attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: 0.25,
            v: -1.5,
        })
    );
}

#[test]
fn validation_rejects_format_version_and_saved_at() {
    let mut file = valid_file();
    file.format = "other/project".to_owned();
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnsupportedFormat { found, expected } if found == "other/project" && *expected == FORMAT_ID),
        "{error:?}"
    );
    assert!(error.to_string().contains("формат"));

    let mut file = valid_file();
    file.version = 2;
    let error = expect_error(&file);
    assert!(
        matches!(
            &error,
            LoadError::UnsupportedVersion {
                found: 2,
                supported: 1
            }
        ),
        "{error:?}"
    );
    assert!(error.to_string().contains("версия") || error.to_string().contains("версии"));

    for saved_at in ["", "   ", "2026-12-20", "вчера", "2026-13-40T00:00:00Z"] {
        let mut file = valid_file();
        file.saved_at = saved_at.to_owned();
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidSavedAt(value) if value == saved_at),
            "savedAt {saved_at:?}: {error:?}"
        );
    }

    let mut file = valid_file();
    file.saved_at = "2026-12-20T05:30:00+05:00".to_owned();
    validate_project_file(&file).expect("RFC3339 with a timezone offset must be accepted");
}

#[test]
fn validation_rejects_duplicate_and_invalid_ids() {
    let mut file = valid_file();
    file.project.nodes[1].id = LocationId::from("loc-pass");
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "nodes" && id == "loc-pass"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project
        .groups
        .push(group("grp-north", "Дубль", GroupColor::Mint));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "groups" && id == "grp-north"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.nodes[1].anchors[0].id = AnchorId::from("pin-a");
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "anchors" && id == "pin-a"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.roads.push(road("way-salt", "pin-b", "pin-c"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "roads" && id == "way-salt"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.notes[0].id = NoteId::from("loc-pass");
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "notes" && id == "loc-pass"),
        "IDs must be globally unique across entities: {error:?}"
    );

    for bad_id in ["", "   "] {
        let mut file = valid_file();
        file.project.nodes[0].id = LocationId::from(bad_id);
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidId { entity, .. } if *entity == "nodes"),
            "id {bad_id:?}: {error:?}"
        );
    }

    let too_long = "i".repeat(MAX_ID_CHARS + 1);
    let mut file = valid_file();
    file.project.nodes[1].id = LocationId::from(too_long);
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidId { entity, .. } if *entity == "nodes"),
        "{error:?}"
    );
    assert!(error.to_string().contains("129"));

    let exact = "i".repeat(MAX_ID_CHARS);
    let mut file = valid_file();
    file.project.nodes[0].id = LocationId::from(exact.clone());
    file.project.notes[0].attached_to = Some(exact);
    validate_project_file(&file).expect("an ID of exactly MAX_ID_CHARS must be accepted");
}

#[test]
fn validation_rejects_unknown_references() {
    let mut file = valid_file();
    file.project.roads[0].from = AnchorId::from("pin-missing");
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "roads.from" && id == "pin-missing"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.roads[0].to = AnchorId::from("pin-missing");
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "roads.to" && id == "pin-missing"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.nodes[0].group_id = Some(GroupId::from("grp-missing"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "nodes.groupId" && id == "grp-missing"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.notes[0].group_id = Some(GroupId::from("grp-missing"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.groupId" && id == "grp-missing"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.notes[0].attached_to = Some("loc-missing".to_owned());
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "loc-missing"),
        "{error:?}"
    );
}

#[test]
fn parallel_and_reversed_paths_between_the_same_anchor_pair_are_accepted() {
    // Параллельные пути одной пары якорей (то же направление).
    let mut file = valid_file();
    file.project
        .roads
        .push(road("way-parallel", "pin-a", "pin-c"));
    validate_project_file(&file).expect("parallel paths between the same pair must be accepted");
    let loaded = file.to_domain().expect("parallel paths must map to domain");
    assert_eq!(loaded.project.paths.len(), 2);
    assert_eq!(loaded.project.paths[1].id, PathId::from("way-parallel"));
    assert_eq!(loaded.project.paths[1].from, AnchorId::from("pin-a"));
    assert_eq!(loaded.project.paths[1].to, AnchorId::from("pin-c"));

    let mut third = road("way-parallel-fast", "pin-a", "pin-c");
    third.travel_hours = Some(0.5);
    third.duration = "30 мин".to_owned();
    file.project.roads.push(third);
    validate_project_file(&file).expect("three parallel paths must be accepted");
    let loaded = file
        .to_domain()
        .expect("three parallel paths must map to domain");
    assert_eq!(loaded.project.paths.len(), 3);
    assert_eq!(loaded.project.paths[2].travel_hours, 0.5);

    // Обратные пути той же пары.
    let mut file = valid_file();
    file.project
        .roads
        .push(road("way-reversed", "pin-c", "pin-a"));
    validate_project_file(&file).expect("reversed path between the same pair must be accepted");
    let loaded = file.to_domain().expect("reversed path must map to domain");
    assert_eq!(loaded.project.paths.len(), 2);
    assert_eq!(loaded.project.paths[1].from, AnchorId::from("pin-c"));
    assert_eq!(loaded.project.paths[1].to, AnchorId::from("pin-a"));

    // Другая пара якорей по-прежнему допустима.
    let mut file = valid_file();
    file.project.roads.push(road("way-extra", "pin-b", "pin-c"));
    validate_project_file(&file).expect("a different anchor pair must be allowed");

    // Дубликат ID пути всё ещё отклоняется: уникальность ID не ослаблена.
    let mut file = valid_file();
    file.project.roads.push(road("way-salt", "pin-b", "pin-c"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "roads" && id == "way-salt"),
        "{error:?}"
    );
}

#[test]
fn validation_enforces_anchor_and_attachment_bounds() {
    let mut file = valid_file();
    file.project.nodes[0].anchors[0].u = 0.0;
    file.project.nodes[0].anchors[0].v = 1.0;
    file.project.notes[0].attach_u = MIN_ATTACH;
    file.project.notes[0].attach_v = MAX_ATTACH;
    validate_project_file(&file).expect("inclusive bounds must be accepted");

    for (u, v, expected_field) in [
        (-0.0001, 0.5, "anchors.u"),
        (1.0001, 0.5, "anchors.u"),
        (0.5, -0.0001, "anchors.v"),
        (0.5, 1.0001, "anchors.v"),
    ] {
        let mut file = valid_file();
        file.project.nodes[0].anchors[0].u = u;
        file.project.nodes[0].anchors[0].v = v;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == expected_field),
            "anchor ({u}, {v}): {error:?}"
        );
    }

    for (attach_u, attach_v, expected_field) in [
        (MIN_ATTACH - 0.01, 0.0, "notes.attachU"),
        (MAX_ATTACH + 0.01, 0.0, "notes.attachU"),
        (0.0, MIN_ATTACH - 0.01, "notes.attachV"),
        (0.0, MAX_ATTACH + 0.01, "notes.attachV"),
    ] {
        let mut file = valid_file();
        file.project.notes[0].attach_u = attach_u;
        file.project.notes[0].attach_v = attach_v;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == expected_field),
            "attachment ({attach_u}, {attach_v}): {error:?}"
        );
    }

    let mut file = valid_file();
    file.project.notes[0].attached_to = None;
    file.project.notes[0].attach_u = MAX_ATTACH + 1.0;
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == "notes.attachU"),
        "attachU/V must be checked even for an unattached note: {error:?}"
    );
}

#[test]
fn validation_rejects_non_finite_and_non_positive_numbers() {
    for (field, value, not_positive) in [
        ("nodes.x", f32::NAN, false),
        ("nodes.y", f32::INFINITY, false),
        ("nodes.w", 0.0, true),
        ("nodes.w", -1.0, true),
        ("nodes.w", f32::NAN, false),
        ("nodes.aspect", 0.0, true),
        ("nodes.aspect", -0.5, true),
        ("nodes.aspect", f32::NAN, false),
    ] {
        let mut file = valid_file();
        match field {
            "nodes.x" => file.project.nodes[0].x = value,
            "nodes.y" => file.project.nodes[0].y = value,
            "nodes.w" => file.project.nodes[0].w = value,
            "nodes.aspect" => file.project.nodes[0].aspect = value,
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        if not_positive {
            assert!(
                matches!(&error, LoadError::NotPositive { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        } else {
            assert!(
                matches!(&error, LoadError::InvalidNumber { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        }
    }

    for (field, value) in [("notes.x", f32::NAN), ("notes.y", f32::NEG_INFINITY)] {
        let mut file = valid_file();
        match field {
            "notes.x" => file.project.notes[0].x = value,
            "notes.y" => file.project.notes[0].y = value,
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidNumber { field: f, .. } if f.as_str() == field),
            "{field}={value}: {error:?}"
        );
    }

    for (field, value, not_positive) in [
        ("viewport.x", f32::NAN, false),
        ("viewport.y", f32::INFINITY, false),
        ("viewport.zoom", 0.0, true),
        ("viewport.zoom", -1.0, true),
        ("viewport.zoom", f32::NAN, false),
    ] {
        let mut file = valid_file();
        let viewport = file.viewport.as_mut().expect("valid_file has a viewport");
        match field {
            "viewport.x" => viewport.x = value,
            "viewport.y" => viewport.y = value,
            "viewport.zoom" => viewport.zoom = value,
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        if not_positive {
            assert!(
                matches!(&error, LoadError::NotPositive { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        } else {
            assert!(
                matches!(&error, LoadError::InvalidNumber { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        }
    }

    for (field, value, not_positive) in [
        ("roads.bend", f32::NAN, false),
        ("roads.bend", f32::INFINITY, false),
        ("roads.travelHours", 0.0, true),
        ("roads.travelHours", -2.0, true),
        ("roads.travelHours", f32::NAN, false),
        ("roads.travelHours", f32::INFINITY, false),
    ] {
        let mut file = valid_file();
        match field {
            "roads.bend" => file.project.roads[0].bend = value,
            "roads.travelHours" => file.project.roads[0].travel_hours = Some(value),
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        if not_positive {
            assert!(
                matches!(&error, LoadError::NotPositive { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        } else {
            assert!(
                matches!(&error, LoadError::InvalidNumber { field: f, .. } if f.as_str() == field),
                "{field}={value}: {error:?}"
            );
        }
    }

    let mut file = valid_file();
    file.project.roads[0].waypoints[0].along = f32::NAN;
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidNumber { field, .. } if field == "roads.waypoints.along"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.roads[0].waypoints[0].across = f32::INFINITY;
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidNumber { field, .. } if field == "roads.waypoints.across"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.roads[0].travel_hours = None;
    file.project.roads[0].duration = "неизвестно".to_owned();
    validate_project_file(&file)
        .expect("missing travelHours must fall back to DEFAULT_TRAVEL_HOURS");
}

#[test]
fn validation_enforces_waypoint_limits_and_bounds() {
    let mut file = valid_file();
    file.project.roads[0].waypoints = vec![PathWaypoint::default(); MAX_WAYPOINTS];
    file.project.roads[0].waypoints[0] = PathWaypoint {
        along: MIN_WAYPOINT_ALONG,
        across: MIN_WAYPOINT_ACROSS,
    };
    file.project.roads[0].waypoints[1] = PathWaypoint {
        along: MAX_WAYPOINT_ALONG,
        across: MAX_WAYPOINT_ACROSS,
    };
    validate_project_file(&file).expect("exactly MAX_WAYPOINTS within bounds must be accepted");

    let mut file = valid_file();
    file.project.roads[0].waypoints = vec![PathWaypoint::default(); MAX_WAYPOINTS + 1];
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "roads.waypoints" && *found == 9 && *max == 8),
        "{error:?}"
    );

    for (along, across, expected_field) in [
        (MIN_WAYPOINT_ALONG - 0.01, 0.0, "roads.waypoints.along"),
        (MAX_WAYPOINT_ALONG + 0.01, 0.0, "roads.waypoints.along"),
        (0.0, MIN_WAYPOINT_ACROSS - 0.01, "roads.waypoints.across"),
        (0.0, MAX_WAYPOINT_ACROSS + 0.01, "roads.waypoints.across"),
    ] {
        let mut file = valid_file();
        file.project.roads[0].waypoints = vec![PathWaypoint { along, across }];
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == expected_field),
            "waypoint ({along}, {across}): {error:?}"
        );
    }
}

#[test]
fn validation_enforces_text_length_limits() {
    let mut file = valid_file();
    file.project.title = "я".repeat(MAX_TITLE_CHARS);
    file.project.groups[0].name = "я".repeat(MAX_GROUP_NAME_CHARS);
    file.project.nodes[0].title = "я".repeat(MAX_TITLE_CHARS);
    file.project.nodes[0].description = "я".repeat(MAX_TEXT_CHARS);
    file.project.nodes[0].anchors[0].name = "я".repeat(MAX_TITLE_CHARS);
    file.project.roads[0].name = "я".repeat(MAX_TITLE_CHARS);
    file.project.roads[0].duration = "я".repeat(MAX_TITLE_CHARS);
    file.project.roads[0].description = "я".repeat(MAX_TEXT_CHARS);
    file.project.notes[0].title = "я".repeat(MAX_TITLE_CHARS);
    file.project.notes[0].text = "я".repeat(MAX_TEXT_CHARS);
    validate_project_file(&file).expect("exact character limits must be accepted");

    let over_title = "я".repeat(MAX_TITLE_CHARS + 1);
    for field in [
        "project.title",
        "nodes.title",
        "anchors.name",
        "roads.name",
        "roads.duration",
        "notes.title",
    ] {
        let mut file = valid_file();
        match field {
            "project.title" => file.project.title = over_title.clone(),
            "nodes.title" => file.project.nodes[0].title = over_title.clone(),
            "anchors.name" => file.project.nodes[0].anchors[0].name = over_title.clone(),
            "roads.name" => file.project.roads[0].name = over_title.clone(),
            "roads.duration" => file.project.roads[0].duration = over_title.clone(),
            "notes.title" => file.project.notes[0].title = over_title.clone(),
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::TextTooLong { field: f, found, max } if *f == field && *found == MAX_TITLE_CHARS + 1 && *max == MAX_TITLE_CHARS),
            "{field}: {error:?}"
        );
    }

    let over_text = "я".repeat(MAX_TEXT_CHARS + 1);
    for field in ["nodes.description", "roads.description", "notes.text"] {
        let mut file = valid_file();
        match field {
            "nodes.description" => file.project.nodes[0].description = over_text.clone(),
            "roads.description" => file.project.roads[0].description = over_text.clone(),
            "notes.text" => file.project.notes[0].text = over_text.clone(),
            _ => unreachable!(),
        }
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::TextTooLong { field: f, found, max } if *f == field && *found == MAX_TEXT_CHARS + 1 && *max == MAX_TEXT_CHARS),
            "{field}: {error:?}"
        );
    }

    let mut file = valid_file();
    file.project.groups[0].name = "я".repeat(MAX_GROUP_NAME_CHARS + 1);
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TextTooLong { field, found, max } if *field == "groups.name" && *found == MAX_GROUP_NAME_CHARS + 1 && *max == MAX_GROUP_NAME_CHARS),
        "{error:?}"
    );
}

#[test]
fn collection_limits_reject_one_over_maximum() {
    let mut file = valid_file();
    file.project.groups = (0..=MAX_GROUPS)
        .map(|index| group(&format!("grp-{index}"), "Группа", GroupColor::Gold))
        .collect();
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "project.groups" && *found == MAX_GROUPS + 1 && *max == MAX_GROUPS),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.nodes = vec![node("loc-0", png_data_url(), Vec::new()); MAX_LOCATIONS + 1];
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "project.nodes" && *found == MAX_LOCATIONS + 1 && *max == MAX_LOCATIONS),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.roads = vec![road("way-0", "pin-a", "pin-c"); MAX_PATHS + 1];
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "project.roads" && *found == MAX_PATHS + 1 && *max == MAX_PATHS),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.notes = vec![free_note("note-0"); MAX_NOTES + 1];
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "project.notes" && *found == MAX_NOTES + 1 && *max == MAX_NOTES),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.nodes[0].anchors = (0..=MAX_ANCHORS_PER_LOCATION)
        .map(|index| anchor(&format!("pin-{index}"), 0.5, 0.5))
        .collect();
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max } if *field == "nodes.anchors" && *found == MAX_ANCHORS_PER_LOCATION + 1 && *max == MAX_ANCHORS_PER_LOCATION),
        "{error:?}"
    );
}

#[test]
fn collection_limits_accept_exact_maximums() {
    // MAX_GROUPS.
    let mut file = valid_file();
    for index in 0..MAX_GROUPS - 1 {
        file.project.groups.push(group(
            &format!("grp-extra-{index}"),
            "Группа",
            GroupColor::Mint,
        ));
    }
    assert_eq!(file.project.groups.len(), MAX_GROUPS);
    validate_project_file(&file).expect("MAX_GROUPS groups must be accepted");

    // MAX_ANCHORS_PER_LOCATION.
    let mut file = valid_file();
    file.project.nodes[0].anchors.truncate(2);
    for index in 0..MAX_ANCHORS_PER_LOCATION - 2 {
        file.project.nodes[0]
            .anchors
            .push(anchor(&format!("pin-extra-{index}"), 0.5, 0.5));
    }
    assert_eq!(
        file.project.nodes[0].anchors.len(),
        MAX_ANCHORS_PER_LOCATION
    );
    validate_project_file(&file).expect("MAX_ANCHORS_PER_LOCATION anchors must be accepted");

    // MAX_LOCATIONS.
    let mut file = valid_file();
    let src = png_data_url();
    for index in 0..MAX_LOCATIONS - file.project.nodes.len() {
        file.project
            .nodes
            .push(node(&format!("loc-extra-{index}"), src.clone(), Vec::new()));
    }
    assert_eq!(file.project.nodes.len(), MAX_LOCATIONS);
    validate_project_file(&file).expect("MAX_LOCATIONS locations must be accepted");

    // MAX_NOTES.
    let mut file = valid_file();
    for index in 0..MAX_NOTES - file.project.notes.len() {
        file.project
            .notes
            .push(free_note(&format!("note-extra-{index}")));
    }
    assert_eq!(file.project.notes.len(), MAX_NOTES);
    validate_project_file(&file).expect("MAX_NOTES notes must be accepted");

    // MAX_PATHS: 64 anchors give C(64, 2) = 2016 unique anchor pairs, enough for 2000 paths.
    let mut file = valid_file();
    file.project.nodes[0].anchors = (0..MAX_ANCHORS_PER_LOCATION)
        .map(|index| anchor(&format!("pin-{index:02}"), 0.5, 0.5))
        .collect();
    let mut roads = Vec::with_capacity(MAX_PATHS);
    'pairs: for first in 0..MAX_ANCHORS_PER_LOCATION {
        for second in first + 1..MAX_ANCHORS_PER_LOCATION {
            if roads.len() == MAX_PATHS {
                break 'pairs;
            }
            roads.push(road(
                &format!("way-{}", roads.len()),
                &format!("pin-{first:02}"),
                &format!("pin-{second:02}"),
            ));
        }
    }
    file.project.roads = roads;
    assert_eq!(file.project.roads.len(), MAX_PATHS);
    validate_project_file(&file).expect("MAX_PATHS paths must be accepted");
}

#[test]
fn validation_rejects_broken_data_urls_and_corrupt_images() {
    for bad_src in [
        "not-a-data-url",
        "data:text/plain;base64,YWJj",
        "data:image/png,abc",
        "data:image/png;base64,@@@",
        "data:image/png;base64,",
    ] {
        let mut file = valid_file();
        file.project.nodes[0].src = bad_src.to_owned();
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidDataUrl { field, reason } if field.as_str() == "nodes[0].src" && !reason.is_empty()),
            "src {bad_src:?}: {error:?}"
        );
    }

    let mut file = valid_file();
    file.project.nodes[1].src = "data:image/png;base64,bm90IGEgcG5n".to_owned();
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::ImageDecode { field, source: DecodeError::UnsupportedFormat(_) } if field.as_str() == "nodes[1].src"),
        "{error:?}"
    );
    assert!(error.to_string().contains("изображение") || error.to_string().contains("изображения"));

    let mut file = valid_file();
    file.project.nodes[0].src = "data:image/png;base64,@@@".to_owned();
    let error = file
        .to_domain()
        .expect_err("to_domain must reject an invalid data URL");
    assert!(
        matches!(&error, LoadError::InvalidDataUrl { field, .. } if field.as_str() == "nodes[0].src"),
        "{error:?}"
    );

    let mut file = valid_file();
    file.project.nodes[0].src = "data:image/png;base64,bm90IGEgcG5n".to_owned();
    let error = file
        .to_domain()
        .expect_err("to_domain must reject corrupt image bytes");
    assert!(
        matches!(&error, LoadError::ImageDecode { field, .. } if field.as_str() == "nodes[0].src"),
        "{error:?}"
    );
}

#[test]
fn from_domain_maps_all_fields_uses_avif_and_requires_assets() {
    let file = valid_file();
    let mut loaded = file.to_domain().expect("valid DTO must map to domain");
    let original_src = file.project.nodes[0].src.clone();
    let asset_id = loaded.project.locations[0].image.clone();
    let avif_url = "data:image/avif;base64,AAAA";
    let asset = loaded.assets.get_mut(&asset_id).expect("asset must exist");
    asset.avif_data_url = Some(avif_url.to_owned());
    asset.status = AssetStatus::Ready;

    let viewport = Viewport {
        x: 10.0,
        y: 20.0,
        zoom: 0.5,
    };
    let dto = ProjectFile::from_domain(&loaded.project, &loaded.assets, Some(viewport))
        .expect("from_domain must succeed");
    assert_eq!(dto.format, FORMAT_ID);
    assert_eq!(dto.version, FORMAT_VERSION_V1);
    assert!(dto.saved_at.ends_with('Z'));
    assert!(
        DateTime::parse_from_rfc3339(&dto.saved_at).is_ok(),
        "savedAt must be RFC3339: {}",
        dto.saved_at
    );
    assert_eq!(dto.viewport, Some(viewport));
    assert_eq!(dto.project.title, loaded.project.title);
    assert_eq!(dto.project.groups, loaded.project.groups);
    assert_eq!(dto.project.nodes.len(), 2);
    assert_eq!(
        dto.project.nodes[0].src, avif_url,
        "AVIF data URL must win when present"
    );
    assert_eq!(
        dto.project.nodes[1].src, avif_url,
        "both locations share the deduplicated asset"
    );
    assert_eq!(dto.project.nodes[0].w, 372.0);
    assert_eq!(dto.project.nodes[0].z_index, 0);
    assert_eq!(
        dto.project.nodes[0].group_id,
        Some(GroupId::from("grp-north"))
    );
    assert_eq!(dto.project.nodes[1].anchors.len(), 1);

    let road = &dto.project.roads[0];
    assert_eq!(road.travel_hours, Some(72.0));
    assert_eq!(road.kind, PathKind::Road);
    assert_eq!(road.shape, PathShape::Curved);
    assert_eq!(road.routing, PathRouting::Over);
    assert_eq!(road.bend, -0.2);
    assert_eq!(
        road.waypoints,
        vec![PathWaypoint {
            along: 0.25,
            across: 0.125
        }]
    );
    assert_eq!(road.z_index, DEFAULT_PATH_Z);

    let note = &dto.project.notes[0];
    assert_eq!(note.attached_to.as_deref(), Some("loc-pass"));
    assert_eq!(note.attach_u, 0.25);
    assert_eq!(note.attach_v, -1.5);
    assert_eq!(note.offset_x, 0.0);
    assert_eq!(note.offset_y, 0.0);
    assert_eq!(note.z_index, 0);
    assert_eq!(note.group_id, Some(GroupId::from("grp-north")));

    loaded
        .assets
        .get_mut(&asset_id)
        .expect("asset must exist")
        .avif_data_url = None;
    loaded.project.notes[0].attachment = None;
    let dto = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain without AVIF must succeed");
    assert_eq!(dto.project.nodes[0].src, original_src);
    assert_eq!(dto.project.nodes[1].src, original_src);
    assert_eq!(dto.viewport, None);
    assert_eq!(dto.project.notes[0].attached_to, None);
    assert_eq!(dto.project.notes[0].attach_u, 0.0);
    assert_eq!(dto.project.notes[0].attach_v, 0.0);
    assert_eq!(dto.project.notes[0].offset_x, 0.0);
    assert_eq!(dto.project.notes[0].offset_y, 0.0);

    let mut assets = loaded.assets.clone();
    assets.remove(&asset_id);
    let error = ProjectFile::from_domain(&loaded.project, &assets, None)
        .expect_err("missing asset must fail");
    assert!(
        matches!(&error, LoadError::MissingAsset { location_id, asset_id: missing } if location_id.as_str() == "loc-pass" && missing.as_str() == asset_id.as_str()),
        "{error:?}"
    );
}

#[test]
fn legacy_group_json_without_new_fields_defaults_and_omits_on_write() {
    let legacy = json!({
        "id": "grp-old",
        "name": "Старая группа",
        "color": "mint"
    });
    let group: Group =
        serde_json::from_value(legacy.clone()).expect("legacy Group JSON must deserialize");
    assert_eq!(group.id, GroupId::from("grp-old"));
    assert_eq!(group.color, GroupColor::Mint);
    assert_eq!(
        group.parent_id, None,
        "legacy Group must default parentId=null"
    );
    assert!(!group.hidden, "legacy Group must default hidden=false");
    assert!(!group.locked, "legacy Group must default locked=false");

    let serialized = serde_json::to_value(&group).expect("legacy Group must serialize");
    assert!(
        serialized.get("parentId").is_none(),
        "parentId=None must be omitted: {serialized}"
    );
    assert!(
        serialized.get("hidden").is_none(),
        "hidden=false must be omitted: {serialized}"
    );
    assert!(
        serialized.get("locked").is_none(),
        "locked=false must be omitted: {serialized}"
    );
    assert_eq!(serialized, legacy);
}

#[test]
fn validation_rejects_invalid_group_parent_self_and_cycles() {
    // Несуществующий parentId.
    let mut file = valid_file();
    file.project.groups[0].parent_id = Some(GroupId::from("grp-missing"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "groups.parentId" && id == "grp-missing"),
        "{error:?}"
    );

    // Группа не может быть родителем самой себе.
    let mut file = valid_file();
    file.project.groups[0].parent_id = Some(GroupId::from("grp-north"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { group, reason } if group == "grp-north" && reason.contains("сам")),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("родител"),
        "error message must mention the group parent: {error}"
    );

    // Цикл из двух групп: A -> B -> A.
    let mut file = valid_file();
    file.project
        .groups
        .push(group("grp-second", "Вторая", GroupColor::Mint));
    file.project.groups[0].parent_id = Some(GroupId::from("grp-second"));
    file.project.groups[1].parent_id = Some(GroupId::from("grp-north"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { group, reason } if (group == "grp-north" || group == "grp-second") && reason.contains("цикл")),
        "{error:?}"
    );

    // Цикл из трёх групп: A -> B -> C -> A.
    let mut file = valid_file();
    let mut second = group("grp-b", "Вторая", GroupColor::Sky);
    second.parent_id = Some(GroupId::from("grp-north"));
    file.project.groups.push(second);
    let mut third = group("grp-c", "Третья", GroupColor::Violet);
    third.parent_id = Some(GroupId::from("grp-b"));
    file.project.groups.push(third);
    file.project.groups[0].parent_id = Some(GroupId::from("grp-c"));
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { reason, .. } if reason.contains("цикл")),
        "{error:?}"
    );

    // Корректное вложенное дерево валидно и отображается в домен.
    let mut file = valid_file();
    let mut child = group("grp-child", "Дочерняя", GroupColor::Mint);
    child.parent_id = Some(GroupId::from("grp-north"));
    child.hidden = true;
    child.locked = true;
    file.project.groups.push(child);
    validate_project_file(&file).expect("valid nested group tree must pass validation");
    let loaded = file
        .to_domain()
        .expect("nested group tree must map to domain");
    assert_eq!(loaded.project.groups.len(), 2);
    assert_eq!(loaded.project.groups[0].parent_id, None);
    assert!(!loaded.project.groups[0].hidden);
    assert!(!loaded.project.groups[0].locked);
    let child = &loaded.project.groups[1];
    assert_eq!(child.id, GroupId::from("grp-child"));
    assert_eq!(child.parent_id, Some(GroupId::from("grp-north")));
    assert!(child.hidden);
    assert!(child.locked);
}

#[test]
fn hidden_locked_and_group_parent_fields_default_omit_and_roundtrip() {
    // Дефолтный DTO не пишет hidden/locked/parentId.
    let file = valid_file();
    let value = serde_json::to_value(&file).expect("DTO must serialize");
    let project = &value["project"];
    for node in project["nodes"].as_array().expect("nodes must be an array") {
        assert!(
            node.get("hidden").is_none(),
            "default node hidden must be omitted: {node}"
        );
        assert!(
            node.get("locked").is_none(),
            "default node locked must be omitted: {node}"
        );
    }
    for road in project["roads"].as_array().expect("roads must be an array") {
        assert!(
            road.get("hidden").is_none(),
            "default road hidden must be omitted: {road}"
        );
        assert!(
            road.get("locked").is_none(),
            "default road locked must be omitted: {road}"
        );
    }
    for note in project["notes"].as_array().expect("notes must be an array") {
        assert!(
            note.get("hidden").is_none(),
            "default note hidden must be omitted: {note}"
        );
        assert!(
            note.get("locked").is_none(),
            "default note locked must be omitted: {note}"
        );
    }
    for group in project["groups"]
        .as_array()
        .expect("groups must be an array")
    {
        assert!(
            group.get("hidden").is_none(),
            "default group hidden must be omitted: {group}"
        );
        assert!(
            group.get("locked").is_none(),
            "default group locked must be omitted: {group}"
        );
        assert!(
            group.get("parentId").is_none(),
            "default group parentId must be omitted: {group}"
        );
    }

    // Установленные значения пишутся и переживают DTO -> JSON -> DTO -> domain -> DTO.
    let mut file = valid_file();
    file.project.nodes[0].hidden = true;
    file.project.nodes[0].locked = true;
    file.project.roads[0].hidden = true;
    file.project.roads[0].locked = true;
    file.project.notes[0].hidden = true;
    file.project.notes[0].locked = true;
    let mut child = group("grp-child", "Дочерняя", GroupColor::Sky);
    child.parent_id = Some(GroupId::from("grp-north"));
    child.hidden = true;
    child.locked = true;
    file.project.groups.push(child);

    validate_project_file(&file).expect("new fields must validate");
    let value = serde_json::to_value(&file).expect("DTO with new fields must serialize");
    assert_eq!(value["project"]["nodes"][0]["hidden"], json!(true));
    assert_eq!(value["project"]["nodes"][0]["locked"], json!(true));
    assert_eq!(value["project"]["roads"][0]["hidden"], json!(true));
    assert_eq!(value["project"]["roads"][0]["locked"], json!(true));
    assert_eq!(value["project"]["notes"][0]["hidden"], json!(true));
    assert_eq!(value["project"]["notes"][0]["locked"], json!(true));
    assert_eq!(
        value["project"]["groups"][1]["parentId"],
        json!("grp-north")
    );
    assert!(
        value["project"]["groups"][1].get("parent_id").is_none(),
        "Rust field name parent_id must not leak into JSON"
    );
    assert_eq!(value["project"]["groups"][1]["hidden"], json!(true));
    assert_eq!(value["project"]["groups"][1]["locked"], json!(true));
    // Дефолтные сущности в том же документе остаются без новых ключей.
    assert!(value["project"]["nodes"][1].get("hidden").is_none());
    assert!(value["project"]["nodes"][1].get("locked").is_none());
    assert!(value["project"]["groups"][0].get("hidden").is_none());
    assert!(value["project"]["groups"][0].get("locked").is_none());
    assert!(value["project"]["groups"][0].get("parentId").is_none());

    let restored: ProjectFile = serde_json::from_value(value).expect("JSON must roundtrip");
    assert_eq!(restored, file);
    let loaded = restored.to_domain().expect("DTO must map to domain");
    let pass = &loaded.project.locations[0];
    assert!(pass.hidden && pass.locked);
    let harbor = &loaded.project.locations[1];
    assert!(!harbor.hidden && !harbor.locked);
    let road = &loaded.project.paths[0];
    assert!(road.hidden && road.locked);
    let note = &loaded.project.notes[0];
    assert!(note.hidden && note.locked);
    assert_eq!(loaded.project.groups.len(), 2);
    assert_eq!(loaded.project.groups[0].parent_id, None);
    assert!(!loaded.project.groups[0].hidden && !loaded.project.groups[0].locked);
    assert_eq!(
        loaded.project.groups[1].parent_id,
        Some(GroupId::from("grp-north"))
    );
    assert!(loaded.project.groups[1].hidden && loaded.project.groups[1].locked);

    let roundtrip = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain must succeed");
    assert!(roundtrip.project.nodes[0].hidden && roundtrip.project.nodes[0].locked);
    assert!(!roundtrip.project.nodes[1].hidden && !roundtrip.project.nodes[1].locked);
    assert!(roundtrip.project.roads[0].hidden && roundtrip.project.roads[0].locked);
    assert!(roundtrip.project.notes[0].hidden && roundtrip.project.notes[0].locked);
    assert_eq!(roundtrip.project.groups, loaded.project.groups);
    let roundtrip_value = serde_json::to_value(&roundtrip).expect("roundtrip DTO must serialize");
    assert_eq!(
        roundtrip_value["project"]["nodes"][0]["hidden"],
        json!(true)
    );
    assert!(
        roundtrip_value["project"]["nodes"][1]
            .get("hidden")
            .is_none()
    );
    assert!(
        roundtrip_value["project"]["nodes"][1]
            .get("locked")
            .is_none()
    );
    assert!(
        roundtrip_value["project"]["groups"][0]
            .get("parentId")
            .is_none()
    );
    assert_eq!(
        roundtrip_value["project"]["groups"][1]["parentId"],
        json!("grp-north")
    );
}

// ---------------------------------------------------------------------------
// QA: Anchor.size, NoteAttachment (Location/Anchor/Path/Group), offsetX/Y
// ---------------------------------------------------------------------------

#[test]
fn anchor_size_defaults_serializes_only_when_set_roundtrips_and_validates_range() {
    // DTO без size (legacy) и с None -> None; JSON не пишет ключ.
    let legacy_anchor: AnchorDto = serde_json::from_value(
        json!({"id": "pin-old", "name": "Старая точка", "u": 0.5, "v": 0.5}),
    )
    .expect("legacy AnchorDto without size must deserialize");
    assert_eq!(legacy_anchor.size, None);
    let legacy_json = serde_json::to_value(&legacy_anchor).expect("AnchorDto must serialize");
    assert!(
        legacy_json.get("size").is_none(),
        "size=None must be omitted: {legacy_json}"
    );

    // Границы включительно допустимы, to_domain/from_domain сохраняют размер.
    let mut file = valid_file();
    file.project.nodes[0].anchors[0].size = Some(MIN_ANCHOR_SIZE);
    file.project.nodes[0].anchors[1].size = Some(MAX_ANCHOR_SIZE);
    file.project.nodes[1].anchors[0].size = Some(12.5);
    validate_project_file(&file).expect("MIN/MAX/normal anchor sizes must validate");
    let value = serde_json::to_value(&file).expect("DTO must serialize");
    assert_eq!(
        value["project"]["nodes"][0]["anchors"][0]["size"],
        json!(4.0_f32)
    );
    assert_eq!(
        value["project"]["nodes"][0]["anchors"][1]["size"],
        json!(32.0_f32)
    );
    assert_eq!(
        value["project"]["nodes"][1]["anchors"][0]["size"],
        json!(12.5_f32)
    );
    let restored: ProjectFile = serde_json::from_value(value).expect("DTO JSON must roundtrip");
    assert_eq!(restored, file);

    let loaded = file.to_domain().expect("sized anchors must map to domain");
    assert_eq!(
        loaded.project.locations[0].anchors[0].size,
        Some(MIN_ANCHOR_SIZE)
    );
    assert_eq!(
        loaded.project.locations[0].anchors[1].size,
        Some(MAX_ANCHOR_SIZE)
    );
    assert_eq!(loaded.project.locations[1].anchors[0].size, Some(12.5));
    let roundtrip = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain must succeed");
    assert_eq!(
        roundtrip.project.nodes[0].anchors[0].size,
        Some(MIN_ANCHOR_SIZE)
    );
    assert_eq!(
        roundtrip.project.nodes[0].anchors[1].size,
        Some(MAX_ANCHOR_SIZE)
    );
    assert_eq!(roundtrip.project.nodes[1].anchors[0].size, Some(12.5));

    // Размер None у одного якоря и заданный у другого в одном файле.
    let mut mixed = valid_file();
    mixed.project.nodes[0].anchors[1].size = Some(9.0);
    let mixed_value = serde_json::to_value(&mixed).expect("mixed DTO must serialize");
    assert!(
        mixed_value["project"]["nodes"][0]["anchors"][0]
            .get("size")
            .is_none()
    );
    assert_eq!(
        mixed_value["project"]["nodes"][0]["anchors"][1]["size"],
        json!(9.0_f32)
    );
    let mixed_loaded = mixed.to_domain().expect("mixed sizes must map");
    assert_eq!(mixed_loaded.project.locations[0].anchors[0].size, None);
    assert_eq!(mixed_loaded.project.locations[0].anchors[1].size, Some(9.0));

    // Выход за диапазон отклоняется с именем поля anchors.size.
    for bad in [
        MIN_ANCHOR_SIZE - 0.01,
        MAX_ANCHOR_SIZE + 0.01,
        0.0,
        -1.0,
        100.0,
    ] {
        let mut file = valid_file();
        file.project.nodes[0].anchors[0].size = Some(bad);
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == "anchors.size"),
            "size={bad}: {error:?}"
        );
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut file = valid_file();
        file.project.nodes[0].anchors[0].size = Some(bad);
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidNumber { field, .. } if field.as_str() == "anchors.size"),
            "size={bad}: {error:?}"
        );
    }
}

#[test]
fn legacy_location_attachment_reads_as_location_and_roundtrips() {
    // Старый JSON: attachedTo = id локации + attachU/V (и без offsetX/offsetY).
    let mut file = valid_file();
    file.project.notes[0].attached_to = Some("loc-pass".to_owned());
    file.project.notes[0].attach_u = MIN_ATTACH;
    file.project.notes[0].attach_v = MAX_ATTACH;
    file.project.notes[0].offset_x = 0.0;
    file.project.notes[0].offset_y = 0.0;
    validate_project_file(&file).expect("legacy location attachment must validate");
    let loaded = file
        .to_domain()
        .expect("legacy location attachment must map");
    assert_eq!(
        loaded.project.notes[0].attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: MIN_ATTACH,
            v: MAX_ATTACH,
        })
    );

    // from_domain: attachedTo=locationId, attachU/V, без offsetX/offsetY.
    let dto = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain must succeed");
    let note = &dto.project.notes[0];
    assert_eq!(note.attached_to.as_deref(), Some("loc-pass"));
    assert_eq!(note.attach_u, MIN_ATTACH);
    assert_eq!(note.attach_v, MAX_ATTACH);
    assert_eq!(note.offset_x, 0.0);
    assert_eq!(note.offset_y, 0.0);
    let value = serde_json::to_value(&dto).expect("DTO must serialize");
    let note_json = &value["project"]["notes"][0];
    assert_eq!(note_json["attachedTo"], json!("loc-pass"));
    assert_eq!(note_json["attachU"], json!(-2.0_f32));
    assert_eq!(note_json["attachV"], json!(3.0_f32));
    assert!(note_json.get("offsetX").is_none());
    assert!(note_json.get("offsetY").is_none());
    assert!(
        note_json.get("attachment").is_none(),
        "wire format stays flat"
    );

    let restored: ProjectFile = serde_json::from_value(value).expect("DTO JSON must roundtrip");
    assert_eq!(restored, dto);
    let restored_loaded = restored.to_domain().expect("restored DTO must map");
    assert_eq!(
        restored_loaded.project.notes[0].attachment,
        loaded.project.notes[0].attachment
    );

    // Нулевые attachU/V опускаются в JSON, но читаются как Location { u: 0, v: 0 }.
    let mut zero_file = valid_file();
    zero_file.project.notes[0].attach_u = 0.0;
    zero_file.project.notes[0].attach_v = 0.0;
    validate_project_file(&zero_file).expect("zero location attachment must validate");
    let zero_loaded = zero_file
        .to_domain()
        .expect("zero location attachment must map");
    assert_eq!(
        zero_loaded.project.notes[0].attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: 0.0,
            v: 0.0,
        })
    );
    let zero_dto = ProjectFile::from_domain(&zero_loaded.project, &zero_loaded.assets, None)
        .expect("from_domain must succeed");
    let zero_value = serde_json::to_value(&zero_dto).expect("zero DTO must serialize");
    let zero_note = &zero_value["project"]["notes"][0];
    assert_eq!(zero_note["attachedTo"], json!("loc-pass"));
    assert!(
        zero_note.get("attachU").is_none(),
        "zero attachU must be omitted: {zero_note}"
    );
    assert!(
        zero_note.get("attachV").is_none(),
        "zero attachV must be omitted: {zero_note}"
    );
    assert_eq!(
        zero_dto
            .to_domain()
            .expect("zero DTO must map")
            .project
            .notes[0]
            .attachment,
        zero_loaded.project.notes[0].attachment
    );

    // Legacy JSON без offsetX/offsetY читается и сохраняет attachU/V.
    let mut legacy_value = serde_json::to_value(&file).expect("legacy DTO must serialize");
    {
        let note_object = legacy_value["project"]["notes"][0]
            .as_object_mut()
            .expect("note must be an object");
        note_object.remove("offsetX");
        note_object.remove("offsetY");
    }
    let legacy_file: ProjectFile =
        serde_json::from_value(legacy_value).expect("legacy JSON must parse");
    let legacy_loaded = legacy_file.to_domain().expect("legacy JSON must map");
    assert_eq!(
        legacy_loaded.project.notes[0].attachment,
        loaded.project.notes[0].attachment
    );
}

#[test]
fn anchor_target_roundtrip_writes_id_and_offsets_only() {
    let mut file = valid_file();
    file.project.notes[0].attached_to = Some("pin-a".to_owned());
    file.project.notes[0].attach_u = 0.0;
    file.project.notes[0].attach_v = 0.0;
    file.project.notes[0].offset_x = 12.5;
    file.project.notes[0].offset_y = -7.25;
    validate_project_file(&file).expect("anchor attachment must validate");
    let loaded = file.to_domain().expect("anchor attachment must map");
    assert_eq!(
        loaded.project.notes[0].attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            offset_x: 12.5,
            offset_y: -7.25,
        })
    );

    let dto = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
        .expect("from_domain must succeed");
    let note = &dto.project.notes[0];
    assert_eq!(note.attached_to.as_deref(), Some("pin-a"));
    assert_eq!(note.offset_x, 12.5);
    assert_eq!(note.offset_y, -7.25);
    assert_eq!(note.attach_u, 0.0);
    assert_eq!(note.attach_v, 0.0);
    let value = serde_json::to_value(&dto).expect("DTO must serialize");
    let note_json = &value["project"]["notes"][0];
    assert_eq!(note_json["attachedTo"], json!("pin-a"));
    assert_eq!(note_json["offsetX"], json!(12.5_f32));
    assert_eq!(note_json["offsetY"], json!(-7.25_f32));
    assert!(
        note_json.get("attachU").is_none(),
        "Anchor target must not write attachU: {note_json}"
    );
    assert!(
        note_json.get("attachV").is_none(),
        "Anchor target must not write attachV: {note_json}"
    );
    assert!(note_json.get("offset_x").is_none());
    assert!(note_json.get("offset_y").is_none());

    let restored: ProjectFile = serde_json::from_value(value).expect("DTO JSON must roundtrip");
    assert_eq!(restored, dto);
    assert_eq!(
        restored
            .to_domain()
            .expect("restored DTO must map")
            .project
            .notes[0]
            .attachment,
        loaded.project.notes[0].attachment
    );

    // Нулевые offsetX/offsetY опускаются в JSON и читаются как Anchor { 0, 0 }.
    let mut zero_file = valid_file();
    zero_file.project.notes[0].attached_to = Some("pin-a".to_owned());
    zero_file.project.notes[0].attach_u = 0.0;
    zero_file.project.notes[0].attach_v = 0.0;
    zero_file.project.notes[0].offset_x = 0.0;
    zero_file.project.notes[0].offset_y = 0.0;
    let zero_loaded = zero_file
        .to_domain()
        .expect("zero anchor attachment must map");
    assert_eq!(
        zero_loaded.project.notes[0].attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            offset_x: 0.0,
            offset_y: 0.0,
        })
    );
    let zero_dto = ProjectFile::from_domain(&zero_loaded.project, &zero_loaded.assets, None)
        .expect("from_domain must succeed");
    let zero_value = serde_json::to_value(&zero_dto).expect("zero anchor DTO must serialize");
    let zero_note = &zero_value["project"]["notes"][0];
    assert_eq!(zero_note["attachedTo"], json!("pin-a"));
    assert!(zero_note.get("offsetX").is_none());
    assert!(zero_note.get("offsetY").is_none());
    assert!(zero_note.get("attachU").is_none());
    assert!(zero_note.get("attachV").is_none());
}

#[test]
fn path_and_group_targets_roundtrip_without_coordinates() {
    for (target_id, expected) in [
        (
            "way-salt",
            NoteAttachment::Path {
                path_id: PathId::from("way-salt"),
            },
        ),
        (
            "grp-north",
            NoteAttachment::Group {
                group_id: GroupId::from("grp-north"),
            },
        ),
    ] {
        let mut file = valid_file();
        // Даже если во входном DTO остались координаты, цель Path/Group их не использует.
        file.project.notes[0].attached_to = Some(target_id.to_owned());
        file.project.notes[0].attach_u = 0.5;
        file.project.notes[0].attach_v = -0.5;
        file.project.notes[0].offset_x = 99.0;
        file.project.notes[0].offset_y = -99.0;
        validate_project_file(&file)
            .expect("Path/Group attachment with stale coordinates must validate");
        let loaded = file.to_domain().expect("Path/Group attachment must map");
        assert_eq!(loaded.project.notes[0].attachment, Some(expected.clone()));

        let dto = ProjectFile::from_domain(&loaded.project, &loaded.assets, None)
            .expect("from_domain must succeed");
        let note = &dto.project.notes[0];
        assert_eq!(note.attached_to.as_deref(), Some(target_id));
        assert_eq!(note.attach_u, 0.0);
        assert_eq!(note.attach_v, 0.0);
        assert_eq!(note.offset_x, 0.0);
        assert_eq!(note.offset_y, 0.0);
        let value = serde_json::to_value(&dto).expect("DTO must serialize");
        let note_json = &value["project"]["notes"][0];
        assert_eq!(note_json["attachedTo"], json!(target_id));
        for key in ["attachU", "attachV", "offsetX", "offsetY"] {
            assert!(
                note_json.get(key).is_none(),
                "{target_id}: {key} must not be written for Path/Group target: {note_json}"
            );
        }
        let restored: ProjectFile = serde_json::from_value(value).expect("DTO JSON must roundtrip");
        assert_eq!(restored, dto);
        assert_eq!(
            restored
                .to_domain()
                .expect("restored must map")
                .project
                .notes[0]
                .attachment,
            Some(expected.clone())
        );
    }
}

#[test]
fn validation_rejects_invalid_note_attachment_targets_and_coordinates() {
    // Неизвестный attachedTo (включая ID заметки — заметка не может быть целью) отклоняется.
    for missing in ["missing", "note-rumor", "asset-pass"] {
        let mut file = valid_file();
        file.project.notes[0].attached_to = Some(missing.to_owned());
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == missing),
            "target {missing:?}: {error:?}"
        );
        let error = file
            .to_domain()
            .expect_err("to_domain must reject unknown attachment target");
        assert!(
            matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == missing),
            "to_domain target {missing:?}: {error:?}"
        );
    }

    // Ссылка на ID другой заметки отклоняется как цель чужого типа.
    let mut file = valid_file();
    file.project.notes.push(free_note("note-second"));
    file.project.notes[1].attached_to = Some("note-rumor".to_owned());
    let error = expect_error(&file);
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "note-rumor"),
        "{error:?}"
    );

    // attachU/V вне диапазона отклоняются (в том числе для привязки к точке).
    for (field, attach_u, attach_v) in [
        ("notes.attachU", MIN_ATTACH - 0.01, 0.0),
        ("notes.attachU", MAX_ATTACH + 0.01, 0.0),
        ("notes.attachV", 0.0, MIN_ATTACH - 0.01),
        ("notes.attachV", 0.0, MAX_ATTACH + 0.01),
    ] {
        let mut file = valid_file();
        file.project.notes[0].attached_to = Some("pin-a".to_owned());
        file.project.notes[0].attach_u = attach_u;
        file.project.notes[0].attach_v = attach_v;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::OutOfRange { field: actual, .. } if actual.as_str() == field),
            "attach_u={attach_u}, attach_v={attach_v}: {error:?}"
        );
    }

    // offsetX/offsetY должны быть конечными.
    for (field, offset_x, offset_y) in [
        ("notes.offsetX", f32::NAN, 0.0),
        ("notes.offsetX", f32::INFINITY, 0.0),
        ("notes.offsetX", f32::NEG_INFINITY, 0.0),
        ("notes.offsetY", 0.0, f32::NAN),
        ("notes.offsetY", 0.0, f32::INFINITY),
        ("notes.offsetY", 0.0, f32::NEG_INFINITY),
    ] {
        let mut file = valid_file();
        file.project.notes[0].attached_to = Some("pin-a".to_owned());
        file.project.notes[0].offset_x = offset_x;
        file.project.notes[0].offset_y = offset_y;
        let error = expect_error(&file);
        assert!(
            matches!(&error, LoadError::InvalidNumber { field: actual, .. } if actual.as_str() == field),
            "offset_x={offset_x}, offset_y={offset_y}: {error:?}"
        );
    }

    // Явный null attachedTo валиден и даёт None.
    let mut file = valid_file();
    file.project.notes[0].attached_to = None;
    file.project.notes[0].offset_x = 0.0;
    file.project.notes[0].offset_y = 0.0;
    validate_project_file(&file).expect("null attachedTo must validate");
    let loaded = file.to_domain().expect("null attachedTo must map");
    assert_eq!(loaded.project.notes[0].attachment, None);
}

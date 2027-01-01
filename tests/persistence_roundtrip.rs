//! Интеграционные тесты Task 5: чтение/запись `.gridmap` v1, fixture макета,
//! AVIF, новые поля и атомарность записи.

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};
use gridmap_helper::assets::{
    AssetStatus, AssetStore, DecodeError, content_hash, decode_data_url, encode_data_url,
    insert_image_from_data_url,
};
use gridmap_helper::model::*;
use gridmap_helper::persistence::*;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use ravif::{Encoder as RavifEncoder, Img as RavifImg, RGBA8 as RavifRgba8};
use serde_json::{Value, json};
use tempfile::tempdir;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn png_bytes(color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(4, 3, Rgba(color));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}

fn avif_bytes(color: [u8; 4]) -> Vec<u8> {
    let width = 16usize;
    let height = 16usize;
    let pixels: Vec<RavifRgba8> = (0..width * height)
        .map(|_| RavifRgba8::new(color[0], color[1], color[2], color[3]))
        .collect();
    RavifEncoder::new()
        .with_quality(75.0)
        .with_speed(10)
        .encode_rgba(RavifImg::new(pixels.as_slice(), width, height))
        .expect("test AVIF must encode")
        .avif_file
}

fn full_project() -> (Project, AssetStore, Viewport) {
    let png_url = encode_data_url("image/png", &png_bytes([200, 80, 40, 255]));
    let avif_url = encode_data_url("image/avif", &avif_bytes([40, 140, 200, 255]));

    let mut assets = AssetStore::default();
    let png_id = insert_image_from_data_url(&mut assets, &png_url).expect("PNG asset must insert");
    let avif_id =
        insert_image_from_data_url(&mut assets, &avif_url).expect("AVIF asset must insert");
    assert_eq!(assets.len(), 2);
    assert_eq!(
        assets.get(&png_id).map(|asset| asset.status),
        Some(AssetStatus::Pending)
    );
    assert_eq!(
        assets.get(&avif_id).map(|asset| asset.status),
        Some(AssetStatus::Ready)
    );

    let project = Project {
        title: "Земли Семи Ветров".to_owned(),
        locations: vec![
            Location {
                id: LocationId::from("loc-pass"),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт и застава.".to_owned(),
                image: png_id,
                x: -600.0,
                y: -250.0,
                width: 372.0,
                aspect: 1.4074074,
                anchors: vec![
                    Anchor {
                        id: AnchorId::from("pin-pass-north"),
                        name: "Северные ворота".to_owned(),
                        u: 0.84,
                        v: 0.3,
                    },
                    Anchor {
                        id: AnchorId::from("pin-pass-view"),
                        name: "Смотровая площадка".to_owned(),
                        u: 0.64,
                        v: 0.8,
                    },
                ],
                z_index: 3,
                group_id: Some(GroupId::from("grp-north")),
                hidden: false,
                locked: false,
            },
            Location {
                id: LocationId::from("loc-harbor"),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт.".to_owned(),
                image: avif_id,
                x: 120.0,
                y: -300.0,
                width: 318.0,
                aspect: 0.7948718,
                anchors: vec![Anchor {
                    id: AnchorId::from("pin-harbor-market"),
                    name: "Рыночная площадь".to_owned(),
                    u: 0.73,
                    v: 0.55,
                }],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            },
        ],
        paths: vec![Path {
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
            description: "Тайный обход соляных лагун.".to_owned(),
            z_index: 9,
            hidden: false,
            locked: false,
        }],
        notes: vec![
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
                attachment: Some(NoteAttachment {
                    location_id: LocationId::from("loc-pass"),
                    u: 0.25,
                    v: -1.5,
                }),
                hidden: false,
                locked: false,
            },
            Note {
                id: NoteId::from("note-free"),
                x: 10.0,
                y: 20.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Wine,
                title: "Свободная заметка".to_owned(),
                text: "Текст.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
                hidden: false,
                locked: false,
            },
        ],
        groups: vec![Group {
            id: GroupId::from("grp-north"),
            name: "Северный путь".to_owned(),
            color: GroupColor::Rose,
            parent_id: None,
            hidden: false,
            locked: false,
        }],
    };
    let viewport = Viewport {
        x: 644.97,
        y: 290.48,
        zoom: 0.8159,
    };
    (project, assets, viewport)
}

#[test]
fn read_legacy_layout_fixture_applies_defaults_and_decodes_svg() {
    let path = fixture_path("legacy_layout.gridmap");
    let raw = fs::read_to_string(&path).expect("legacy fixture must be readable");
    for legacy_marker in [
        "\"travelHours\"",
        "\"zIndex\"",
        "\"shape\"",
        "\"routing\"",
        "\"waypoints\"",
        "\"groups\"",
        "\"groupId\"",
        "\"attachedTo\"",
        "\"attachU\"",
        "\"attachV\"",
        "\"hidden\"",
        "\"locked\"",
        "\"parentId\"",
    ] {
        assert!(
            !raw.contains(legacy_marker),
            "fixture must remain a legacy v1 file without {legacy_marker}"
        );
    }

    let loaded = read_project_file(&path).expect("legacy layout fixture must load");
    assert_eq!(loaded.saved_at, "2026-12-20T00:00:00Z");
    assert_eq!(
        loaded.viewport,
        Some(Viewport {
            x: 644.97,
            y: 290.48,
            zoom: 0.8159,
        })
    );
    assert_eq!(loaded.project.title, "Земли Семи Ветров");
    assert!(loaded.project.groups.is_empty());
    assert_eq!(loaded.project.locations.len(), 2);
    assert_eq!(loaded.project.paths.len(), 2);
    assert_eq!(loaded.project.notes.len(), 2);
    assert_eq!(
        loaded.assets.len(),
        2,
        "two distinct SVG images must produce two assets"
    );

    let pass = &loaded.project.locations[0];
    assert_eq!(pass.id, LocationId::from("loc-pass"));
    assert_eq!(pass.title, "Старый перевал");
    assert_eq!(
        pass.description,
        "Горный тракт и застава на границе королевства."
    );
    assert_eq!(pass.x, -600.0);
    assert_eq!(pass.y, -250.0);
    assert_eq!(pass.width, 372.0);
    assert_eq!(pass.aspect, 1.4074074);
    assert_eq!(pass.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(pass.z_index, 0);
    assert_eq!(pass.group_id, None);
    assert_eq!(pass.anchors.len(), 2);
    assert!(
        !pass.hidden,
        "legacy fixture location must default hidden=false"
    );
    assert!(
        !pass.locked,
        "legacy fixture location must default locked=false"
    );
    assert_eq!(pass.anchors[0].id, AnchorId::from("pin-pass-north"));
    assert_eq!(pass.anchors[0].name, "Северные ворота");
    assert_eq!(pass.anchors[0].u, 0.84);
    assert_eq!(pass.anchors[0].v, 0.3);
    assert_eq!(pass.anchors[1].id, AnchorId::from("pin-pass-view"));

    let pass_asset = loaded
        .assets
        .get(&pass.image)
        .expect("pass asset must exist");
    assert_eq!((pass_asset.width, pass_asset.height), (1024, 768));
    assert_eq!(pass_asset.status, AssetStatus::Pending);
    assert_eq!(pass_asset.avif_data_url, None);
    assert!(pass_asset.thumbnail.is_none());
    assert!(
        pass_asset
            .original_data_url
            .starts_with("data:image/svg+xml;base64,")
    );
    let payload =
        decode_data_url(&pass_asset.original_data_url).expect("fixture SVG data URL must decode");
    assert_eq!(payload.media_type, "image/svg+xml");
    assert_eq!(pass_asset.content_hash, content_hash(&payload.bytes));
    assert_eq!(
        pass_asset.id,
        AssetId::from(format!("asset-{}", pass_asset.content_hash))
    );

    let harbor = &loaded.project.locations[1];
    assert_eq!(harbor.id, LocationId::from("loc-harbor"));
    assert_eq!(harbor.title, "Северная гавань");
    assert_eq!(harbor.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(harbor.group_id, None);
    assert_eq!(harbor.anchors.len(), 2);
    assert!(
        !harbor.hidden,
        "legacy fixture location must default hidden=false"
    );
    assert!(
        !harbor.locked,
        "legacy fixture location must default locked=false"
    );
    assert_eq!(harbor.anchors[1].id, AnchorId::from("pin-harbor-market"));
    let harbor_asset = loaded
        .assets
        .get(&harbor.image)
        .expect("harbor asset must exist");
    assert_eq!((harbor_asset.width, harbor_asset.height), (1024, 1280));
    assert_ne!(pass.image, harbor.image);

    let salt = &loaded.project.paths[0];
    assert_eq!(salt.id, PathId::from("way-salt"));
    assert_eq!(salt.from, AnchorId::from("pin-pass-north"));
    assert_eq!(salt.to, AnchorId::from("pin-harbor-market"));
    assert_eq!(salt.name, "Соляной тракт");
    assert_eq!(salt.duration, "3 дня");
    assert_eq!(
        salt.travel_hours, 72.0,
        "legacy travelHours must be resolved from duration"
    );
    assert_eq!(salt.kind, PathKind::Road);
    assert_eq!(salt.shape, PathShape::Curved);
    assert_eq!(salt.routing, PathRouting::Over);
    assert_eq!(salt.bend, -0.2);
    assert!(salt.waypoints.is_empty());
    assert_eq!(salt.z_index, DEFAULT_PATH_Z);
    assert_eq!(salt.z_index, 5);
    assert!(
        !salt.hidden,
        "legacy fixture path must default hidden=false"
    );
    assert!(
        !salt.locked,
        "legacy fixture path must default locked=false"
    );

    let forgotten = &loaded.project.paths[1];
    assert_eq!(forgotten.id, PathId::from("way-forgotten"));
    assert_eq!(forgotten.duration, "1 ночь");
    assert_eq!(forgotten.travel_hours, 8.0);
    assert_eq!(forgotten.kind, PathKind::Secret);
    assert_eq!(forgotten.shape, PathShape::Curved);
    assert_eq!(forgotten.routing, PathRouting::Over);
    assert_eq!(forgotten.bend, 0.5);
    assert_eq!(forgotten.z_index, DEFAULT_PATH_Z);
    assert!(
        !forgotten.hidden,
        "legacy fixture path must default hidden=false"
    );
    assert!(
        !forgotten.locked,
        "legacy fixture path must default locked=false"
    );

    let rumor = &loaded.project.notes[0];
    assert_eq!(rumor.id, NoteId::from("note-rumor"));
    assert_eq!(rumor.tone, NoteTone::Parchment);
    assert_eq!(rumor.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(rumor.z_index, 0);
    assert_eq!(rumor.group_id, None);
    assert_eq!(rumor.attachment, None);
    assert!(
        !rumor.hidden,
        "legacy fixture note must default hidden=false"
    );
    assert!(
        !rumor.locked,
        "legacy fixture note must default locked=false"
    );

    let secret = &loaded.project.notes[1];
    assert_eq!(secret.id, NoteId::from("note-secret"));
    assert_eq!(secret.tone, NoteTone::Ink);
    assert_eq!(secret.z_index, 0);
    assert_eq!(secret.group_id, None);
    assert_eq!(secret.attachment, None);
    assert!(
        !secret.hidden,
        "legacy fixture note must default hidden=false"
    );
    assert!(
        !secret.locked,
        "legacy fixture note must default locked=false"
    );
}

#[test]
fn legacy_fixture_roundtrips_through_write_and_read() {
    let loaded =
        read_project_file(fixture_path("legacy_layout.gridmap")).expect("legacy fixture must load");
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("legacy-roundtrip.gridmap");

    let before = Utc::now();
    write_project_file(&path, &loaded.project, &loaded.assets, loaded.viewport)
        .expect("legacy project must be written");
    let after = Utc::now();

    let text = fs::read_to_string(&path).expect("written file must be readable");
    assert!(text.ends_with('\n'), "written JSON must end with a newline");
    assert!(
        text.contains("\n  \"format\": \"gridmap-helper/project\""),
        "written JSON must be pretty-printed"
    );
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    assert_eq!(value["project"]["nodes"][0]["zIndex"], json!(0));
    assert_eq!(value["project"]["nodes"][0]["groupId"], Value::Null);
    assert_eq!(value["project"]["roads"][0]["travelHours"], json!(72.0));
    assert_eq!(value["project"]["roads"][1]["travelHours"], json!(8.0));
    assert_eq!(value["project"]["roads"][0]["shape"], json!("curved"));
    assert_eq!(value["project"]["roads"][0]["routing"], json!("over"));
    assert_eq!(value["project"]["roads"][0]["waypoints"], json!([]));
    assert_eq!(value["project"]["roads"][0]["zIndex"], json!(5));
    assert_eq!(value["project"]["notes"][0]["zIndex"], json!(0));
    assert_eq!(value["project"]["notes"][0]["attachedTo"], Value::Null);
    assert_eq!(value["project"]["notes"][0]["attachU"], json!(0.0));
    assert_eq!(value["project"]["notes"][0]["attachV"], json!(0.0));
    assert_eq!(value["project"]["groups"], json!([]));
    for collection in ["nodes", "roads", "notes"] {
        for entity in value["project"][collection]
            .as_array()
            .expect("legacy collection must be an array")
        {
            assert!(
                entity.get("hidden").is_none(),
                "legacy default hidden must not be written back: {entity}"
            );
            assert!(
                entity.get("locked").is_none(),
                "legacy default locked must not be written back: {entity}"
            );
        }
    }

    let reread = read_project_file(&path).expect("written legacy project must load again");
    assert_eq!(reread.project, loaded.project);
    assert_eq!(reread.assets, loaded.assets);
    assert_eq!(reread.viewport, loaded.viewport);
    let saved = DateTime::parse_from_rfc3339(&reread.saved_at)
        .expect("savedAt must be RFC3339")
        .with_timezone(&Utc);
    assert!(
        saved >= before - Duration::seconds(1) && saved <= after + Duration::seconds(1),
        "saving must refresh savedAt to now: {saved} vs [{before}, {after}]"
    );
    assert!(reread.saved_at.ends_with('Z'));
}

#[test]
fn write_and_read_roundtrip_preserves_all_new_fields_and_assets() {
    let (project, assets, viewport) = full_project();
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("full.gridmap");

    let before = Utc::now();
    write_project_file(&path, &project, &assets, Some(viewport))
        .expect("full project must be written");
    let after = Utc::now();

    let text = fs::read_to_string(&path).expect("written file must be readable");
    assert!(text.ends_with('\n'), "written JSON must end with a newline");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    assert_eq!(value["format"], json!(FORMAT_ID));
    assert_eq!(value["version"], json!(FORMAT_VERSION));
    assert_eq!(value["project"]["title"], json!("Земли Семи Ветров"));
    assert_eq!(value["project"]["groups"][0]["id"], json!("grp-north"));
    assert_eq!(
        value["project"]["groups"][0]["name"],
        json!("Северный путь")
    );
    assert_eq!(value["project"]["groups"][0]["color"], json!("rose"));
    assert!(
        value["project"]["groups"][0].get("parentId").is_none(),
        "parentId=None must be omitted from JSON"
    );
    assert!(
        value["project"]["groups"][0].get("hidden").is_none(),
        "hidden=false must be omitted from group JSON"
    );
    assert!(
        value["project"]["groups"][0].get("locked").is_none(),
        "locked=false must be omitted from group JSON"
    );
    for collection in ["nodes", "roads", "notes"] {
        for entity in value["project"][collection]
            .as_array()
            .expect("full collection must be an array")
        {
            assert!(
                entity.get("hidden").is_none(),
                "hidden=false must be omitted from JSON: {entity}"
            );
            assert!(
                entity.get("locked").is_none(),
                "locked=false must be omitted from JSON: {entity}"
            );
        }
    }

    let pass_node = &value["project"]["nodes"][0];
    assert_eq!(pass_node["id"], json!("loc-pass"));
    assert_eq!(pass_node["title"], json!("Старый перевал"));
    assert_eq!(pass_node["w"], json!(372.0));
    assert_eq!(pass_node["zIndex"], json!(3));
    assert_eq!(pass_node["groupId"], json!("grp-north"));
    assert!(
        pass_node["src"]
            .as_str()
            .is_some_and(|src| src.starts_with("data:image/png;base64,")),
        "pending PNG asset must be saved as the original PNG data URL"
    );
    assert!(
        pass_node.get("image").is_none(),
        "wire format uses src, not domain image"
    );
    assert!(pass_node.get("z_index").is_none());
    let harbor_node = &value["project"]["nodes"][1];
    assert_eq!(harbor_node["id"], json!("loc-harbor"));
    assert_eq!(harbor_node["zIndex"], json!(0));
    assert_eq!(harbor_node["groupId"], Value::Null);
    assert!(
        harbor_node["src"]
            .as_str()
            .is_some_and(|src| src.starts_with("data:image/avif;base64,")),
        "ready AVIF asset must be saved as the AVIF data URL"
    );

    let road = &value["project"]["roads"][0];
    assert_eq!(road["id"], json!("way-salt"));
    assert_eq!(road["from"], json!("pin-pass-north"));
    assert_eq!(road["to"], json!("pin-harbor-market"));
    assert_eq!(road["name"], json!("Соляной тракт"));
    assert_eq!(road["duration"], json!("3 дня"));
    assert_eq!(road["travelHours"], json!(72.0));
    assert_eq!(road["kind"], json!("secret"));
    assert_eq!(road["shape"], json!("flex"));
    assert_eq!(road["routing"], json!("around"));
    assert_eq!(road["waypoints"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        road["waypoints"][0],
        json!({"along": 0.25, "across": -0.125})
    );
    assert_eq!(
        road["waypoints"][1],
        json!({"along": 0.75, "across": 0.375})
    );
    assert_eq!(road["zIndex"], json!(9));
    assert!(road.get("travel_hours").is_none());
    assert!(road.get("z_index").is_none());

    let attached = &value["project"]["notes"][0];
    assert_eq!(attached["id"], json!("note-rumor"));
    assert_eq!(attached["tone"], json!("ink"));
    assert_eq!(attached["zIndex"], json!(12));
    assert_eq!(attached["groupId"], json!("grp-north"));
    assert_eq!(attached["attachedTo"], json!("loc-pass"));
    assert_eq!(attached["attachU"], json!(0.25));
    assert_eq!(attached["attachV"], json!(-1.5));
    assert!(
        attached.get("attachment").is_none(),
        "wire format uses flat attachedTo/attachU/attachV"
    );
    assert!(attached.get("attached_to").is_none());
    let free = &value["project"]["notes"][1];
    assert_eq!(free["id"], json!("note-free"));
    assert_eq!(free["tone"], json!("wine"));
    assert_eq!(free["attachedTo"], Value::Null);
    assert_eq!(free["attachU"], json!(0.0));
    assert_eq!(free["attachV"], json!(0.0));
    assert_eq!(free["groupId"], Value::Null);

    assert!(value["viewport"]["x"].is_number());
    assert!(value["viewport"]["y"].is_number());
    assert!(value["viewport"]["zoom"].is_number());
    assert!(
        value["savedAt"]
            .as_str()
            .is_some_and(|saved| saved.ends_with('Z'))
    );

    let loaded = read_project_file(&path).expect("written full project must load");
    assert_eq!(loaded.project, project);
    assert_eq!(loaded.assets, assets);
    assert_eq!(loaded.viewport, Some(viewport));
    let saved = DateTime::parse_from_rfc3339(&loaded.saved_at)
        .expect("savedAt must be RFC3339")
        .with_timezone(&Utc);
    assert!(
        saved >= before - Duration::seconds(1) && saved <= after + Duration::seconds(1),
        "savedAt must be refreshed to now: {saved} vs [{before}, {after}]"
    );
}

#[test]
fn write_uses_avif_only_when_ready_and_keeps_original_fallback() {
    let png_url = encode_data_url("image/png", &png_bytes([10, 20, 30, 255]));
    let avif = avif_bytes([10, 20, 30, 255]);
    let avif_url = encode_data_url("image/avif", &avif);

    let mut assets = AssetStore::default();
    let png_id = insert_image_from_data_url(&mut assets, &png_url).expect("PNG asset must insert");
    let project = Project {
        title: "Атлас с одним ассетом".to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-single"),
            title: "Одинокая локация".to_owned(),
            description: String::new(),
            image: png_id.clone(),
            x: 0.0,
            y: 0.0,
            width: 100.0,
            aspect: 1.0,
            anchors: Vec::new(),
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("fallback.gridmap");

    write_project_file(&path, &project, &assets, None)
        .expect("pending PNG project must be written");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    assert_eq!(value["project"]["nodes"][0]["src"], json!(png_url));
    let loaded = read_project_file(&path).expect("fallback file must load");
    let pending = loaded
        .assets
        .get(&png_id)
        .expect("pending PNG asset must be reloaded");
    assert_eq!(pending.status, AssetStatus::Pending);
    assert_eq!(pending.avif_data_url, None);
    assert_eq!(pending.original_data_url, png_url);
    assert_eq!((pending.width, pending.height), (4, 3));

    let asset = assets.get_mut(&png_id).expect("PNG asset must exist");
    asset.avif_data_url = Some(avif_url.clone());
    asset.status = AssetStatus::Ready;
    write_project_file(&path, &project, &assets, None).expect("ready AVIF project must be written");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    assert_eq!(value["project"]["nodes"][0]["src"], json!(avif_url));

    // On reload only the AVIF bytes from `src` remain, so the asset ID is derived from them.
    let loaded = read_project_file(&path).expect("AVIF file must load");
    let expected_id = AssetId::from(format!("asset-{}", content_hash(&avif)));
    assert_eq!(loaded.project.locations[0].image, expected_id);
    let ready = loaded
        .assets
        .get(&expected_id)
        .expect("AVIF asset must be reloaded");
    assert_eq!(ready.status, AssetStatus::Ready);
    assert_eq!(ready.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!(ready.original_data_url, avif_url);
    assert_eq!((ready.width, ready.height), (16, 16));
    assert_eq!(ready.content_hash, content_hash(&avif));
}

#[test]
fn failed_write_preserves_existing_file_and_leaves_no_temp_files() {
    let (project, assets, viewport) = full_project();
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("atlas.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport))
        .expect("initial write must succeed");
    let original_bytes = fs::read(&path).expect("written file must be readable");

    let removed_id = project.locations[0].image.clone();
    let mut missing_assets = assets.clone();
    missing_assets.remove(&removed_id);
    let error = write_project_file(&path, &project, &missing_assets, Some(viewport))
        .expect_err("missing asset must fail");
    assert!(
        matches!(&error, LoadError::MissingAsset { location_id, asset_id } if location_id.as_str() == "loc-pass" && asset_id.as_str() == removed_id.as_str()),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("existing file must remain readable"),
        original_bytes,
        "failed write must not touch the existing file"
    );

    let mut bad_assets = assets.clone();
    bad_assets
        .get_mut(&removed_id)
        .expect("PNG asset must exist")
        .original_data_url = "data:image/png;base64,bm90IGEgcG5n".to_owned();
    let error = write_project_file(&path, &project, &bad_assets, Some(viewport))
        .expect_err("undecodable image must fail validation");
    assert!(
        matches!(&error, LoadError::ImageDecode { field, source: DecodeError::UnsupportedFormat(_) } if field.as_str() == "nodes[0].src"),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("existing file must remain readable"),
        original_bytes,
        "failed validation must not touch the existing file"
    );

    let mut bad_project = project.clone();
    bad_project.locations[0].group_id = Some(GroupId::from("grp-missing"));
    let error = write_project_file(&path, &bad_project, &assets, Some(viewport))
        .expect_err("invalid project must fail validation");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "nodes.groupId" && id == "grp-missing"),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("existing file must remain readable"),
        original_bytes,
        "failed structure validation must not touch the existing file"
    );

    let entries: Vec<String> = fs::read_dir(dir.path())
        .expect("temp dir must be readable")
        .map(|entry| {
            entry
                .expect("dir entry must be readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        entries,
        vec!["atlas.gridmap".to_owned()],
        "only the target file must remain in the directory"
    );
}

#[test]
fn read_project_file_reports_typed_errors() {
    let dir = tempdir().expect("temp dir must be created");

    let missing = dir.path().join("missing.gridmap");
    let error = read_project_file(&missing).expect_err("missing file must fail");
    assert!(
        matches!(&error, LoadError::IoRead { path, .. } if path == &missing),
        "{error:?}"
    );
    assert!(error.to_string().contains("прочитать"));

    let invalid_json = dir.path().join("invalid-json.gridmap");
    fs::write(&invalid_json, "{ not json").expect("test file must be writable");
    let error = read_project_file(&invalid_json).expect_err("malformed JSON must fail");
    assert!(matches!(&error, LoadError::Json(_)), "{error:?}");
    assert!(error.to_string().contains("JSON"));

    let (project, assets, viewport) = full_project();
    let valid_path = dir.path().join("valid.gridmap");
    write_project_file(&valid_path, &project, &assets, Some(viewport))
        .expect("valid project must be written");
    let text = fs::read_to_string(&valid_path).expect("valid file must be readable");

    let wrong_format = text.replace("\"gridmap-helper/project\"", "\"other/project\"");
    let path = dir.path().join("wrong-format.gridmap");
    fs::write(&path, wrong_format).expect("test file must be writable");
    let error = read_project_file(&path).expect_err("wrong format must fail");
    assert!(
        matches!(&error, LoadError::UnsupportedFormat { found, .. } if found == "other/project"),
        "{error:?}"
    );

    let wrong_version = text.replace("\"version\": 1", "\"version\": 2");
    let path = dir.path().join("wrong-version.gridmap");
    fs::write(&path, wrong_version).expect("test file must be writable");
    let error = read_project_file(&path).expect_err("wrong version must fail");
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

    let bad_shape = text.replace("\"shape\": \"flex\"", "\"shape\": \"zigzag\"");
    let path = dir.path().join("bad-shape.gridmap");
    fs::write(&path, bad_shape).expect("test file must be writable");
    let error = read_project_file(&path).expect_err("invalid shape must fail at JSON parsing");
    assert!(matches!(&error, LoadError::Json(_)), "{error:?}");

    let (project, mut broken_assets, viewport) = full_project();
    let png_id = project.locations[0].image.clone();
    broken_assets
        .get_mut(&png_id)
        .expect("PNG asset must exist")
        .original_data_url = "data:image/png;base64,bm90IGEgcG5n".to_owned();
    // write_project_file would reject this, so serialize the DTO directly.
    let bad_image_dto = ProjectFile::from_domain(&project, &broken_assets, Some(viewport))
        .expect("DTO construction itself must succeed");
    let path = dir.path().join("bad-image.gridmap");
    fs::write(
        &path,
        serde_json::to_string_pretty(&bad_image_dto).expect("DTO must serialize"),
    )
    .expect("test file must be writable");
    let error = read_project_file(&path).expect_err("corrupt embedded image must fail");
    assert!(
        matches!(&error, LoadError::ImageDecode { field, .. } if field.as_str() == "nodes[0].src"),
        "{error:?}"
    );

    let dir_error = read_project_file(dir.path()).expect_err("directory path must fail");
    assert!(
        matches!(&dir_error, LoadError::IoRead { .. }),
        "{dir_error:?}"
    );
}

#[test]
fn write_project_file_reports_invalid_path_and_io_errors() {
    let (project, assets, viewport) = full_project();
    let error = write_project_file("", &project, &assets, Some(viewport))
        .expect_err("empty path must be rejected");
    assert!(
        matches!(&error, LoadError::InvalidPath(path) if path.as_os_str().is_empty()),
        "{error:?}"
    );
    assert!(error.to_string().contains("путь") || error.to_string().contains("пути"));

    let dir = tempdir().expect("temp dir must be created");
    let nested = dir.path().join("missing-subdir").join("atlas.gridmap");
    let error = write_project_file(&nested, &project, &assets, Some(viewport))
        .expect_err("missing parent directory must fail");
    assert!(
        matches!(&error, LoadError::IoWrite { path, .. } if path == &nested),
        "{error:?}"
    );
    assert!(error.to_string().contains("записать"));
    assert!(!nested.exists());
}

#[test]
fn note_resize_roundtrip_persists_width_height_and_legacy_file_without_fields_uses_defaults() {
    let (mut project, assets, viewport) = full_project();
    let resized_id = project.notes[0].id.clone();
    project.notes[0].width = 360.0;
    project.notes[0].height = Some(240.0);
    let default_id = project.notes[1].id.clone();
    assert_eq!(project.notes[1].width, NOTE_DEFAULT_WIDTH);
    assert_eq!(project.notes[1].height, None);
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("note-size.gridmap");

    write_project_file(&path, &project, &assets, Some(viewport)).expect("resized note must write");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    let notes = value["project"]["notes"]
        .as_array()
        .expect("notes must be an array");
    let saved_resized = notes
        .iter()
        .find(|note| note["id"] == json!(resized_id.as_str()))
        .expect("resized note must be serialized");
    assert_eq!(saved_resized["width"], json!(360.0));
    assert_eq!(saved_resized["height"], json!(240.0));
    let saved_default = notes
        .iter()
        .find(|note| note["id"] == json!(default_id.as_str()))
        .expect("default note must be serialized");
    assert!(
        saved_default.get("width").is_none(),
        "default width must not be written: {saved_default}"
    );
    assert!(
        saved_default.get("height").is_none(),
        "auto height must not be written: {saved_default}"
    );

    let loaded = read_project_file(&path).expect("written resized project must load");
    assert_eq!(loaded.project, project);
    let loaded_resized = loaded
        .project
        .notes
        .iter()
        .find(|note| note.id == resized_id)
        .expect("resized note must be loaded");
    assert_eq!(loaded_resized.width, 360.0);
    assert_eq!(loaded_resized.height, Some(240.0));
    let loaded_default = loaded
        .project
        .notes
        .iter()
        .find(|note| note.id == default_id)
        .expect("default note must be loaded");
    assert_eq!(loaded_default.width, NOTE_DEFAULT_WIDTH);
    assert_eq!(loaded_default.height, None);

    // Файл старого формата: у заметок удалены поля width/height — валиден, дефолты.
    let mut legacy_value = value.clone();
    for note in legacy_value["project"]["notes"]
        .as_array_mut()
        .expect("notes array")
    {
        note.as_object_mut().expect("note object").remove("width");
        note.as_object_mut().expect("note object").remove("height");
    }
    let legacy_path = dir.path().join("legacy-no-note-size.gridmap");
    fs::write(
        &legacy_path,
        serde_json::to_string_pretty(&legacy_value).expect("legacy JSON must serialize"),
    )
    .expect("legacy file must be writable");
    let legacy_loaded =
        read_project_file(&legacy_path).expect("legacy file without note size must load");
    for note in &legacy_loaded.project.notes {
        assert_eq!(
            note.width,
            NOTE_DEFAULT_WIDTH,
            "legacy note {} must default to NOTE_DEFAULT_WIDTH",
            note.id.as_str()
        );
        assert_eq!(
            note.height,
            None,
            "legacy note {} must have auto height",
            note.id.as_str()
        );
    }
}

#[test]
fn hidden_locked_and_group_parent_roundtrip_only_when_set() {
    let (mut project, assets, viewport) = full_project();
    project.locations[0].hidden = true;
    project.locations[0].locked = true;
    // loc-harbor остаётся с дефолтами false/false.
    project.paths[0].hidden = true;
    project.paths[0].locked = true;
    project.notes[0].hidden = true;
    project.notes[0].locked = true;
    // note-free остаётся с дефолтами false/false.
    project.groups.push(Group {
        id: GroupId::from("grp-child"),
        name: "Дочерняя группа".to_owned(),
        color: GroupColor::Sky,
        parent_id: Some(GroupId::from("grp-north")),
        hidden: true,
        locked: true,
    });
    project.groups.push(Group {
        id: GroupId::from("grp-grand"),
        name: "Внучатая группа".to_owned(),
        color: GroupColor::Violet,
        parent_id: Some(GroupId::from("grp-child")),
        hidden: false,
        locked: true,
    });

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("new-fields.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport))
        .expect("project with new fields must write");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    let project_json = &value["project"];

    // Установленные значения записаны под camelCase-именами.
    assert_eq!(project_json["nodes"][0]["hidden"], json!(true));
    assert_eq!(project_json["nodes"][0]["locked"], json!(true));
    assert_eq!(project_json["roads"][0]["hidden"], json!(true));
    assert_eq!(project_json["roads"][0]["locked"], json!(true));
    assert_eq!(project_json["notes"][0]["hidden"], json!(true));
    assert_eq!(project_json["notes"][0]["locked"], json!(true));
    let groups = project_json["groups"]
        .as_array()
        .expect("groups must be an array");
    assert_eq!(groups.len(), 3);
    assert!(groups[0].get("parentId").is_none());
    assert!(groups[0].get("hidden").is_none());
    assert!(groups[0].get("locked").is_none());
    assert_eq!(groups[1]["parentId"], json!("grp-north"));
    assert_eq!(groups[1]["hidden"], json!(true));
    assert_eq!(groups[1]["locked"], json!(true));
    assert!(
        groups[1].get("parent_id").is_none(),
        "Rust field name parent_id must not leak"
    );
    assert_eq!(groups[2]["parentId"], json!("grp-child"));
    assert!(
        groups[2].get("hidden").is_none(),
        "hidden=false must be omitted: {}",
        groups[2]
    );
    assert_eq!(groups[2]["locked"], json!(true));

    // Дефолтные сущности не получают новых ключей.
    assert!(project_json["nodes"][1].get("hidden").is_none());
    assert!(project_json["nodes"][1].get("locked").is_none());
    assert!(project_json["notes"][1].get("hidden").is_none());
    assert!(project_json["notes"][1].get("locked").is_none());

    let loaded = read_project_file(&path).expect("project with new fields must load");
    assert_eq!(
        loaded.project, project,
        "all new fields must survive file roundtrip"
    );
    assert!(loaded.project.locations[0].hidden && loaded.project.locations[0].locked);
    assert!(!loaded.project.locations[1].hidden && !loaded.project.locations[1].locked);
    assert!(loaded.project.paths[0].hidden && loaded.project.paths[0].locked);
    assert!(loaded.project.notes[0].hidden && loaded.project.notes[0].locked);
    assert!(!loaded.project.notes[1].hidden && !loaded.project.notes[1].locked);
    assert_eq!(loaded.project.groups.len(), 3);
    assert_eq!(
        loaded.project.groups[1].parent_id,
        Some(GroupId::from("grp-north"))
    );
    assert!(loaded.project.groups[1].hidden && loaded.project.groups[1].locked);
    assert_eq!(
        loaded.project.groups[2].parent_id,
        Some(GroupId::from("grp-child"))
    );
    assert!(!loaded.project.groups[2].hidden && loaded.project.groups[2].locked);
    assert_eq!(loaded.viewport, Some(viewport));
}

#[test]
fn legacy_file_without_new_fields_loads_defaults_and_rewrites_without_new_keys() {
    let (project, assets, viewport) = full_project();
    let dir = tempdir().expect("temp dir must be created");
    let modern_path = dir.path().join("modern.gridmap");
    write_project_file(&modern_path, &project, &assets, Some(viewport))
        .expect("modern baseline must write");
    let modern: Value = serde_json::from_str(
        &fs::read_to_string(&modern_path).expect("modern file must be readable"),
    )
    .expect("modern JSON must parse");

    // Удаляем все новые поля — получаем файл старого формата.
    let mut legacy_value = modern.clone();
    for collection in ["nodes", "roads", "notes", "groups"] {
        for entity in legacy_value["project"][collection]
            .as_array_mut()
            .unwrap_or_else(|| panic!("{collection} must be an array"))
        {
            let object = entity.as_object_mut().expect("entity must be an object");
            assert!(
                object.remove("hidden").is_none(),
                "baseline must not contain hidden yet"
            );
            assert!(
                object.remove("locked").is_none(),
                "baseline must not contain locked yet"
            );
            assert!(
                object.remove("parentId").is_none(),
                "baseline must not contain parentId yet"
            );
        }
    }
    let legacy_path = dir.path().join("legacy-stripped.gridmap");
    fs::write(
        &legacy_path,
        serde_json::to_string_pretty(&legacy_value).expect("legacy JSON must serialize"),
    )
    .expect("legacy file must be writable");

    let loaded = read_project_file(&legacy_path).expect("legacy file without new fields must load");
    assert_eq!(
        loaded.project, project,
        "missing new fields must default to false/None"
    );
    for location in &loaded.project.locations {
        assert!(!location.hidden && !location.locked);
    }
    for path in &loaded.project.paths {
        assert!(!path.hidden && !path.locked);
    }
    for note in &loaded.project.notes {
        assert!(!note.hidden && !note.locked);
    }
    for group in &loaded.project.groups {
        assert!(!group.hidden && !group.locked);
        assert_eq!(group.parent_id, None);
    }

    // Обратная запись старого файла не вносит новых ключей.
    let rewritten_path = dir.path().join("legacy-rewritten.gridmap");
    write_project_file(
        &rewritten_path,
        &loaded.project,
        &loaded.assets,
        loaded.viewport,
    )
    .expect("legacy project must rewrite");
    let rewritten: Value = serde_json::from_str(
        &fs::read_to_string(&rewritten_path).expect("rewritten file must be readable"),
    )
    .expect("rewritten JSON must parse");
    for collection in ["nodes", "roads", "notes", "groups"] {
        for entity in rewritten["project"][collection]
            .as_array()
            .expect("collection must be an array")
        {
            assert!(
                entity.get("hidden").is_none(),
                "default hidden must be omitted: {entity}"
            );
            assert!(
                entity.get("locked").is_none(),
                "default locked must be omitted: {entity}"
            );
            assert!(
                entity.get("parentId").is_none(),
                "default parentId must be omitted: {entity}"
            );
        }
    }
}

#[test]
fn parallel_and_reversed_paths_roundtrip_through_file() {
    let (mut project, assets, viewport) = full_project();
    let mut parallel = project.paths[0].clone();
    parallel.id = PathId::from("way-parallel");
    parallel.name = "Параллельный тракт".to_owned();
    parallel.duration = "1 час".to_owned();
    parallel.travel_hours = 1.0;
    project.paths.push(parallel);

    let mut reversed = project.paths[0].clone();
    reversed.id = PathId::from("way-reversed");
    reversed.from = project.paths[0].to.clone();
    reversed.to = project.paths[0].from.clone();
    reversed.name = "Обратный тракт".to_owned();
    project.paths.push(reversed);

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("parallel.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport))
        .expect("parallel and reversed paths must be writable");
    let loaded = read_project_file(&path).expect("parallel and reversed paths must load");
    assert_eq!(loaded.project, project);
    assert_eq!(loaded.project.paths.len(), 3);
    assert_eq!(loaded.project.paths[0].from, loaded.project.paths[1].from);
    assert_eq!(loaded.project.paths[0].to, loaded.project.paths[1].to);
    assert_eq!(loaded.project.paths[2].from, loaded.project.paths[0].to);
    assert_eq!(loaded.project.paths[2].to, loaded.project.paths[0].from);
    let parallel = &loaded.project.paths[1];
    assert_eq!(parallel.id, PathId::from("way-parallel"));
    assert_eq!(parallel.travel_hours, 1.0);
}

#[test]
fn invalid_group_tree_is_rejected_on_write_and_read() {
    let (project, assets, viewport) = full_project();
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("group-tree.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport)).expect("baseline must write");
    let original_bytes = fs::read(&path).expect("baseline must be readable");

    // Самородитель: запись отклоняется, файл не меняется.
    let mut self_parent = project.clone();
    self_parent.groups[0].parent_id = Some(self_parent.groups[0].id.clone());
    let error = write_project_file(&path, &self_parent, &assets, Some(viewport))
        .expect_err("self-parent group must be rejected on write");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { group, reason } if group == "grp-north" && reason.contains("сам")),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("file must stay readable"),
        original_bytes
    );

    // Цикл: запись отклоняется, файл не меняется.
    let mut cyclic = project.clone();
    cyclic.groups.push(Group {
        id: GroupId::from("grp-child"),
        name: "Дочерняя".to_owned(),
        color: GroupColor::Mint,
        parent_id: Some(GroupId::from("grp-north")),
        hidden: false,
        locked: false,
    });
    cyclic.groups[0].parent_id = Some(GroupId::from("grp-child"));
    let error = write_project_file(&path, &cyclic, &assets, Some(viewport))
        .expect_err("cyclic group tree must be rejected on write");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { reason, .. } if reason.contains("цикл")),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("file must stay readable"),
        original_bytes
    );

    // Несуществующий parentId: запись отклоняется, файл не меняется.
    let mut missing_parent = project.clone();
    missing_parent.groups[0].parent_id = Some(GroupId::from("grp-missing"));
    let error = write_project_file(&path, &missing_parent, &assets, Some(viewport))
        .expect_err("unknown parent must be rejected on write");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "groups.parentId" && id == "grp-missing"),
        "{error:?}"
    );
    assert_eq!(
        fs::read(&path).expect("file must stay readable"),
        original_bytes
    );

    // Чтение файла с самородителем/циклом отклоняется с InvalidGroupParent.
    for (label, broken, reason) in [("self", &self_parent, "сам"), ("cycle", &cyclic, "цикл")]
    {
        let dto = ProjectFile::from_domain(broken, &assets, Some(viewport))
            .expect("DTO construction must succeed before validation");
        let broken_path = dir.path().join(format!("broken-{label}.gridmap"));
        fs::write(
            &broken_path,
            serde_json::to_string_pretty(&dto).expect("broken DTO must serialize"),
        )
        .expect("broken file must be writable");
        let error = read_project_file(&broken_path)
            .expect_err("invalid group parent must be rejected on read");
        assert!(
            matches!(&error, LoadError::InvalidGroupParent { reason: actual, .. } if actual.contains(reason)),
            "{label}: {error:?}"
        );
    }

    // Чтение файла с несуществующим родителем отклоняется с UnknownReference.
    let dto = ProjectFile::from_domain(&missing_parent, &assets, Some(viewport))
        .expect("DTO construction must succeed before validation");
    let missing_path = dir.path().join("broken-missing-parent.gridmap");
    fs::write(
        &missing_path,
        serde_json::to_string_pretty(&dto).expect("broken DTO must serialize"),
    )
    .expect("broken file must be writable");
    let error = read_project_file(&missing_path)
        .expect_err("unknown group parent must be rejected on read");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "groups.parentId" && id == "grp-missing"),
        "{error:?}"
    );
}

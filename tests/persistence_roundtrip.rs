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
                        size: None,
                    },
                    Anchor {
                        id: AnchorId::from("pin-pass-view"),
                        name: "Смотровая площадка".to_owned(),
                        u: 0.64,
                        v: 0.8,
                        size: None,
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
                    size: None,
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
                attachment: Some(NoteAttachment::Location {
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
        "\"size\"",
        "\"offsetX\"",
        "\"offsetY\"",
    ] {
        assert!(
            !raw.contains(legacy_marker),
            "fixture must remain a legacy v1 file without {legacy_marker}"
        );
    }

    let fixture_bytes = fs::read(&path).expect("legacy fixture must be readable");
    let loaded = read_project_file(&path).expect("legacy layout fixture must load");
    assert_eq!(loaded.format, FileFormat::V1Json);
    assert_eq!(
        fs::read(&path).expect("legacy fixture must remain readable"),
        fixture_bytes,
        "reading a legacy v1 file must not modify it"
    );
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
    for location in &loaded.project.locations {
        for anchor in &location.anchors {
            assert_eq!(
                anchor.size, None,
                "legacy fixture anchor {} must default size=None",
                anchor.id
            );
        }
    }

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
    write_project_file(
        &path,
        &loaded.project,
        &loaded.assets,
        loaded.viewport,
        FileFormat::V1Json,
    )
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
    assert!(
        value["project"]["notes"][0].get("attachU").is_none(),
        "zero attachU must be omitted from legacy rewrite"
    );
    assert!(
        value["project"]["notes"][0].get("attachV").is_none(),
        "zero attachV must be omitted from legacy rewrite"
    );
    assert!(value["project"]["notes"][0].get("offsetX").is_none());
    assert!(value["project"]["notes"][0].get("offsetY").is_none());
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
    for node in value["project"]["nodes"]
        .as_array()
        .expect("legacy nodes must be an array")
    {
        for anchor in node["anchors"]
            .as_array()
            .expect("legacy anchors must be an array")
        {
            assert!(
                anchor.get("size").is_none(),
                "legacy default anchor size must not be written back: {anchor}"
            );
        }
    }

    let reread = read_project_file(&path).expect("written legacy project must load again");
    assert_eq!(reread.format, FileFormat::V1Json);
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
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("full project must be written");
    let after = Utc::now();

    let text = fs::read_to_string(&path).expect("written file must be readable");
    assert!(text.ends_with('\n'), "written JSON must end with a newline");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    assert_eq!(value["format"], json!(FORMAT_ID));
    assert_eq!(value["version"], json!(FORMAT_VERSION_V1));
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
    for node in value["project"]["nodes"]
        .as_array()
        .expect("full nodes must be an array")
    {
        for anchor in node["anchors"]
            .as_array()
            .expect("full anchors must be an array")
        {
            assert!(
                anchor.get("size").is_none(),
                "default anchor size must be omitted from JSON: {anchor}"
            );
        }
    }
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
        attached.get("offsetX").is_none(),
        "Location target must not write offsetX: {attached}"
    );
    assert!(
        attached.get("offsetY").is_none(),
        "Location target must not write offsetY: {attached}"
    );
    assert!(
        attached.get("attachment").is_none(),
        "wire format uses flat attachedTo/attachU/attachV"
    );
    assert!(attached.get("attached_to").is_none());
    let free = &value["project"]["notes"][1];
    assert_eq!(free["id"], json!("note-free"));
    assert_eq!(free["tone"], json!("wine"));
    assert_eq!(free["attachedTo"], Value::Null);
    assert!(
        free.get("attachU").is_none(),
        "zero attachU must be omitted: {free}"
    );
    assert!(
        free.get("attachV").is_none(),
        "zero attachV must be omitted: {free}"
    );
    assert!(free.get("offsetX").is_none());
    assert!(free.get("offsetY").is_none());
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
    assert_eq!(loaded.format, FileFormat::V1Json);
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

    write_project_file(&path, &project, &assets, None, FileFormat::V1Json)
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
    write_project_file(&path, &project, &assets, None, FileFormat::V1Json)
        .expect("ready AVIF project must be written");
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
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("initial write must succeed");
    let original_bytes = fs::read(&path).expect("written file must be readable");

    let removed_id = project.locations[0].image.clone();
    let mut missing_assets = assets.clone();
    missing_assets.remove(&removed_id);
    let error = write_project_file(
        &path,
        &project,
        &missing_assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
    let error = write_project_file(
        &path,
        &project,
        &bad_assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
    let error = write_project_file(
        &path,
        &bad_project,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
    write_project_file(
        &valid_path,
        &project,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
    let error = write_project_file("", &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect_err("empty path must be rejected");
    assert!(
        matches!(&error, LoadError::InvalidPath(path) if path.as_os_str().is_empty()),
        "{error:?}"
    );
    assert!(error.to_string().contains("путь") || error.to_string().contains("пути"));

    let dir = tempdir().expect("temp dir must be created");
    let nested = dir.path().join("missing-subdir").join("atlas.gridmap");
    let error = write_project_file(
        &nested,
        &project,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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

    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("resized note must write");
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
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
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
    write_project_file(
        &modern_path,
        &project,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
        FileFormat::V1Json,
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
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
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
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("baseline must write");
    let original_bytes = fs::read(&path).expect("baseline must be readable");

    // Самородитель: запись отклоняется, файл не меняется.
    let mut self_parent = project.clone();
    self_parent.groups[0].parent_id = Some(self_parent.groups[0].id.clone());
    let error = write_project_file(
        &path,
        &self_parent,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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
    let error = write_project_file(&path, &cyclic, &assets, Some(viewport), FileFormat::V1Json)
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
    let error = write_project_file(
        &path,
        &missing_parent,
        &assets,
        Some(viewport),
        FileFormat::V1Json,
    )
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

fn note_with_attachment(id: &str, x: f32, y: f32, attachment: NoteAttachment) -> Note {
    Note {
        id: NoteId::from(id),
        x,
        y,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: id.to_owned(),
        text: String::new(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: Some(attachment),
        hidden: false,
        locked: false,
    }
}

#[test]
fn anchor_size_roundtrips_through_file_and_rejects_invalid_sizes() {
    let (mut project, assets, viewport) = full_project();
    project.locations[0].anchors[0].size = Some(MIN_ANCHOR_SIZE);
    project.locations[0].anchors[1].size = None;
    project.locations[1].anchors[0].size = Some(MAX_ANCHOR_SIZE);

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("anchor-size.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("anchors with custom sizes must write");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    let nodes = value["project"]["nodes"]
        .as_array()
        .expect("nodes must be an array");
    assert_eq!(nodes[0]["anchors"][0]["size"], json!(4.0_f32));
    assert!(
        nodes[0]["anchors"][1].get("size").is_none(),
        "anchor with size=None must omit size: {}",
        nodes[0]["anchors"][1]
    );
    assert_eq!(nodes[1]["anchors"][0]["size"], json!(32.0_f32));
    assert!(
        nodes[0]["anchors"][0].get("width").is_none(),
        "anchor wire format uses size, not width"
    );

    let loaded = read_project_file(&path).expect("written sized anchors must load");
    assert_eq!(
        loaded.project, project,
        "anchor sizes must survive file roundtrip"
    );
    assert_eq!(
        loaded.project.locations[0].anchors[0].size,
        Some(MIN_ANCHOR_SIZE)
    );
    assert_eq!(loaded.project.locations[0].anchors[1].size, None);
    assert_eq!(
        loaded.project.locations[1].anchors[0].size,
        Some(MAX_ANCHOR_SIZE)
    );

    // Невалидные размеры: запись отклоняется, существующий файл не меняется.
    let original_bytes = fs::read(&path).expect("written file must be readable");
    for bad in [MIN_ANCHOR_SIZE - 0.5, MAX_ANCHOR_SIZE + 0.5, 0.0] {
        let mut broken = project.clone();
        broken.locations[0].anchors[0].size = Some(bad);
        let error = write_project_file(&path, &broken, &assets, Some(viewport), FileFormat::V1Json)
            .expect_err("out-of-range anchor size must be rejected on write");
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == "anchors.size"),
            "size={bad}: {error:?}"
        );
        assert_eq!(
            fs::read(&path).expect("file must stay readable"),
            original_bytes,
            "failed write must preserve existing file"
        );
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut broken = project.clone();
        broken.locations[0].anchors[0].size = Some(bad);
        let error = write_project_file(&path, &broken, &assets, Some(viewport), FileFormat::V1Json)
            .expect_err("non-finite anchor size must be rejected on write");
        assert!(
            matches!(&error, LoadError::InvalidNumber { field, .. } if field.as_str() == "anchors.size"),
            "size={bad}: {error:?}"
        );
        assert_eq!(
            fs::read(&path).expect("file must stay readable"),
            original_bytes
        );
    }

    // Чтение файла с невалидным размером отклоняется.
    let mut broken_dto = ProjectFile::from_domain(&project, &assets, Some(viewport))
        .expect("DTO construction must succeed before validation");
    broken_dto.project.nodes[0].anchors[0].size = Some(MAX_ANCHOR_SIZE + 1.0);
    let broken_path = dir.path().join("broken-anchor-size.gridmap");
    fs::write(
        &broken_path,
        serde_json::to_string_pretty(&broken_dto).expect("broken DTO must serialize"),
    )
    .expect("broken file must be writable");
    let error = read_project_file(&broken_path)
        .expect_err("out-of-range anchor size must be rejected on read");
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == "anchors.size"),
        "{error:?}"
    );

    // Старый файл без полей size читается с None и переписывается без size.
    let (baseline_project, baseline_assets, baseline_viewport) = full_project();
    let baseline_path = dir.path().join("baseline-size.gridmap");
    write_project_file(
        &baseline_path,
        &baseline_project,
        &baseline_assets,
        Some(baseline_viewport),
        FileFormat::V1Json,
    )
    .expect("baseline must write");
    let baseline_text = fs::read_to_string(&baseline_path).expect("baseline must be readable");
    let mut legacy_value: Value = serde_json::from_str(&baseline_text).expect("baseline JSON");
    for node in legacy_value["project"]["nodes"]
        .as_array_mut()
        .expect("nodes array")
    {
        let anchors = node
            .get_mut("anchors")
            .expect("node must contain anchors")
            .as_array_mut()
            .expect("anchors array");
        for anchor in anchors {
            assert!(
                anchor
                    .as_object_mut()
                    .expect("anchor object")
                    .remove("size")
                    .is_none(),
                "baseline without custom sizes must not contain size keys"
            );
        }
    }
    let legacy_path = dir.path().join("legacy-no-anchor-size.gridmap");
    fs::write(
        &legacy_path,
        serde_json::to_string_pretty(&legacy_value).expect("legacy JSON must serialize"),
    )
    .expect("legacy file must be writable");
    let legacy_loaded =
        read_project_file(&legacy_path).expect("legacy file without size must load");
    assert_eq!(legacy_loaded.project, baseline_project);
    for location in &legacy_loaded.project.locations {
        for anchor in &location.anchors {
            assert_eq!(anchor.size, None);
        }
    }
    let rewritten_path = dir.path().join("legacy-no-anchor-size-rewritten.gridmap");
    write_project_file(
        &rewritten_path,
        &legacy_loaded.project,
        &legacy_loaded.assets,
        legacy_loaded.viewport,
        FileFormat::V1Json,
    )
    .expect("legacy project must rewrite");
    let rewritten: Value = serde_json::from_str(
        &fs::read_to_string(&rewritten_path).expect("rewritten must be readable"),
    )
    .expect("rewritten JSON must parse");
    for node in rewritten["project"]["nodes"]
        .as_array()
        .expect("nodes array")
    {
        for anchor in node["anchors"].as_array().expect("anchors array") {
            assert!(
                anchor.get("size").is_none(),
                "default size must not be written back: {anchor}"
            );
        }
    }
}

#[test]
fn note_attachments_all_targets_roundtrip_through_file_and_legacy_location() {
    let (mut project, assets, viewport) = full_project();
    project.notes[1].attachment = Some(NoteAttachment::Anchor {
        anchor_id: AnchorId::from("pin-pass-north"),
        offset_x: 42.5,
        offset_y: -17.25,
    });
    project.notes.push(note_with_attachment(
        "note-path",
        10.0,
        20.0,
        NoteAttachment::Path {
            path_id: PathId::from("way-salt"),
        },
    ));
    project.notes.push(note_with_attachment(
        "note-group",
        -10.0,
        -20.0,
        NoteAttachment::Group {
            group_id: GroupId::from("grp-north"),
        },
    ));
    project.notes.push(note_with_attachment(
        "note-anchor-zero",
        0.0,
        0.0,
        NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-harbor-market"),
            offset_x: 0.0,
            offset_y: 0.0,
        },
    ));
    project.notes.push(note_with_attachment(
        "note-anchor-far",
        0.0,
        0.0,
        NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-pass-view"),
            offset_x: -5000.0,
            offset_y: 3000.0,
        },
    ));

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("note-targets.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("all attachment targets must write");
    let text = fs::read_to_string(&path).expect("written file must be readable");
    let value: Value = serde_json::from_str(&text).expect("written file must be valid JSON");
    let notes = value["project"]["notes"]
        .as_array()
        .expect("notes must be an array");
    let note_json = |id: &str| -> &Value {
        notes
            .iter()
            .find(|note| note["id"] == json!(id))
            .unwrap_or_else(|| panic!("note {id} must be serialized"))
    };

    let rumor = note_json("note-rumor");
    assert_eq!(rumor["attachedTo"], json!("loc-pass"));
    assert_eq!(rumor["attachU"], json!(0.25));
    assert_eq!(rumor["attachV"], json!(-1.5));
    assert!(rumor.get("offsetX").is_none());
    assert!(rumor.get("offsetY").is_none());

    let anchor_note = note_json("note-free");
    assert_eq!(anchor_note["attachedTo"], json!("pin-pass-north"));
    assert_eq!(anchor_note["offsetX"], json!(42.5_f32));
    assert_eq!(anchor_note["offsetY"], json!(-17.25_f32));
    assert!(anchor_note.get("attachU").is_none());
    assert!(anchor_note.get("attachV").is_none());

    let path_note = note_json("note-path");
    assert_eq!(path_note["attachedTo"], json!("way-salt"));
    for key in ["attachU", "attachV", "offsetX", "offsetY"] {
        assert!(
            path_note.get(key).is_none(),
            "Path target must omit {key}: {path_note}"
        );
    }
    let group_note = note_json("note-group");
    assert_eq!(group_note["attachedTo"], json!("grp-north"));
    for key in ["attachU", "attachV", "offsetX", "offsetY"] {
        assert!(
            group_note.get(key).is_none(),
            "Group target must omit {key}: {group_note}"
        );
    }
    let zero_anchor = note_json("note-anchor-zero");
    assert_eq!(zero_anchor["attachedTo"], json!("pin-harbor-market"));
    for key in ["attachU", "attachV", "offsetX", "offsetY"] {
        assert!(
            zero_anchor.get(key).is_none(),
            "zero anchor offsets must omit {key}: {zero_anchor}"
        );
    }
    let far_anchor = note_json("note-anchor-far");
    assert_eq!(far_anchor["attachedTo"], json!("pin-pass-view"));
    assert_eq!(far_anchor["offsetX"], json!(-5000.0_f32));
    assert_eq!(far_anchor["offsetY"], json!(3000.0_f32));

    let loaded = read_project_file(&path).expect("all attachment targets must load");
    assert_eq!(
        loaded.project, project,
        "all attachment targets must survive file roundtrip"
    );
    assert_eq!(
        loaded.project.notes[0].attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: 0.25,
            v: -1.5,
        })
    );
    assert_eq!(
        loaded.project.notes[1].attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-pass-north"),
            offset_x: 42.5,
            offset_y: -17.25,
        })
    );
    assert_eq!(
        loaded.project.notes[2].attachment,
        Some(NoteAttachment::Path {
            path_id: PathId::from("way-salt"),
        })
    );
    assert_eq!(
        loaded.project.notes[3].attachment,
        Some(NoteAttachment::Group {
            group_id: GroupId::from("grp-north"),
        })
    );
    assert_eq!(
        loaded.project.notes[4].attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-harbor-market"),
            offset_x: 0.0,
            offset_y: 0.0,
        })
    );

    // Нулевая привязка к локации: attachedTo пишется, нулевые attachU/V опускаются.
    let (mut zero_project, zero_assets, zero_viewport) = full_project();
    zero_project.notes[1].attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-pass"),
        u: 0.0,
        v: 0.0,
    });
    let zero_path = dir.path().join("zero-location-attachment.gridmap");
    write_project_file(
        &zero_path,
        &zero_project,
        &zero_assets,
        Some(zero_viewport),
        FileFormat::V1Json,
    )
    .expect("zero location attachment must write");
    let zero_value: Value =
        serde_json::from_str(&fs::read_to_string(&zero_path).expect("zero file must be readable"))
            .expect("zero JSON must parse");
    let zero_notes = zero_value["project"]["notes"]
        .as_array()
        .expect("notes must be an array");
    let zero_note = zero_notes
        .iter()
        .find(|note| note["id"] == json!("note-free"))
        .expect("note-free must be serialized");
    assert_eq!(zero_note["attachedTo"], json!("loc-pass"));
    assert!(zero_note.get("attachU").is_none());
    assert!(zero_note.get("attachV").is_none());
    assert!(zero_note.get("offsetX").is_none());
    assert!(zero_note.get("offsetY").is_none());
    let zero_loaded = read_project_file(&zero_path).expect("zero location attachment must load");
    assert_eq!(zero_loaded.project, zero_project);

    // Старый файл (attachedTo локации + attachU/V, без size/offset ключей):
    // читается как Location и переписывается с сохранением привязки.
    let legacy_dir = tempdir().expect("temp dir must be created");
    let legacy_source = legacy_dir.path().join("legacy-source.gridmap");
    let (legacy_project, legacy_assets, legacy_viewport) = full_project();
    write_project_file(
        &legacy_source,
        &legacy_project,
        &legacy_assets,
        Some(legacy_viewport),
        FileFormat::V1Json,
    )
    .expect("legacy source must write");
    let mut legacy_value: Value = serde_json::from_str(
        &fs::read_to_string(&legacy_source).expect("legacy source must be readable"),
    )
    .expect("legacy source JSON");
    for node in legacy_value["project"]["nodes"]
        .as_array_mut()
        .expect("nodes must be an array")
    {
        let anchors = node
            .get_mut("anchors")
            .expect("node must contain anchors")
            .as_array_mut()
            .expect("anchors must be an array");
        for anchor in anchors {
            anchor
                .as_object_mut()
                .expect("anchor must be an object")
                .remove("size");
        }
    }
    for note in legacy_value["project"]["notes"]
        .as_array_mut()
        .expect("notes must be an array")
    {
        let object = note.as_object_mut().expect("note must be an object");
        object.remove("offsetX");
        object.remove("offsetY");
    }
    let legacy_path = legacy_dir.path().join("legacy-location-attachment.gridmap");
    fs::write(
        &legacy_path,
        serde_json::to_string_pretty(&legacy_value).expect("legacy JSON must serialize"),
    )
    .expect("legacy file must be writable");
    let legacy_loaded =
        read_project_file(&legacy_path).expect("legacy location attachment must load");
    assert_eq!(legacy_loaded.project, legacy_project);
    assert_eq!(
        legacy_loaded.project.notes[0].attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u: 0.25,
            v: -1.5,
        })
    );
    let rewritten_path = legacy_dir.path().join("legacy-rewritten.gridmap");
    write_project_file(
        &rewritten_path,
        &legacy_loaded.project,
        &legacy_loaded.assets,
        legacy_loaded.viewport,
        FileFormat::V1Json,
    )
    .expect("legacy project must rewrite");
    let rewritten: Value = serde_json::from_str(
        &fs::read_to_string(&rewritten_path).expect("rewritten must be readable"),
    )
    .expect("rewritten JSON must parse");
    let rewritten_notes = rewritten["project"]["notes"]
        .as_array()
        .expect("notes must be an array");
    let rewritten_rumor = rewritten_notes
        .iter()
        .find(|note| note["id"] == json!("note-rumor"))
        .expect("note-rumor must be serialized");
    assert_eq!(rewritten_rumor["attachedTo"], json!("loc-pass"));
    assert_eq!(rewritten_rumor["attachU"], json!(0.25));
    assert_eq!(rewritten_rumor["attachV"], json!(-1.5));
    assert!(rewritten_rumor.get("offsetX").is_none());
    assert!(rewritten_rumor.get("offsetY").is_none());
    let rewritten_free = rewritten_notes
        .iter()
        .find(|note| note["id"] == json!("note-free"))
        .expect("note-free must be serialized");
    assert_eq!(rewritten_free["attachedTo"], Value::Null);
    for key in ["attachU", "attachV", "offsetX", "offsetY"] {
        assert!(
            rewritten_free.get(key).is_none(),
            "unattached note must omit {key}"
        );
    }
    let reread = read_project_file(&rewritten_path).expect("rewritten must load");
    assert_eq!(reread.project, legacy_project);
}

#[test]
fn invalid_note_attachment_targets_and_coordinates_are_rejected_on_write_and_read() {
    let (project, assets, viewport) = full_project();
    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("attachment-errors.gridmap");
    write_project_file(&path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("baseline must write");
    let original_bytes = fs::read(&path).expect("baseline must be readable");

    let missing_targets = [
        (
            "loc-missing",
            NoteAttachment::Location {
                location_id: LocationId::from("loc-missing"),
                u: 0.25,
                v: -1.5,
            },
        ),
        (
            "pin-missing",
            NoteAttachment::Anchor {
                anchor_id: AnchorId::from("pin-missing"),
                offset_x: 1.0,
                offset_y: 2.0,
            },
        ),
        (
            "way-missing",
            NoteAttachment::Path {
                path_id: PathId::from("way-missing"),
            },
        ),
        (
            "grp-missing",
            NoteAttachment::Group {
                group_id: GroupId::from("grp-missing"),
            },
        ),
    ];
    for (missing, attachment) in missing_targets {
        let mut broken = project.clone();
        broken.notes[0].attachment = Some(attachment);
        let error = write_project_file(&path, &broken, &assets, Some(viewport), FileFormat::V1Json)
            .expect_err("unknown attachment target must be rejected on write");
        assert!(
            matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == missing),
            "target {missing}: {error:?}"
        );
        assert_eq!(
            fs::read(&path).expect("file must stay readable"),
            original_bytes
        );
    }

    // Ссылка на заметку как на цель отклоняется при чтении файла.
    let mut broken_dto = ProjectFile::from_domain(&project, &assets, Some(viewport))
        .expect("DTO construction must succeed before validation");
    broken_dto.project.notes[0].attached_to = Some("note-rumor".to_owned());
    let note_target_path = dir.path().join("note-as-target.gridmap");
    fs::write(
        &note_target_path,
        serde_json::to_string_pretty(&broken_dto).expect("broken DTO must serialize"),
    )
    .expect("broken file must be writable");
    let error = read_project_file(&note_target_path)
        .expect_err("note id must not be accepted as an attachment target");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "note-rumor"),
        "{error:?}"
    );

    // Вторая заметка, ссылающаяся на ID первой заметки, тоже отклоняется.
    let mut broken_dto = ProjectFile::from_domain(&project, &assets, Some(viewport))
        .expect("DTO construction must succeed before validation");
    assert_eq!(broken_dto.project.notes.len(), 2);
    broken_dto.project.notes[1].attached_to = Some("note-rumor".to_owned());
    let other_note_path = dir.path().join("other-note-target.gridmap");
    fs::write(
        &other_note_path,
        serde_json::to_string_pretty(&broken_dto).expect("broken DTO must serialize"),
    )
    .expect("broken file must be writable");
    let error = read_project_file(&other_note_path)
        .expect_err("other note id must not be accepted as an attachment target");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "note-rumor"),
        "{error:?}"
    );

    // attachU/V вне диапазона отклоняются при записи и чтении.
    for (field, u, v) in [
        ("notes.attachU", MAX_ATTACH + 0.5, 0.0),
        ("notes.attachU", MIN_ATTACH - 0.5, 0.0),
        ("notes.attachV", 0.0, MAX_ATTACH + 0.5),
        ("notes.attachV", 0.0, MIN_ATTACH - 0.5),
    ] {
        let mut broken = project.clone();
        broken.notes[0].attachment = Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-pass"),
            u,
            v,
        });
        let error = write_project_file(&path, &broken, &assets, Some(viewport), FileFormat::V1Json)
            .expect_err("out-of-range attachment coordinates must be rejected on write");
        assert!(
            matches!(&error, LoadError::OutOfRange { field: actual, .. } if actual.as_str() == field),
            "u={u}, v={v}: {error:?}"
        );
        assert_eq!(
            fs::read(&path).expect("file must stay readable"),
            original_bytes
        );
    }
    let mut out_of_range_dto = ProjectFile::from_domain(&project, &assets, Some(viewport))
        .expect("DTO construction must succeed before validation");
    out_of_range_dto.project.notes[0].attach_u = MAX_ATTACH + 0.5;
    let out_of_range_path = dir.path().join("attach-u-range.gridmap");
    fs::write(
        &out_of_range_path,
        serde_json::to_string_pretty(&out_of_range_dto).expect("range DTO must serialize"),
    )
    .expect("broken file must be writable");
    let error = read_project_file(&out_of_range_path)
        .expect_err("out-of-range attachU must be rejected on read");
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field.as_str() == "notes.attachU"),
        "{error:?}"
    );

    // Нефинитные offsetX/offsetY отклоняются при записи, файл не меняется.
    for (field, x, y) in [
        ("notes.offsetX", f32::NAN, 0.0),
        ("notes.offsetX", f32::INFINITY, 0.0),
        ("notes.offsetX", f32::NEG_INFINITY, 0.0),
        ("notes.offsetY", 0.0, f32::NAN),
        ("notes.offsetY", 0.0, f32::INFINITY),
        ("notes.offsetY", 0.0, f32::NEG_INFINITY),
    ] {
        let mut broken = project.clone();
        broken.notes[0].attachment = Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-pass-north"),
            offset_x: x,
            offset_y: y,
        });
        let error = write_project_file(&path, &broken, &assets, Some(viewport), FileFormat::V1Json)
            .expect_err("non-finite attachment offsets must be rejected on write");
        assert!(
            matches!(&error, LoadError::InvalidNumber { field: actual, .. } if actual.as_str() == field),
            "offset_x={x}, offset_y={y}: {error:?}"
        );
        assert_eq!(
            fs::read(&path).expect("file must stay readable"),
            original_bytes
        );
    }
}

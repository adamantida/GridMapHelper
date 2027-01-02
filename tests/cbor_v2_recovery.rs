//! Регрессии recovery для `.gridmap` v2: снимки в формате вкладки, восстановление
//! v1/v2, старые манифесты, классификация corrupt/transient и коалесинг фонового
//! воркера при неизменившемся снимке и смене формата.

use std::fs;
use std::io;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Instant;

use ciborium::Value as CborValue;
use gridmap_helper::app::{
    AtlasTab, RECOVERY_INTERVAL, RecoveryError, RecoveryManager, TabId, TabSet,
    list_recovery_entries, list_recovery_entries_lazy, recovery_id, restore_tab_from_entry,
    write_recovery_snapshot,
};
use gridmap_helper::assets::{AssetStore, DecodeError, encode_data_url, insert_image_from_bytes};
use gridmap_helper::geometry::Camera;
use gridmap_helper::model::*;
use gridmap_helper::persistence::{
    FORMAT_MAGIC, FileFormat, LoadError, read_project_file, write_project_file,
};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use tempfile::tempdir;

fn png_bytes() -> Vec<u8> {
    let image = RgbaImage::from_pixel(4, 3, Rgba([90, 170, 60, 255]));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}

fn recovery_project(title: &str) -> (Project, AssetStore) {
    let bytes = png_bytes();
    let url = encode_data_url("image/png", &bytes);
    let mut assets = AssetStore::default();
    let image = insert_image_from_bytes(&mut assets, &url, &bytes).expect("PNG asset");
    let project = Project {
        title: title.to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-recovery"),
            title: "Локация восстановления".to_owned(),
            description: "Описание.".to_owned(),
            image,
            x: 12.0,
            y: 34.0,
            width: 300.0,
            aspect: 4.0 / 3.0,
            anchors: vec![Anchor {
                id: AnchorId::from("pin-recovery"),
                name: "Вход".to_owned(),
                u: 0.25,
                v: 0.75,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: Vec::new(),
        notes: vec![Note {
            id: NoteId::from("note-recovery"),
            x: 50.0,
            y: 60.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Ink,
            title: "Заметка восстановления".to_owned(),
            text: "Текст.".to_owned(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            attachment: Some(NoteAttachment::Location {
                location_id: LocationId::from("loc-recovery"),
                u: 0.5,
                v: 0.5,
            }),
            hidden: false,
            locked: false,
        }],
        groups: Vec::new(),
    };
    (project, assets)
}

fn recovery_tab(
    tab_id: TabId,
    title: &str,
    format: FileFormat,
    source_path: Option<PathBuf>,
) -> AtlasTab {
    let (project, assets) = recovery_project(title);
    let mut tab = AtlasTab::with_project_format(tab_id, project, format);
    tab.assets = assets;
    tab.current_path = source_path;
    tab.camera = Camera::from_viewport(&Viewport {
        x: 123.0,
        y: -45.0,
        zoom: 1.25,
    });
    tab
}

fn cbor_map_get_mut<'a>(map: &'a mut [(CborValue, CborValue)], key: &str) -> &'a mut CborValue {
    map.iter_mut()
        .find(|(candidate, _)| matches!(candidate, CborValue::Text(text) if text == key))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("CBOR map must contain key «{key}»"))
}

fn assert_same_assets(restored: &AtlasTab, original: &AtlasTab) {
    assert_eq!(restored.assets.len(), original.assets.len());
    for location in &restored.project.locations {
        let restored_asset = restored
            .assets
            .get(&location.image)
            .expect("restored location must reference an available asset");
        let original_asset = original
            .assets
            .get(&location.image)
            .expect("original location asset");
        assert_eq!(restored_asset.content_hash, original_asset.content_hash);
        assert_eq!(
            restored_asset.original_data_url,
            original_asset.original_data_url
        );
        assert_eq!(
            (restored_asset.width, restored_asset.height),
            (original_asset.width, original_asset.height)
        );
        assert_eq!(restored_asset.status, original_asset.status);
        assert_eq!(restored_asset.avif_data_url, original_asset.avif_data_url);
    }
}

#[test]
fn recovery_snapshots_are_written_in_tab_format_and_restored_with_it() {
    let root = tempdir().expect("tempdir");
    let dir = root.path().join("recovery");
    let user_v1 = root.path().join("user-v1.gridmap");
    let user_v2 = root.path().join("user-v2.gridmap");
    fs::write(&user_v1, b"KEEP-V1-USER").expect("user v1 file");
    fs::write(&user_v2, b"KEEP-V2-USER").expect("user v2 file");
    let tab_v1 = recovery_tab(
        TabId::new(1),
        "Старый снимок",
        FileFormat::V1Json,
        Some(user_v1.clone()),
    );
    let tab_v2 = recovery_tab(
        TabId::new(2),
        "Новый снимок",
        FileFormat::V2Cbor,
        Some(user_v2.clone()),
    );

    let entry_v1 = write_recovery_snapshot(&dir, TabId::new(1), &tab_v1).expect("v1 snapshot");
    let entry_v2 = write_recovery_snapshot(&dir, TabId::new(2), &tab_v2).expect("v2 snapshot");
    assert_eq!(entry_v1.title, "Старый снимок");
    assert_eq!(entry_v2.title, "Новый снимок");
    assert_eq!(entry_v1.source_path, Some(user_v1.clone()));
    assert_eq!(entry_v2.source_path, Some(user_v2.clone()));

    // Snapshot bytes use tab.format.
    let v1_bytes = fs::read(&entry_v1.recovery_file).expect("v1 snapshot bytes");
    assert!(!v1_bytes.starts_with(FORMAT_MAGIC));
    assert!(v1_bytes.ends_with(b"\n"));
    assert!(
        String::from_utf8(v1_bytes.clone())
            .expect("v1 snapshot is JSON")
            .starts_with('{')
    );
    assert_eq!(
        read_project_file(&entry_v1.recovery_file)
            .expect("v1 snapshot reads")
            .format,
        FileFormat::V1Json
    );
    let v2_bytes = fs::read(&entry_v2.recovery_file).expect("v2 snapshot bytes");
    assert!(v2_bytes.starts_with(FORMAT_MAGIC));
    assert!(
        !v2_bytes
            .windows(b"data:".len())
            .any(|window| window == b"data:")
    );
    assert!(
        !v2_bytes
            .windows(b"base64".len())
            .any(|window| window == b"base64")
    );
    let v2_file = read_project_file(&entry_v2.recovery_file).expect("v2 snapshot reads");
    assert_eq!(v2_file.format, FileFormat::V2Cbor);
    assert_eq!(v2_file.project, tab_v2.project);
    assert_eq!(v2_file.viewport, Some(tab_v2.camera.to_viewport()));

    // Manifests keep the old field set with no new format fields.
    for entry in [&entry_v1, &entry_v2] {
        let manifest_path = dir.join(format!("{}.recovery.json", entry.id));
        let manifest_text = fs::read_to_string(&manifest_path).expect("manifest readable");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_text).expect("manifest JSON");
        let mut keys: Vec<&str> = manifest
            .as_object()
            .expect("manifest object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["id", "recoveryFile", "savedAt", "sourcePath", "title"],
            "recovery manifest must not add format/version fields"
        );
        assert!(!manifest_text.contains("format"));
        assert!(!manifest_text.contains("version"));
        assert_eq!(manifest["id"], serde_json::json!(entry.id));
        assert_eq!(
            manifest["recoveryFile"],
            serde_json::json!(format!("{}.gridmap", entry.id))
        );
        assert_eq!(manifest["title"], serde_json::json!(entry.title));
        assert_eq!(manifest["savedAt"], serde_json::json!(entry.saved_at));
    }

    // Both list variants and both RecoveryManager views see v1 and v2 snapshots.
    let mut listed = list_recovery_entries(&dir);
    listed.sort_by(|left, right| left.id.cmp(&right.id));
    let mut expected = vec![entry_v1.clone(), entry_v2.clone()];
    expected.sort_by(|left, right| left.id.cmp(&right.id));
    assert_eq!(listed, expected);
    let mut lazy = list_recovery_entries_lazy(&dir);
    lazy.sort_by(|left, right| left.id.cmp(&right.id));
    assert_eq!(lazy, expected);
    let manager = RecoveryManager::new(&dir);
    let mut manager_listed = manager.list();
    manager_listed.sort_by(|left, right| left.id.cmp(&right.id));
    assert_eq!(manager_listed, expected);
    let mut manager_lazy = manager.list_lazy();
    manager_lazy.sort_by(|left, right| left.id.cmp(&right.id));
    assert_eq!(manager_lazy, expected);

    // Restore each snapshot with its own format; user files stay untouched.
    let restored_v1 = restore_tab_from_entry(&entry_v1).expect("v1 restore");
    assert_eq!(restored_v1.format, FileFormat::V1Json);
    assert_eq!(restored_v1.project, tab_v1.project);
    assert_eq!(restored_v1.current_path, Some(user_v1.clone()));
    assert_eq!(
        restored_v1.camera.to_viewport(),
        tab_v1.camera.to_viewport()
    );
    assert!(restored_v1.dirty());
    assert_eq!(restored_v1.history.undo_len(), 0);
    assert_same_assets(&restored_v1, &tab_v1);

    let restored_v2 = restore_tab_from_entry(&entry_v2).expect("v2 restore");
    assert_eq!(restored_v2.format, FileFormat::V2Cbor);
    assert_eq!(restored_v2.project, tab_v2.project);
    assert_eq!(restored_v2.current_path, Some(user_v2.clone()));
    assert_eq!(
        restored_v2.camera.to_viewport(),
        tab_v2.camera.to_viewport()
    );
    assert!(restored_v2.dirty());
    assert_eq!(restored_v2.history.undo_len(), 0);
    assert_same_assets(&restored_v2, &tab_v2);

    assert_eq!(
        fs::read(&user_v1).expect("user v1 readable"),
        b"KEEP-V1-USER"
    );
    assert_eq!(
        fs::read(&user_v2).expect("user v2 readable"),
        b"KEEP-V2-USER"
    );
    assert!(!user_v1.with_extension("gridmap.tmp").exists());
    assert_eq!(
        list_recovery_entries(&dir).len(),
        2,
        "restore does not delete snapshots"
    );
}

#[test]
fn old_manifest_without_new_fields_lists_and_restores_v1_and_v2_snapshots() {
    let root = tempdir().expect("tempdir");
    let dir = root.path().join("recovery");
    fs::create_dir_all(&dir).expect("recovery dir");
    let official_saved_at = "2027-01-01T00:00:00Z";

    // Legacy manifest without sourcePath beside a v1 JSON snapshot.
    let (project_v1, assets_v1) = recovery_project("Старый манифест v1");
    let viewport = Some(Viewport {
        x: 5.0,
        y: 6.0,
        zoom: 1.5,
    });
    let id_v1 = "legacy-v1-without-source";
    write_project_file(
        dir.join(format!("{id_v1}.gridmap")),
        &project_v1,
        &assets_v1,
        viewport,
        FileFormat::V1Json,
    )
    .expect("v1 snapshot file");
    let manifest_v1 = serde_json::json!({
        "id": id_v1,
        "title": "Старый манифест v1",
        "savedAt": official_saved_at,
        "recoveryFile": format!("{id_v1}.gridmap"),
    });
    fs::write(
        dir.join(format!("{id_v1}.recovery.json")),
        serde_json::to_string_pretty(&manifest_v1).expect("manifest JSON"),
    )
    .expect("legacy manifest v1");

    // Old manifest with sourcePath beside a v2 CBOR snapshot.
    let (project_v2, assets_v2) = recovery_project("Старый манифест v2");
    let source_v2 = root.path().join("old-user-file.gridmap");
    fs::write(&source_v2, b"KEEP-OLD-USER").expect("old user file");
    let id_v2 = "legacy-v2-with-source";
    write_project_file(
        dir.join(format!("{id_v2}.gridmap")),
        &project_v2,
        &assets_v2,
        viewport,
        FileFormat::V2Cbor,
    )
    .expect("v2 snapshot file");
    let manifest_v2 = serde_json::json!({
        "id": id_v2,
        "title": "Старый манифест v2",
        "sourcePath": source_v2.display().to_string(),
        "savedAt": "2027-01-02T00:00:00Z",
        "recoveryFile": format!("{id_v2}.gridmap"),
    });
    fs::write(
        dir.join(format!("{id_v2}.recovery.json")),
        serde_json::to_string_pretty(&manifest_v2).expect("manifest JSON"),
    )
    .expect("legacy manifest v2");

    let lazy = list_recovery_entries_lazy(&dir);
    assert_eq!(lazy.len(), 2, "lazy list must see both legacy manifests");
    let listed = list_recovery_entries(&dir);
    assert_eq!(listed.len(), 2, "full list must see both legacy manifests");

    let entry_v1 = listed
        .iter()
        .find(|entry| entry.id == id_v1)
        .expect("v1 entry listed");
    assert_eq!(entry_v1.source_path, None);
    let restored_v1 = restore_tab_from_entry(entry_v1).expect("legacy v1 restore");
    assert_eq!(restored_v1.format, FileFormat::V1Json);
    assert_eq!(restored_v1.project, project_v1);
    assert_eq!(restored_v1.current_path, None);
    assert_eq!(
        restored_v1.camera.to_viewport(),
        Viewport {
            x: 5.0,
            y: 6.0,
            zoom: 1.5
        }
    );
    assert!(restored_v1.dirty());

    let entry_v2 = listed
        .iter()
        .find(|entry| entry.id == id_v2)
        .expect("v2 entry listed");
    assert_eq!(entry_v2.source_path, Some(source_v2.clone()));
    let restored_v2 = restore_tab_from_entry(entry_v2).expect("legacy v2 restore");
    assert_eq!(restored_v2.format, FileFormat::V2Cbor);
    assert_eq!(restored_v2.project, project_v2);
    assert_eq!(restored_v2.current_path, Some(source_v2.clone()));
    assert_eq!(
        restored_v2.camera.to_viewport(),
        Viewport {
            x: 5.0,
            y: 6.0,
            zoom: 1.5
        }
    );
    assert!(restored_v2.dirty());
    assert_eq!(
        fs::read(&source_v2).expect("user file readable"),
        b"KEEP-OLD-USER"
    );
    assert!(
        fs::read(dir.join(format!("{id_v2}.gridmap")))
            .expect("v2 snapshot")
            .starts_with(FORMAT_MAGIC)
    );
}

#[test]
fn corrupt_cbor_and_asset_snapshots_are_corrupt_not_transient() {
    let root = tempdir().expect("tempdir");
    let dir = root.path().join("recovery-cbor");
    let tab = recovery_tab(TabId::new(1), "Битый CBOR", FileFormat::V2Cbor, None);
    let entry = write_recovery_snapshot(&dir, TabId::new(1), &tab).expect("v2 snapshot");
    let valid_bytes = fs::read(&entry.recovery_file).expect("valid snapshot bytes");
    assert!(valid_bytes.starts_with(FORMAT_MAGIC));

    // Truncated CBOR after the magic is a corrupt snapshot, not a transient I/O error.
    let truncated = valid_bytes[..FORMAT_MAGIC.len() + 2].to_vec();
    fs::write(&entry.recovery_file, &truncated).expect("write truncated snapshot");
    let error = restore_tab_from_entry(&entry).expect_err("truncated snapshot must fail");
    assert!(
        matches!(&error, RecoveryError::Project(LoadError::CborDecode(_))),
        "expected CborDecode, got {error:?}"
    );
    assert!(
        !error.is_transient(),
        "corrupt CBOR must not be transient: {error:?}"
    );
    assert!(error.to_string().contains("CBOR"));
    let manifest = dir.join(format!("{}.recovery.json", entry.id));
    assert!(
        list_recovery_entries(&dir).is_empty(),
        "corrupt CBOR snapshot must be skipped"
    );
    assert!(
        !entry.recovery_file.exists(),
        "corrupt CBOR snapshot must be cleaned"
    );
    assert!(!manifest.exists(), "corrupt CBOR manifest must be cleaned");

    // A CBOR snapshot whose asset hash does not match its bytes is also corrupt.
    let dir_asset = root.path().join("recovery-asset");
    let entry_asset =
        write_recovery_snapshot(&dir_asset, TabId::new(2), &tab).expect("v2 asset snapshot");
    let bytes = fs::read(&entry_asset.recovery_file).expect("valid snapshot bytes");
    let payload = bytes
        .strip_prefix(FORMAT_MAGIC.as_slice())
        .expect("magic prefix");
    let mut reader = payload;
    let mut value: CborValue = ciborium::de::from_reader(&mut reader).expect("CBOR value");
    assert!(reader.is_empty());
    {
        let map = value.as_map_mut().expect("root map");
        let assets = cbor_map_get_mut(map, "assets")
            .as_array_mut()
            .expect("assets array");
        let asset = assets[0].as_map_mut().expect("asset map");
        *cbor_map_get_mut(asset, "sha256") = CborValue::Text("0".repeat(64));
    }
    let mut corrupted = FORMAT_MAGIC.to_vec();
    ciborium::ser::into_writer(&value, &mut corrupted).expect("encode corrupted CBOR");
    fs::write(&entry_asset.recovery_file, &corrupted).expect("write asset-corrupt snapshot");
    let error = restore_tab_from_entry(&entry_asset).expect_err("asset mismatch must fail");
    assert!(
        matches!(
            &error,
            RecoveryError::Project(LoadError::AssetHashMismatch { .. })
        ),
        "expected AssetHashMismatch, got {error:?}"
    );
    assert!(
        !error.is_transient(),
        "asset corruption must not be transient"
    );
    assert!(
        list_recovery_entries(&dir_asset).is_empty(),
        "asset-corrupt snapshot must be cleaned by full listing"
    );
    assert!(!entry_asset.recovery_file.exists());

    // Typed CBOR/asset errors are never transient; transient I/O kinds remain transient.
    let corrupt_errors = [
        RecoveryError::Project(LoadError::InvalidMagic),
        RecoveryError::Project(LoadError::TrailingCborData { found: 1 }),
        RecoveryError::Project(LoadError::InvalidDataUrl {
            field: "assets[0].data".to_owned(),
            reason: "bad".to_owned(),
        }),
        RecoveryError::Project(LoadError::ImageDecode {
            field: "assets[0].data".to_owned(),
            source: DecodeError::UnsupportedFormat("bad asset".to_owned()),
        }),
        RecoveryError::Project(LoadError::AssetHashMismatch {
            asset_id: "asset-a".to_owned(),
            declared: "declared".to_owned(),
            computed: "computed".to_owned(),
        }),
        RecoveryError::Project(LoadError::AssetIdMismatch {
            asset_id: "asset-a".to_owned(),
            expected: "asset-b".to_owned(),
        }),
        RecoveryError::Project(LoadError::AssetMediaTypeMismatch {
            asset_id: "asset-a".to_owned(),
            declared: "image/png".to_owned(),
            detected: "image/jpeg".to_owned(),
        }),
        RecoveryError::Project(LoadError::AssetTooLarge {
            asset_id: "asset-a".to_owned(),
            size: 41,
            max: 40,
        }),
        RecoveryError::Project(LoadError::UnusedAsset {
            asset_id: "asset-a".to_owned(),
        }),
        RecoveryError::Project(LoadError::MissingAsset {
            location_id: "loc-a".to_owned(),
            asset_id: "asset-a".to_owned(),
        }),
        RecoveryError::Project(LoadError::IoRead {
            path: PathBuf::from("snapshot.gridmap"),
            source: io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8"),
        }),
    ];
    for error in corrupt_errors {
        assert!(
            !error.is_transient(),
            "corrupt snapshot error must not be transient: {error:?}"
        );
    }
    let transient_errors = [
        RecoveryError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "locked")),
        RecoveryError::Io(io::Error::new(io::ErrorKind::WouldBlock, "busy")),
        RecoveryError::Project(LoadError::IoRead {
            path: PathBuf::from("snapshot.gridmap"),
            source: io::Error::new(io::ErrorKind::PermissionDenied, "locked"),
        }),
    ];
    for error in transient_errors {
        assert!(
            matches!(&error, RecoveryError::Io(_))
                || matches!(&error, RecoveryError::Project(LoadError::IoRead { .. })),
            "unexpected transient error shape"
        );
        assert!(
            error.is_transient(),
            "transient I/O error must stay transient: {error:?}"
        );
    }
    assert!(
        !RecoveryError::Io(io::Error::new(io::ErrorKind::NotFound, "gone")).is_transient(),
        "missing snapshot is not retried as transient"
    );
}

#[test]
fn recovery_async_coalescing_skips_unchanged_but_rewrites_on_format_change() {
    let dir = tempdir().expect("tempdir");
    let mut tabs = TabSet::new();
    let tab_id: TabId = tabs.new_tab();
    let mut tab = recovery_tab(tab_id, "Черновик recovery", FileFormat::V2Cbor, None);
    // Make the tab dirty via a real history edit.
    let _ = gridmap_helper::app::set_project_title(&mut tab, "Черновик recovery изменён");
    assert!(tab.dirty());
    assert_eq!(tab.format, FileFormat::V2Cbor);
    *tabs.active_mut().expect("active tab") = tab;
    let project = tabs.get(tab_id).expect("tab").project.clone();

    let mut manager = RecoveryManager::new(dir.path());
    let t0 = Instant::now();
    assert_eq!(
        manager.tick_async(t0, &tabs),
        1,
        "dirty tab must be queued for a background snapshot"
    );
    manager.flush();
    let errors = manager.drain_errors();
    assert!(errors.is_empty(), "snapshot errors: {errors:?}");
    let entries = manager.list();
    assert_eq!(entries.len(), 1);
    let snapshot_path = entries[0].recovery_file.clone();
    let first_bytes = fs::read(&snapshot_path).expect("snapshot bytes");
    assert!(first_bytes.starts_with(FORMAT_MAGIC));
    let loaded = read_project_file(&snapshot_path).expect("v2 snapshot loads");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project, project);
    let manifest_path = dir
        .path()
        .join(format!("{}.recovery.json", recovery_id(tab_id)));
    assert!(manifest_path.is_file());

    // Rewrite the snapshot with a sentinel: an unchanged tab must be coalesced and
    // not overwrite the file on the next tick.
    let sentinel = b"SENTINEL-MUST-SURVIVE".to_vec();
    fs::write(&snapshot_path, &sentinel).expect("write sentinel");
    let t1 = t0 + RECOVERY_INTERVAL;
    assert_eq!(manager.tick_async(t1, &tabs), 1);
    manager.flush();
    let errors = manager.drain_errors();
    assert!(errors.is_empty(), "snapshot errors: {errors:?}");
    assert_eq!(
        fs::read(&snapshot_path).expect("snapshot bytes"),
        sentinel,
        "an unchanged tab snapshot must not be rewritten"
    );

    // Changing only the tab format must invalidate the coalescing key and rewrite.
    tabs.get_mut(tab_id).expect("tab").format = FileFormat::V1Json;
    let t2 = t1 + RECOVERY_INTERVAL;
    assert_eq!(manager.tick_async(t2, &tabs), 1);
    manager.flush();
    let errors = manager.drain_errors();
    assert!(errors.is_empty(), "snapshot errors: {errors:?}");
    let v1_bytes = fs::read(&snapshot_path).expect("v1 snapshot bytes");
    assert_ne!(
        v1_bytes, sentinel,
        "format change must rewrite the snapshot"
    );
    assert!(!v1_bytes.starts_with(FORMAT_MAGIC));
    assert!(v1_bytes.ends_with(b"\n"));
    let loaded_v1 = read_project_file(&snapshot_path).expect("v1 snapshot loads");
    assert_eq!(loaded_v1.format, FileFormat::V1Json);
    assert_eq!(loaded_v1.project, project);
    assert_eq!(manager.list().len(), 1);
    assert_eq!(
        manager.list()[0].recovery_file,
        snapshot_path,
        "manager must keep listing the rewritten snapshot"
    );

    // Changing format back to v2 rewrites again with magic + CBOR.
    tabs.get_mut(tab_id).expect("tab").format = FileFormat::V2Cbor;
    let t3 = t2 + RECOVERY_INTERVAL;
    assert_eq!(manager.tick_async(t3, &tabs), 1);
    manager.flush();
    let errors = manager.drain_errors();
    assert!(errors.is_empty(), "snapshot errors: {errors:?}");
    let v2_bytes = fs::read(&snapshot_path).expect("v2 snapshot bytes again");
    assert_ne!(
        v2_bytes, v1_bytes,
        "switching back to v2 must rewrite the snapshot"
    );
    assert!(v2_bytes.starts_with(FORMAT_MAGIC));
    assert_eq!(
        read_project_file(&snapshot_path)
            .expect("v2 snapshot loads again")
            .format,
        FileFormat::V2Cbor
    );
    assert!(manifest_path.is_file());
    assert_eq!(manager.list().len(), 1);

    // A content change without a format change also rewrites (coalescing is per state).
    let changed_tab = tabs.get_mut(tab_id).expect("tab");
    let _ = gridmap_helper::app::set_project_title(changed_tab, "Черновик recovery снова изменён");
    let changed_project = changed_tab.project.clone();
    let t4 = t3 + RECOVERY_INTERVAL;
    assert_eq!(manager.tick_async(t4, &tabs), 1);
    manager.flush();
    let errors = manager.drain_errors();
    assert!(errors.is_empty(), "snapshot errors: {errors:?}");
    let changed_bytes = fs::read(&snapshot_path).expect("changed snapshot bytes");
    assert!(changed_bytes.starts_with(FORMAT_MAGIC));
    assert_ne!(changed_bytes, v2_bytes);
    let loaded_changed = read_project_file(&snapshot_path).expect("changed snapshot loads");
    assert_eq!(loaded_changed.format, FileFormat::V2Cbor);
    assert_eq!(loaded_changed.project, changed_project);
}

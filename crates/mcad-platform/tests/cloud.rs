//! Integration tests for cloud open and save (P11.5, partial), run against the virtual cloud.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_platform::cloud::{
    CloudError, CloudPath, CloudStorage, Revision, VirtualCloud, open_document, save_document,
};

fn path(text: &str) -> CloudPath {
    CloudPath::parse(text).expect("valid path")
}

#[test]
fn parses_provider_and_path() {
    let p = path("box:/projects/site-1/plan.dxf");
    assert_eq!(p.provider(), "box");
    assert_eq!(p.path(), "/projects/site-1/plan.dxf");
    assert_eq!(p.to_string(), "box:/projects/site-1/plan.dxf");
}

#[test]
fn refuses_bad_addresses() {
    for bad in [
        "plan.dxf",
        ":/plan.dxf",
        "Box:/plan.dxf",
        "my drive:/plan.dxf",
        "box:plan.dxf",
        "box:/",
        "box:/a//b.dxf",
        "box:/a/../b.dxf",
        "box:/a/./b.dxf",
        "box:/a\\b.dxf",
        "box:/a/",
    ] {
        assert!(
            matches!(CloudPath::parse(bad), Err(CloudError::BadPath(_))),
            "{bad:?} should be refused"
        );
    }
}

#[test]
fn open_then_save_round_trip() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    let p = path("box:/plan.dxf");
    let first = save_document(&cloud, &p, b"v1", None).expect("create");
    let (bytes, rev) = open_document(&cloud, &p).expect("open");
    assert_eq!(bytes, b"v1");
    assert_eq!(rev, first);
    let second = save_document(&cloud, &p, b"v2", Some(rev)).expect("save");
    assert_ne!(second, rev);
    assert_eq!(cloud.stored(&p).as_deref(), Some(b"v2".as_slice()));
}

#[test]
fn stale_save_is_refused_and_nothing_is_overwritten() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    let p = path("box:/plan.dxf");
    let rev = save_document(&cloud, &p, b"v1", None).expect("create");

    // Someone else saves after this session opened the file.
    let other = save_document(&cloud, &p, b"theirs", Some(rev)).expect("other save");

    match save_document(&cloud, &p, b"mine", Some(rev)) {
        Err(CloudError::Conflict { path, current }) => {
            assert_eq!(path, "box:/plan.dxf");
            assert_eq!(current, other);
        }
        other => panic!("expected a conflict, got {other:?}"),
    }
    assert_eq!(cloud.stored(&p).as_deref(), Some(b"theirs".as_slice()));
}

#[test]
fn creating_over_an_existing_document_is_a_conflict() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    let p = path("box:/plan.dxf");
    save_document(&cloud, &p, b"v1", None).expect("create");
    assert!(matches!(
        save_document(&cloud, &p, b"v2", None),
        Err(CloudError::Conflict { .. })
    ));
    assert_eq!(cloud.stored(&p).as_deref(), Some(b"v1".as_slice()));
}

#[test]
fn saving_a_document_removed_since_open_is_not_found() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    let p = path("box:/gone.dxf");
    assert_eq!(
        save_document(&cloud, &p, b"x", Some(Revision(99))),
        Err(CloudError::NotFound("box:/gone.dxf".to_string()))
    );
}

#[test]
fn missing_document_is_not_found() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    assert_eq!(
        open_document(&cloud, &path("box:/none.dxf")).map(|(b, _)| b),
        Err(CloudError::NotFound("box:/none.dxf".to_string()))
    );
}

#[test]
fn unconnected_provider_is_unknown() {
    let cloud = VirtualCloud::new();
    assert_eq!(
        open_document(&cloud, &path("drive:/plan.dxf")).map(|(b, _)| b),
        Err(CloudError::UnknownProvider("drive".to_string()))
    );
}

#[test]
fn offline_provider_is_unavailable_and_recovers() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    let p = path("box:/plan.dxf");
    let rev = save_document(&cloud, &p, b"v1", None).expect("create");

    cloud.set_offline("box", true);
    assert_eq!(
        save_document(&cloud, &p, b"v2", Some(rev)),
        Err(CloudError::Unavailable("box".to_string()))
    );
    assert!(open_document(&cloud, &p).is_err());

    cloud.set_offline("box", false);
    save_document(&cloud, &p, b"v2", Some(rev)).expect("save after reconnect");
    assert_eq!(cloud.stored(&p).as_deref(), Some(b"v2".as_slice()));
}

#[test]
fn providers_are_kept_apart() {
    let cloud = VirtualCloud::new();
    cloud.connect("box");
    cloud.connect("drive");
    save_document(&cloud, &path("box:/a.dxf"), b"box", None).expect("box");
    save_document(&cloud, &path("drive:/a.dxf"), b"drive", None).expect("drive");
    assert_eq!(
        cloud.stored(&path("box:/a.dxf")).as_deref(),
        Some(b"box".as_slice())
    );
    assert_eq!(
        cloud.stored(&path("drive:/a.dxf")).as_deref(),
        Some(b"drive".as_slice())
    );
}

#[test]
fn an_edition_without_a_provider_reports_unsupported() {
    struct NoProvider;
    impl CloudStorage for NoProvider {}
    let p = path("box:/plan.dxf");
    assert_eq!(
        open_document(&NoProvider, &p).map(|(b, _)| b),
        Err(CloudError::Unsupported("CloudStorage::read"))
    );
    assert_eq!(
        save_document(&NoProvider, &p, b"x", None),
        Err(CloudError::Unsupported("CloudStorage::write"))
    );
}

#[test]
fn errors_name_the_document() {
    let msg = CloudError::Conflict {
        path: "box:/plan.dxf".to_string(),
        current: Revision(3),
    }
    .to_string();
    assert!(msg.contains("box:/plan.dxf"));
    assert!(msg.contains("not done"));
}

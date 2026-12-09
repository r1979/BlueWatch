//! The store against a real SQLCipher database on disk.

use chacha20poly1305 as _;
use getrandom as _;
use hkdf as _;
use hmac as _;
use r2d2 as _;
use r2d2_sqlite as _;
use refinery as _;
use serde as _;
use serde_json as _;
use sha2 as _;
use thiserror as _;
use zeroize as _;

use bw_decode::rpa::Irk;
use bw_model::{
    AlertReason, Confidence, CrowdCounts, DeviceGroup, MeshLink, MeshNetwork, Settings, UtcMs,
};
use bw_store::{
    AlertRule, DbKey, DeviceQuery, Error, NotifyEvent, NotifyOverride, Observation, Options,
    Result, Store,
};
use rusqlite::params;

fn key(b: u8) -> DbKey {
    DbKey::from_bytes([b; 32])
}

fn tmp() -> Result<tempfile::TempDir> {
    tempfile::tempdir().map_err(Error::KeyFile)
}

#[test]
fn creates_migrates_and_reopens() -> Result<()> {
    let dir = tmp()?;
    let path = dir.path().join("bluewatch.db");
    {
        let s = Store::open(&path, &key(1), Options::default())?;
        assert_eq!(s.schema_versions()?, vec![1]);
        assert_eq!(s.path(), path);
        let tables: i64 = s.read(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'refinery%' AND name NOT LIKE 'sqlite%'",
                [],
                |r| r.get(0),
            )?)
        })?;
        assert_eq!(tables, 28);
    }
    let s = Store::open(&path, &key(1), Options::default())?;
    assert_eq!(s.schema_versions()?, vec![1]);
    Ok(())
}

#[test]
fn encrypted_at_rest_and_wrong_key_refused() -> Result<()> {
    let dir = tmp()?;
    let path = dir.path().join("bluewatch.db");
    drop(Store::open(&path, &key(1), Options::default())?);
    let head = std::fs::read(&path).map_err(Error::KeyFile)?;
    assert!(!head.starts_with(b"SQLite format 3\0"));
    assert!(matches!(
        Store::open(&path, &key(2), Options::default()),
        Err(Error::WrongKey)
    ));
    Ok(())
}

#[test]
fn writes_commit_or_roll_back_and_readers_cannot_write() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("db"), &key(3), Options { readers: 2 })?;
    let id = s.write(|t| {
        t.execute(
            "INSERT INTO devices (address, radio) VALUES (?1, 'ble')",
            params!["7A:00:00:00:00:01"],
        )?;
        Ok(t.last_insert_rowid())
    })?;
    let failed: Result<()> = s.write(|t| {
        t.execute(
            "INSERT INTO devices (address) VALUES ('AA:00:00:00:00:02')",
            [],
        )?;
        Err(Error::Seal)
    });
    assert!(matches!(failed, Err(Error::Seal)));
    let (n, randomized): (i64, i64) = s.read(|c| {
        Ok(
            c.query_row("SELECT count(*), max(randomized) FROM devices", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?,
        )
    })?;
    assert_eq!((n, randomized), (1, 1));
    let ro = s.read(|c| Ok(c.execute("DELETE FROM devices", [])));
    assert!(ro?.is_err());

    // Foreign keys and checks hold.
    let orphan = s.write(move |t| {
        t.execute(
            "INSERT INTO sightings (device_id, at_ms) VALUES (?1, 0)",
            [id + 100],
        )?;
        Ok(())
    });
    assert!(matches!(orphan, Err(Error::Sql(_))));
    let bad = s.write(|t| {
        t.execute(
            "INSERT INTO devices (address, radio) VALUES ('x', 'zigbee')",
            [],
        )?;
        Ok(())
    });
    assert!(matches!(bad, Err(Error::Sql(_))));
    s.write(move |t| {
        t.execute(
            "INSERT INTO sightings (device_id, at_ms, rssi) VALUES (?1, 5, -60)",
            [id],
        )?;
        t.execute("DELETE FROM devices WHERE id = ?1", [id])?;
        Ok(())
    })?;
    let left: i64 =
        s.read(|c| Ok(c.query_row("SELECT count(*) FROM sightings", [], |r| r.get(0))?))?;
    assert_eq!(left, 0);
    Ok(())
}

#[test]
fn secrets_are_sealed_per_key() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("db"), &key(4), Options::default())?;
    let sealed = s.secrets().seal("wigle", b"token")?;
    assert_eq!(s.secrets().open("wigle", &sealed)?.as_slice(), b"token");
    Ok(())
}

#[test]
fn irk_keys_are_listed_refused_twice_and_deleted() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("k.db"), &key(4), Options::default())?;
    let irk = Irk::from_bytes([0x11; 16]);
    let a = s.add_irk_key("phone", &irk, UtcMs::from_millis(5))?;
    let b = s.add_irk_key("watch", &Irk::from_bytes([0x22; 16]), UtcMs::from_millis(6))?;
    assert!(matches!(
        s.add_irk_key("again", &irk, UtcMs::EPOCH),
        Err(Error::DuplicateIrk)
    ));
    let keys = s.irk_keys()?;
    assert_eq!(
        keys.iter()
            .map(|k| (k.id, k.label.as_str()))
            .collect::<Vec<_>>(),
        [(b, "watch"), (a, "phone")]
    );
    assert_eq!(keys.last().map(|k| k.created), Some(UtcMs::from_millis(5)));
    s.delete_irk_key(b)?;
    assert_eq!(s.irk_keys()?.len(), 1);
    Ok(())
}

#[test]
fn upsert_counts_sightings_and_reads_back() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("d.db"), &key(5), Options::default())?;
    assert!(s.get_device("00:11:22:33:44:55")?.is_none());
    let obs = || Observation {
        address: "00:11:22:33:44:55".into(),
        rssi: Some(-50),
        ..Observation::default()
    };
    let (d, new) = s.upsert_device(obs(), UtcMs::from_millis(1_000))?;
    assert!(new);
    assert_eq!(d.total_sightings, 1);
    let (d, new) = s.upsert_device(obs(), UtcMs::from_millis(2_000))?;
    assert!(!new);
    assert_eq!(
        (d.total_sightings, d.last_seen),
        (2, Some(UtcMs::from_millis(2_000)))
    );
    let hours: i64 =
        s.read(|c| Ok(c.query_row("SELECT count(*) FROM hourly_seen", [], |r| r.get(0))?))?;
    assert_eq!(hours, 1);
    Ok(())
}

#[test]
fn edits_refuse_bad_input_and_forget_keeps_history() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("e.db"), &key(6), Options::default())?;
    let a = "00:11:22:33:44:66";
    let now = UtcMs::from_millis(10 * 86_400_000);
    assert!(matches!(
        s.merge_devices_into_identity(&[], "x", now),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.set_device_notify(
            a,
            NotifyEvent::Arrive,
            Some(NotifyOverride::Until(now)),
            now
        ),
        Err(Error::Invalid(_))
    ));
    s.upsert_device(
        Observation {
            address: a.into(),
            ..Observation::default()
        },
        UtcMs::from_millis(1),
    )?;
    assert!(matches!(
        s.set_device_group(a, Some(99)),
        Err(Error::Sql(_))
    ));
    s.set_device_vendor(a, Some("   "))?;
    assert_eq!(s.get_device(a)?.and_then(|d| d.vendor), None);
    let id = s.merge_devices_into_identity(&[a], "Car", now)?;
    assert_eq!(s.find_identity_by_name("car")?, Some(id));
    assert_eq!(s.forget_inactive_devices(1, now)?, 0, "in an identity");
    s.unmerge_device(a)?;
    assert_eq!(
        s.forget_inactive_devices(0, now)?,
        0,
        "zero days forgets nothing"
    );
    assert_eq!(s.forget_inactive_devices(1, now)?, 1);
    assert!(s.get_device(a)?.is_none());
    let hours: i64 =
        s.read(|c| Ok(c.query_row("SELECT count(*) FROM hourly_seen", [], |r| r.get(0))?))?;
    assert_eq!(hours, 1, "presence history outlives the device");
    Ok(())
}

#[test]
fn sighting_buckets_check_bounds() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("b.db"), &key(7), Options::default())?;
    let a = "00:11:22:33:44:77";
    for (t, rssi) in [(10, Some(-41)), (20, Some(-42)), (30, None)] {
        let obs = Observation {
            address: a.into(),
            rssi,
            ..Observation::default()
        };
        s.upsert_device(obs, UtcMs::from_millis(t))?;
    }
    let b = |v: &[i64]| {
        v.iter()
            .copied()
            .map(UtcMs::from_millis)
            .collect::<Vec<_>>()
    };
    assert!(matches!(
        s.sighting_buckets(a, &b(&[5, 5])),
        Err(Error::Invalid(_))
    ));
    assert!(s.sighting_buckets(a, &[])?.is_empty());
    assert!(
        s.sighting_buckets("nobody", &b(&[0, 1]))?
            .iter()
            .all(|x| x.count == 0)
    );
    let got = s.sighting_buckets(a, &b(&[0, 25, 40]))?;
    assert_eq!(
        got.iter()
            .map(|x| (x.count, x.avg_rssi))
            .collect::<Vec<_>>(),
        [(2, Some(-42)), (1, None)]
    );
    assert_eq!(s.last_rssi(a)?, None);
    assert_eq!(s.last_rssi("nobody")?, None);
    assert!(s.sightings("nobody", UtcMs::EPOCH)?.is_empty());
    Ok(())
}

#[test]
fn device_search_takes_wildcards_literally_and_pages_clamp() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("l.db"), &key(8), Options::default())?;
    for (a, name) in [
        ("00:11:22:33:44:01", "100% cotton"),
        ("00:11:22:33:44:02", "1000 watts"),
    ] {
        let obs = Observation {
            address: a.into(),
            name: Some(name.into()),
            ..Observation::default()
        };
        s.upsert_device(obs, UtcMs::from_millis(1))?;
    }
    let q = DeviceQuery {
        search: Some("0%".into()),
        ..DeviceQuery::default()
    };
    let (rows, total) = s.devices_page(&q, 0, 0, UtcMs::from_millis(2))?;
    assert_eq!((rows.len(), total), (1, 1));
    assert_eq!(
        rows.first().map(|r| r.device.address.as_str()),
        Some("00:11:22:33:44:01")
    );
    assert_eq!(s.search_devices(Some("0_"), None, None)?.len(), 0);
    let (rows, total) = s.devices_page(&DeviceQuery::default(), 9, 1, UtcMs::from_millis(2))?;
    assert_eq!((rows.len(), total), (0, 2));
    Ok(())
}

#[test]
fn stats_buckets_check_bounds() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("s.db"), &key(9), Options::default())?;
    let a = "00:11:22:33:44:99";
    s.upsert_device(
        Observation {
            address: a.into(),
            ..Observation::default()
        },
        UtcMs::from_millis(3_600_000),
    )?;
    let b = |v: &[i64]| {
        v.iter()
            .copied()
            .map(UtcMs::from_millis)
            .collect::<Vec<_>>()
    };
    assert!(matches!(
        s.presence_buckets(&b(&[2, 1])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.first_seen_buckets(&b(&[1, 1])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.presence_by_address(&[a], &b(&[3, 0])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.identity_sighting_buckets(a, &b(&[3, 0])),
        Err(Error::Invalid(_))
    ));
    assert!(s.presence_buckets(&[])?.is_empty());
    assert_eq!(
        s.presence_by_address(&[a], &[])?,
        vec![(a.to_owned(), Vec::new())]
    );
    let bounds = b(&[0, 3_600_000, 7_200_000]);
    assert_eq!(s.presence_buckets(&bounds)?, [0, 1]);
    assert_eq!(s.first_seen_buckets(&bounds)?, [0, 1]);
    assert_eq!(
        s.presence_by_address(&[a, "nobody"], &bounds)?
            .iter()
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>(),
        [vec![false, true], vec![false, false]]
    );
    Ok(())
}

#[test]
fn secrets_settings_and_group_rules() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("c.db"), &key(10), Options::default())?;
    let now = UtcMs::from_millis(42);
    assert_eq!(s.secret("ntfy_token")?, None);
    s.set_secret("ntfy_token", b"tk_live", now)?;
    s.set_secret("wigle_token", b"other", now)?;
    assert_eq!(
        s.secret("ntfy_token")?.as_deref().map(Vec::as_slice),
        Some(&b"tk_live"[..])
    );
    assert_eq!(
        s.secret_names()?,
        vec![
            ("ntfy_token".to_owned(), now),
            ("wigle_token".to_owned(), now)
        ]
    );
    // A sealed value moved to another name does not open.
    s.write(|t| {
        t.execute("UPDATE secrets SET sealed = (SELECT sealed FROM secrets WHERE name = 'ntfy_token') WHERE name = 'wigle_token'", [])?;
        Ok(())
    })?;
    assert!(matches!(s.secret("wigle_token"), Err(Error::Seal)));
    s.delete_secret("wigle_token")?;
    assert_eq!(s.secret_names()?.len(), 1);

    assert_eq!(s.settings()?, Settings::default());
    let mine = Settings {
        prune_days: 9,
        watch_names: vec!["Flipper*".into()],
        ..Settings::default()
    };
    s.update_settings(&mine)?;
    assert_eq!(s.settings()?, mine);
    s.set_setting("mesh_favorites", &vec![1, 2])?;
    assert_eq!(s.setting::<Vec<i32>>("mesh_favorites")?, Some(vec![1, 2]));
    assert!(matches!(
        s.setting::<String>("mesh_favorites"),
        Err(Error::Corrupt(_))
    ));
    s.delete_setting("mesh_favorites")?;
    assert_eq!(s.setting::<Vec<i32>>("mesh_favorites")?, None);

    let top = s.create_group("Cars", "", "", None)?;
    assert_eq!((top.color.as_str(), top.icon.as_str()), ("#3b82f6", "📁"));
    let sub = s.create_group("Mine", "#ff0000", "🚗", Some(top.id))?;
    assert!(matches!(
        s.create_group("Cars", "", "", None),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.create_group("Deep", "", "", Some(sub.id)),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.create_group("Lost", "", "", Some(999)),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.update_group(&DeviceGroup {
            parent_id: Some(top.id),
            ..top.clone()
        }),
        Err(Error::Invalid(_))
    ));
    let other = s.create_group("Other", "", "", None)?;
    assert!(matches!(
        s.update_group(&DeviceGroup {
            parent_id: Some(other.id),
            ..top.clone()
        }),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.update_group(&DeviceGroup {
            name: "Other".into(),
            ..top.clone()
        }),
        Err(Error::Invalid(_))
    ));
    s.delete_group(top.id)?;
    assert_eq!(
        s.group(sub.id)?.and_then(|g| g.parent_id),
        None,
        "subcategory promoted"
    );
    assert_eq!(s.group(top.id)?, None);
    Ok(())
}

#[test]
fn crowd_peaks_and_alert_groups() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("p.db"), &key(11), Options::default())?;
    let m = |v: i64| UtcMs::from_millis(v * 600_000);
    let c = |people| CrowdCounts {
        people,
        devices: 1,
        addresses: 1,
    };
    assert!(matches!(
        s.save_crowd_bucket(7, m(0), c(1)),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(s.last_crowd_bucket(2), Err(Error::Invalid(_))));
    assert_eq!(s.last_crowd_bucket(10)?, None);
    for (at, p) in [(0, 3), (1, 5), (2, 1), (6, 2)] {
        s.save_crowd_bucket(10, m(at), c(p))?;
    }
    s.save_crowd_bucket(5, m(3), c(99))?;
    assert_eq!(s.peak_people(&[m(0), m(3), m(6), m(9)])?, vec![5, 0, 2]);
    assert_eq!(s.peak_people(&[])?, Vec::<u64>::new());
    assert_eq!(s.last_crowd_bucket(10)?, Some(m(6)));

    let obs = Observation {
        address: "00:11:22:33:44:55".into(),
        ..Observation::default()
    };
    s.upsert_device(obs, m(1))?;
    s.set_watched("00:11:22:33:44:55", true)?;
    let g = s.create_group("Home", "", "", None)?;
    s.set_device_group("00:11:22:33:44:55", Some(g.id))?;
    let rule = AlertRule {
        types: vec![],
        min_confidence: Confidence::Low,
        regap_ms: 300_000,
    };
    assert_eq!(s.record_type_alerts(&rule, m(0))?, 1);
    assert_eq!(s.open_alerts_by_group()?, vec![(g.id, 1)]);
    assert_eq!(s.alerts_since(m(2))?.len(), 0);
    assert_eq!(
        s.alerts_since(m(1))?.first().map(|a| a.reason),
        Some(AlertReason::Watched)
    );
    Ok(())
}

#[test]
fn mesh_refusals_and_empty_inputs() -> Result<()> {
    let dir = tmp()?;
    let s = Store::open(dir.path().join("m.db"), &key(12), Options::default())?;
    let now = UtcMs::from_millis(1_000_000);
    let link = MeshLink {
        network: MeshNetwork::Meshcore,
        a: "b".into(),
        b: "a".into(),
        packets: 1,
        last_seen: now,
        snr: None,
    };
    assert!(matches!(
        s.save_mesh_links(&[link], now),
        Err(Error::Invalid(_))
    ));
    s.save_mesh_activity(&[], &[], now)?;
    assert_eq!(s.mesh_hour_buckets(&[], None)?, vec![]);
    assert!(matches!(
        s.mesh_hour_buckets(&[now, now], None),
        Err(Error::Invalid(_))
    ));
    s.write(|t| {
        t.execute(
            "INSERT INTO mesh_hits (network, node, at_ms) VALUES ('lora', 'x', 1000000)",
            [],
        )?;
        Ok(())
    })?;
    assert!(matches!(
        s.mesh_hit_times(UtcMs::EPOCH),
        Err(Error::Corrupt(_))
    ));
    Ok(())
}

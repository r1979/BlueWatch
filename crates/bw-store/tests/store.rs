//! The store against a real SQLCipher database on disk.

use chacha20poly1305 as _;
use getrandom as _;
use hkdf as _;
use hmac as _;
use r2d2 as _;
use r2d2_sqlite as _;
use refinery as _;
use sha2 as _;
use thiserror as _;
use zeroize as _;

use bw_store::{DbKey, Error, Options, Result, Store};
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
                "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'refinery%'",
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

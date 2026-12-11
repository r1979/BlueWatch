-- BlueWatch v1 schema (plan §5): UTC milliseconds since the epoch in every `*_ms` column,
-- foreign keys enforced, JSON in `*_json` columns, enumerations checked. Forward-only: a
-- change is a new numbered migration, never an edit to this file.

-- Devices -------------------------------------------------------------------------------------

CREATE TABLE device_groups (
    -- AUTOINCREMENT: a deleted group's id is never handed to a new one (saved filters).
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    color      TEXT    NOT NULL DEFAULT '#3b82f6',
    icon       TEXT    NOT NULL DEFAULT '📁',
    -- One level of nesting: a subcategory points at its category.
    parent_id  INTEGER REFERENCES device_groups (id) ON DELETE SET NULL
);

-- One logical device behind rotating addresses.
CREATE TABLE identities (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL,
    created_ms  INTEGER NOT NULL
);
CREATE INDEX idx_identities_name ON identities (name COLLATE NOCASE);

-- One row per address heard (Bluetooth, Wi-Fi, LAN, sub-GHz key, LoRa key).
CREATE TABLE devices (
    -- AUTOINCREMENT: ids are never reused, so hourly_seen can outlive a forgotten device.
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    address              TEXT    NOT NULL UNIQUE,
    radio                TEXT    NOT NULL DEFAULT 'ble'
                         CHECK (radio IN ('ble', 'classic', 'both', 'wifi', 'lan', 'rf', 'lora')),
    vendor               TEXT,
    friendly_name        TEXT,
    -- Set by hand; wins over auto_type.
    device_type          TEXT,
    auto_type            TEXT,
    auto_confidence      TEXT    CHECK (auto_confidence IN ('low', 'medium', 'high')),
    manual_confidence    TEXT    CHECK (manual_confidence IN ('low', 'medium', 'high')),
    ignored              INTEGER NOT NULL DEFAULT 0 CHECK (ignored IN (0, 1)),
    watched              INTEGER NOT NULL DEFAULT 0 CHECK (watched IN (0, 1)),
    first_seen_ms        INTEGER,
    last_seen_ms         INTEGER,
    total_sightings      INTEGER NOT NULL DEFAULT 0,
    -- JSON list of service UUIDs, first heard first.
    service_uuids_json   TEXT    NOT NULL DEFAULT '[]',
    device_class         INTEGER,
    -- JSON list of [company ID, payload hex], first heard first (order decides classification).
    manufacturer_json    TEXT    NOT NULL DEFAULT '[]',
    -- JSON list of [service UUID, payload hex], first heard first.
    service_data_json    TEXT    NOT NULL DEFAULT '[]',
    appearance           INTEGER,
    name_conflict_ms     INTEGER,
    name_conflict_name   TEXT,
    malformed_hits       INTEGER NOT NULL DEFAULT 0,
    malformed_ms         INTEGER,
    group_id             INTEGER REFERENCES device_groups (id) ON DELETE SET NULL,
    notes                TEXT,
    new_device_notified  INTEGER NOT NULL DEFAULT 1 CHECK (new_device_notified IN (0, 1)),
    -- Per-device notification overrides; NULL inherits. 'temp' expires at *_expires_ms.
    notify_arrive        TEXT    CHECK (notify_arrive IN ('off', 'always', 'temp')),
    notify_arrive_expires_ms INTEGER,
    notify_depart        TEXT    CHECK (notify_depart IN ('off', 'always', 'temp')),
    notify_depart_expires_ms INTEGER,
    identity_id          INTEGER REFERENCES identities (id) ON DELETE SET NULL,
    -- How identity_id was set; NULL for a merge by hand.
    identity_link_method TEXT    CHECK (identity_link_method IN ('irk', 'name', 'fingerprint')),
    -- A locally administered (randomized) Bluetooth address: canonical form, second hex
    -- digit 2, 3, 6, 7, A, B, E or F.
    randomized           INTEGER NOT NULL GENERATED ALWAYS AS (
        address GLOB '[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]'
        AND lower(substr(address, 2, 1)) IN ('2', '3', '6', '7', 'a', 'b', 'e', 'f')
    ) STORED
);
-- Default device list order (newest first), with and without randomized addresses.
CREATE INDEX idx_devices_last_seen ON devices (last_seen_ms);
CREATE INDEX idx_devices_randomized_last_seen ON devices (randomized, last_seen_ms);
CREATE INDEX idx_devices_first_seen ON devices (first_seen_ms);
CREATE INDEX idx_devices_identity ON devices (identity_id) WHERE identity_id IS NOT NULL;
CREATE INDEX idx_devices_group ON devices (group_id) WHERE group_id IS NOT NULL;
CREATE INDEX idx_devices_watched ON devices (watched) WHERE watched = 1;

-- What the latest advertisement said (Apple activity, Samsung status, Fast Pair battery,
-- drone Remote ID, sub-GHz reading, DULT, decoded blocks). Overwritten on every sighting;
-- never a device property.
CREATE TABLE device_live (
    device_id   INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL
                CHECK (kind IN ('apple_activity', 'samsung_status', 'fastpair_battery',
                                'drone', 'rf', 'dult', 'adv')),
    value_json  TEXT    NOT NULL,
    at_ms       INTEGER NOT NULL,
    PRIMARY KEY (device_id, kind)
) WITHOUT ROWID;

CREATE TABLE sightings (
    id         INTEGER PRIMARY KEY,
    device_id  INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    at_ms      INTEGER NOT NULL,
    rssi       INTEGER
);
CREATE INDEX idx_sightings_device_time ON sightings (device_id, at_ms);
CREATE INDEX idx_sightings_time ON sightings (at_ms);

-- One row per device per UTC hour it was seen; kept long-term for statistics.
CREATE TABLE hourly_seen (
    hour_ms    INTEGER NOT NULL,
    -- No foreign key: presence history stays when a device is forgotten.
    device_id  INTEGER NOT NULL,
    PRIMARY KEY (hour_ms, device_id)
) WITHOUT ROWID;
CREATE INDEX idx_hourly_seen_device ON hourly_seen (device_id, hour_ms);

CREATE TABLE name_vendor_map (
    name    TEXT PRIMARY KEY COLLATE NOCASE,
    vendor  TEXT NOT NULL
);

CREATE TABLE custom_types (
    key    TEXT PRIMARY KEY,
    icon   TEXT NOT NULL,
    label  TEXT NOT NULL
);

-- Identity Resolving Keys taught by the operator: secrets, sealed with the at-rest key.
CREATE TABLE irk_keys (
    id          INTEGER PRIMARY KEY,
    label       TEXT    NOT NULL,
    irk_sealed  BLOB    NOT NULL,
    -- Keyed hash of the IRK, so a duplicate is refused without unsealing every row.
    irk_tag     BLOB    NOT NULL UNIQUE,
    created_ms  INTEGER NOT NULL
);

-- Alerts that stay until dismissed, even after the device is gone.
CREATE TABLE type_alerts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    -- By address, not device id: an alert outlives a forgotten or pruned device.
    address       TEXT    NOT NULL,
    device_type   TEXT,
    reason        TEXT    NOT NULL DEFAULT 'type' CHECK (reason IN ('type', 'watched')),
    first_ms      INTEGER NOT NULL,
    last_ms       INTEGER NOT NULL,
    dismissed_ms  INTEGER
);
CREATE INDEX idx_type_alerts_address ON type_alerts (address, id);
CREATE INDEX idx_type_alerts_open ON type_alerts (last_ms) WHERE dismissed_ms IS NULL;
CREATE INDEX idx_type_alerts_first ON type_alerts (first_ms);

-- Settings --------------------------------------------------------------------------------

-- Plain settings; secrets go to `secrets`.
CREATE TABLE settings (
    key         TEXT PRIMARY KEY,
    value_json  TEXT NOT NULL
);

-- Credentials and other secrets, sealed with the at-rest key; never returned by the API.
CREATE TABLE secrets (
    name        TEXT    PRIMARY KEY,
    sealed      BLOB    NOT NULL,
    updated_ms  INTEGER NOT NULL
);

CREATE TABLE wigle_lookup_cache (
    address     TEXT    PRIMARY KEY,
    vendor      TEXT,
    checked_ms  INTEGER NOT NULL
);

-- Remote ears -----------------------------------------------------------------------------

CREATE TABLE ears (
    id                 INTEGER PRIMARY KEY,
    name               TEXT    NOT NULL,
    -- SHA-256 of the ear's token; the token is shown once.
    token_hash         TEXT    NOT NULL UNIQUE,
    token_hint         TEXT,
    enabled            INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_ms         INTEGER NOT NULL,
    last_contact_ms    INTEGER,
    last_address       TEXT,
    software           TEXT,
    heard_total        INTEGER NOT NULL DEFAULT 0,
    zone               TEXT,
    ring               TEXT,
    rssi_offsets_json  TEXT
);

CREATE TABLE ear_heard (
    device_id      INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    ear_id         INTEGER NOT NULL REFERENCES ears (id) ON DELETE CASCADE,
    listener       TEXT    NOT NULL,
    last_heard_ms  INTEGER NOT NULL,
    last_rssi      INTEGER,
    best_rssi      INTEGER,
    hits           INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (device_id, ear_id, listener)
) WITHOUT ROWID;
CREATE INDEX idx_ear_heard_ear ON ear_heard (ear_id, last_heard_ms);
CREATE INDEX idx_ear_heard_time ON ear_heard (last_heard_ms);

-- Crowd estimate per bucket length; totals only, nothing per device.
CREATE TABLE crowd_buckets (
    minutes    INTEGER NOT NULL CHECK (minutes IN (1, 5, 10)),
    bucket_ms  INTEGER NOT NULL,
    people     INTEGER NOT NULL,
    devices    INTEGER NOT NULL,
    addresses  INTEGER NOT NULL,
    PRIMARY KEY (minutes, bucket_ms)
) WITHOUT ROWID;

-- Sub-GHz (RTL-SDR) ---------------------------------------------------------------------------

-- Every decoded rtl_433 line, raw; self-pruning.
CREATE TABLE rf_log (
    id          INTEGER PRIMARY KEY,
    at_ms       INTEGER NOT NULL,
    model       TEXT,
    device_key  TEXT,
    rssi        REAL,
    raw_json    TEXT    NOT NULL
);
CREATE INDEX idx_rf_log_time ON rf_log (at_ms);

-- Noise floor and decodes per hopped frequency, 5-minute buckets.
CREATE TABLE rf_band (
    freq       TEXT    NOT NULL,
    bucket_ms  INTEGER NOT NULL,
    avg        REAL,
    max        REAL,
    n          INTEGER NOT NULL DEFAULT 0,
    decodes    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (freq, bucket_ms)
) WITHOUT ROWID;
CREATE INDEX idx_rf_band_time ON rf_band (bucket_ms);

-- Periods where a band's noise floor stayed far above normal.
CREATE TABLE rf_band_events (
    freq        TEXT    NOT NULL,
    started_ms  INTEGER NOT NULL,
    ended_ms    INTEGER,
    baseline    REAL,
    peak        REAL,
    PRIMARY KEY (freq, started_ms)
) WITHOUT ROWID;
CREATE INDEX idx_rf_band_events_started ON rf_band_events (started_ms);

-- One row per rtl_433 device per minute (weather per 15 minutes) with its category.
CREATE TABLE rf_hits (
    key    TEXT    NOT NULL,
    at_ms  INTEGER NOT NULL,
    cat    TEXT    NOT NULL,
    info   TEXT,
    PRIMARY KEY (key, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_rf_hits_time ON rf_hits (at_ms);

-- One climate reading per sensor per 5-minute bucket.
CREATE TABLE rf_readings (
    device_key   TEXT    NOT NULL,
    at_ms        INTEGER NOT NULL,
    values_json  TEXT    NOT NULL,
    rssi         REAL,
    PRIMARY KEY (device_key, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_rf_readings_time ON rf_readings (at_ms);

-- LoRa mesh -------------------------------------------------------------------------------

CREATE TABLE mesh_messages (
    -- AUTOINCREMENT: ids are never reused after a prune (paging is by id).
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    received_ms  INTEGER NOT NULL,
    network      TEXT    NOT NULL CHECK (network IN ('meshtastic', 'meshcore', 'aprs')),
    channel      TEXT,
    channel_idx  INTEGER,
    sender_id    TEXT,
    sender_name  TEXT,
    text         TEXT    NOT NULL,
    rssi         REAL,
    snr          REAL,
    hops         INTEGER,
    repeats      INTEGER NOT NULL DEFAULT 0,
    -- MeshCore: repeater key bytes in order, hex, comma separated.
    path         TEXT
);
CREATE INDEX idx_mesh_messages_time ON mesh_messages (received_ms);

CREATE TABLE mesh_nodes (
    network        TEXT    NOT NULL CHECK (network IN ('meshtastic', 'meshcore', 'aprs')),
    node           TEXT    NOT NULL,
    name           TEXT,
    short_name     TEXT,
    role           TEXT,
    hw             TEXT,
    lat            REAL,
    lon            REAL,
    public_key     TEXT,
    first_seen_ms  INTEGER,
    last_seen_ms   INTEGER,
    packets        INTEGER NOT NULL DEFAULT 0,
    rssi           REAL,
    best_rssi      REAL,
    snr            REAL,
    hops           INTEGER,
    min_hops       INTEGER,
    battery        REAL,
    voltage        REAL,
    ch_util        REAL,
    air_util       REAL,
    temp           REAL,
    humidity       REAL,
    uptime         REAL,
    telemetry_ms   INTEGER,
    PRIMARY KEY (network, node)
);
CREATE INDEX idx_mesh_nodes_last_seen ON mesh_nodes (last_seen_ms);

-- Minutes each node was heard (the day ring).
CREATE TABLE mesh_hits (
    network  TEXT    NOT NULL,
    node     TEXT    NOT NULL,
    at_ms    INTEGER NOT NULL,
    PRIMARY KEY (network, node, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_mesh_hits_time ON mesh_hits (at_ms);

-- Packets and signal per network per minute.
CREATE TABLE mesh_signal (
    network   TEXT    NOT NULL,
    at_ms     INTEGER NOT NULL,
    packets   INTEGER NOT NULL DEFAULT 0,
    rssi_sum  REAL    NOT NULL DEFAULT 0,
    rssi_n    INTEGER NOT NULL DEFAULT 0,
    rssi_min  REAL,
    rssi_max  REAL,
    snr_sum   REAL    NOT NULL DEFAULT 0,
    snr_n     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (network, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_mesh_signal_time ON mesh_signal (at_ms);

-- Radio links seen in the mesh; a < b, 'me' is the own node.
CREATE TABLE mesh_links (
    network       TEXT    NOT NULL,
    a             TEXT    NOT NULL,
    b             TEXT    NOT NULL,
    packets       INTEGER NOT NULL DEFAULT 0,
    last_seen_ms  INTEGER,
    snr           REAL,
    PRIMARY KEY (network, a, b),
    CHECK (a < b)
) WITHOUT ROWID;

CREATE TABLE mesh_telemetry (
    network   TEXT    NOT NULL,
    node      TEXT    NOT NULL,
    at_ms     INTEGER NOT NULL,
    battery   REAL,
    voltage   REAL,
    ch_util   REAL,
    air_util  REAL,
    temp      REAL,
    humidity  REAL,
    uptime    REAL,
    PRIMARY KEY (network, node, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_mesh_telemetry_time ON mesh_telemetry (at_ms);

-- Where nodes said they were, when they moved 50 m or more.
CREATE TABLE mesh_positions (
    network  TEXT    NOT NULL,
    node     TEXT    NOT NULL,
    at_ms    INTEGER NOT NULL,
    lat      REAL    NOT NULL,
    lon      REAL    NOT NULL,
    PRIMARY KEY (network, node, at_ms)
) WITHOUT ROWID;
CREATE INDEX idx_mesh_positions_time ON mesh_positions (at_ms);

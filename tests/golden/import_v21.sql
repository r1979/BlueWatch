PRAGMA foreign_keys=OFF;
BEGIN TRANSACTION;
CREATE TABLE crowd_buckets (
    minutes INTEGER NOT NULL,
    bucket TEXT NOT NULL,
    people INTEGER NOT NULL,
    devices INTEGER NOT NULL,
    addresses INTEGER NOT NULL,
    PRIMARY KEY (minutes, bucket)
) WITHOUT ROWID;
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-25T21:51',8,0,0);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-26T06:11',1,1,11);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-27T02:36',3,17,12);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-27T04:14',4,10,12);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-27T08:19',6,12,25);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-28T08:10',0,5,25);
INSERT INTO "crowd_buckets" VALUES(1,'2026-10-28T09:13',5,18,21);
INSERT INTO "crowd_buckets" VALUES(5,'2026-10-26T17:10',1,2,2);
INSERT INTO "crowd_buckets" VALUES(5,'2026-10-27T20:19',4,18,6);
INSERT INTO "crowd_buckets" VALUES(7,'2026-10-25T03:00',1,1,1);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-25T16:57',0,3,7);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-25T20:34',2,2,17);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-26T04:05',0,17,2);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-26T04:54',8,11,28);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-26T22:57',8,3,24);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-28T00:37',1,5,7);
INSERT INTO "crowd_buckets" VALUES(10,'2026-10-28T06:55',5,9,21);
CREATE TABLE custom_types (
    key TEXT PRIMARY KEY,
    icon TEXT NOT NULL,
    label TEXT NOT NULL
);
INSERT INTO "custom_types" VALUES('my-type','🛰','Satellite');
CREATE TABLE device_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    color TEXT DEFAULT '#3b82f6',
    icon TEXT DEFAULT '📁'
, parent_id INTEGER REFERENCES device_groups(id));
INSERT INTO "device_groups" VALUES(1,'Cars','#ff0000','🚗',NULL);
INSERT INTO "device_groups" VALUES(2,'Mine','#3b82f6','📁',1);
INSERT INTO "device_groups" VALUES(3,'Deep','#3b82f6','📁',2);
INSERT INTO "device_groups" VALUES(40,'Loop','#3b82f6','📁',40);
INSERT INTO "device_groups" VALUES(41,'Lost','#3b82f6','📁',77);
CREATE TABLE devices (
    mac TEXT PRIMARY KEY,
    vendor TEXT,
    friendly_name TEXT,
    device_type TEXT,
    ignored INTEGER DEFAULT 0,
    first_seen TIMESTAMP,
    last_seen TIMESTAMP,
    total_sightings INTEGER DEFAULT 0
, auto_type TEXT, watched INTEGER DEFAULT 0, service_uuids TEXT, bt_type TEXT DEFAULT 'ble', device_class INTEGER, group_id INTEGER REFERENCES device_groups(id), notes TEXT, new_device_notified INTEGER DEFAULT 1, notify_arrive TEXT, notify_arrive_expires_at TIMESTAMP, notify_depart TEXT, notify_depart_expires_at TIMESTAMP, identity_id INTEGER REFERENCES identities(id), manufacturer_data TEXT, service_data TEXT, appearance INTEGER, name_conflict_at TIMESTAMP, name_conflict_name TEXT, apple_activity TEXT, apple_activity_at TIMESTAMP, samsung_status TEXT, samsung_status_at TIMESTAMP, fastpair_battery TEXT, fastpair_battery_at TIMESTAMP, drone_state TEXT, drone_state_at TIMESTAMP, rf_state TEXT, rf_state_at TIMESTAMP, dult_state TEXT, dult_state_at TIMESTAMP, identity_link_method TEXT, randomized INTEGER NOT NULL DEFAULT 0, adv_state TEXT, adv_state_at TIMESTAMP, auto_confidence TEXT, malformed_hits INTEGER NOT NULL DEFAULT 0, malformed_at TIMESTAMP, manual_confidence TEXT);
INSERT INTO "devices" VALUES('5E:87:E1:66:FD:88','epson','hikvision',NULL,0,'2026-10-25T00:05:20.500000','2026-10-29T00:40:00.500000',36,'camera',0,'["00000ba6-0000-1000-8000-00805f9b34fb", "00000753-0000-1000-8000-00805f9b34fb", "fe22", "1802", "fe2c", "0000180D-0000-1000-8000-00805F9B34FB", "00000001-ba2a-46c9-ae49-01b0961f68bb", "fca9", "0000038d-0000-1000-8000-00805f9b34fb", "0000feaa-0000-1000-8000-00805f9b34fb", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "fe15", "fd5e", "wifi-sig:optic-ssid", "0000FEEA-0000-1000-8000-00805F9B34FB"]','both',NULL,NULL,'garage
left',0,NULL,NULL,NULL,NULL,1,'{"60552": "0090e8ba1332a7bbf7", "41666": "54e8", "76": "10013a", "117": "4205bb40cc18", "3785": "c5", "65535": "b6", "8732": "861afa6d6bccf1", "6169": "", "1": "e19a137de64e", "10220": "03", "5436": "0eb676759bb58b", "2218": "2b641945339afdc60c11b71c1eea5e0c8192bec9f554d2e73b"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0d936bceafd0c0dc21ac174643c3b0e0020411f9580b86d6", "0000fe2c-0000-1000-8000-00805f9b34fb": "4a20424d313cb07223fff57f", "0000fe83-0000-1000-8000-00805f9b34fb": "72e2", "0000181a-0000-1000-8000-00805f9b34fb": "2faffaba7832b5a1148607daf9feca", "0000038d-0000-1000-8000-00805f9b34fb": "f243b904d4bbe0c5a9c648d6", "0000FE2C00001000800000805F9B34FB": "a16619", "0000feaa-0000-1000-8000-00805f9b34fb": "96533f7cd129bce0c3", "0000fe0700001000800000805f9b34fb": "f63f03"}',192,'2026-10-28T08:47:40.500000','AP-a1b2c3d4e5f6','{"action_code": 4, "activity": "unknown (0x04)", "screen_on": null, "primary_icloud_device": true, "airdrop_receiving": false, "wifi_on": false, "airpods_connected": false, "watch_locked": true, "auto_unlock_enabled": true}','2026-10-25T13:11:40.500000',NULL,NULL,'{"left": {"charging": true, "pct": null}, "right": {"charging": true, "pct": 117}}','2026-10-29T00:40:00.500000','{"message_type": 6}','2026-10-27T21:53:20.500000','{"model": "Acurite-Tower", "temperature_C": 0.9}','2026-10-27T18:03:00.500000',NULL,NULL,'irk',1,'[{"kind": "sensor", "title": "Govee thermometer", "rows": [["Temperature", "-60.0 \u00b0C"], ["Humidity", "50 %"], ["Battery", "50 %"]], "chip": "-60.0 \u00b0C \u00b7 50 %", "alert": false, "model": "Govee H5074"}]','2026-10-27T11:22:20.500000','medium',0,NULL,NULL);
INSERT INTO "devices" VALUES('04:B4:5B:A0:3A:25','SALTO SYSTEMS S.L.','chuango',NULL,0,'2026-10-25T00:06:20.500000','2026-10-28T19:09:40.500000',25,'attack',0,'["fe54", "wifi-sig:fleet-router-oui", "wifi-sig:pwnagotchi", "fc39", "wifi-sig:smart-setup-ssid", "00001809-0000-1000-8000-00805F9B34FB", "wifi-sig:drone-ssid", "D0611E78-0000-1000-8000-00805F9B34FB", "fe3e", "00000499-0000-1000-8000-00805f9b34fb", "0000FD84-0000-1000-8000-00805F9B34FB"]','both',NULL,NULL,NULL,0,NULL,NULL,NULL,NULL,2,'{"64962": "a014", "60552": "0021e1f078b7", "409": "65d3ad14", "12545": "28e1a63aabccbde79c1cc27d7296d6478e66b061965ca2a74e5f45de0a91c1", "117": "4205da0021e8", "62146": "0277", "1794": "d97f34f62e56e93312202088a705a8", "1494": "3ab2e9d454d72b", "1177": "0589361fd12f41939ac8832dbb82ea173f3fa13a70e02bf1", "2086": "821a06d45a384f6f21e221da2ad9a40f", "1": "a6", "754": "90e14b", "34817": "756ee5546d47d4700a", "2923": "30b520b7e5e2462e8ee3bd0ae2678d4d0660e5f302"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0d6345", "0000fe2c-0000-1000-8000-00805f9b34fb": "f95715", "0000fdcd-0000-1000-8000-00805f9b34fb": "e95a042efb00f47113020b30", "000003b1-0000-1000-8000-00805f9b34fb": "00"}',64,'2026-10-28T19:09:40.500000','tcl',NULL,NULL,NULL,NULL,'{"left": {"charging": true, "pct": null}, "right": {"charging": true, "pct": 76}}','2026-10-26T22:21:00.500000','{"message_type": 4}','2026-10-28T19:09:40.500000','{"model": "Acurite-Tower", "temperature_C": -2.7}','2026-10-28T04:30:20.500000',NULL,NULL,NULL,0,'[{"kind": "sensor", "title": "Qingping sensor", "rows": [["CO2", "12299 ppm"]], "chip": "12299 ppm", "alert": false, "model": "Qingping"}]','2026-10-27T01:54:40.500000','high',0,NULL,NULL);
INSERT INTO "devices" VALUES('0C:A1:45:D2:00:4A','Nokia Mobile Phones','iphone',NULL,0,'2026-10-25T00:12:20.500000','2026-10-28T12:52:40.500000',19,'vehicle',1,'["fea5", "fe96", "fe4a", "fd56", "0000308A-0000-1000-8000-00805F9B34FB", "wifi-sig:dashcam-oui", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "FD6F", "fe2c", "0000180d-0000-1000-8000-00805f9b34fb", "6E400001-B5A3-F393-E0A9-E50E24DCCA9E", "0000184E-0000-1000-8000-00805F9B34FB"]','both',NULL,2,'garage
left',0,NULL,NULL,NULL,NULL,3,'{"1": "16", "3244": "8b42fa", "76": "070400062070090057038a33100005", "65535": "03", "220": "b49a950235032153be", "3840": "3fcd", "1536": "00", "1172": "f63955"}','{"0000180D-0000-1000-8000-00805F9B34FB": "d7a0", "180f": "1dad", "0000fffa-0000-1000-8000-00805f9b34fb": "0da516e99911da9554de", "0000fcd2-0000-1000-8000-00805f9b34fb": "4022c642deb7", "0000ec88-0000-1000-8000-00805f9b34fb": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "0000181a-0000-1000-8000-00805f9b34fb": "5797921aac9800dbdfcc8d0f7b"}',64,'2026-10-28T09:55:00.500000','speaker-oui','{"action_code": 12, "activity": "unknown (0x0c)", "screen_on": null, "primary_icloud_device": true, "airdrop_receiving": false, "wifi_on": true, "airpods_connected": false, "watch_locked": true, "auto_unlock_enabled": true}','2026-10-28T09:55:00.500000',NULL,NULL,NULL,NULL,'{"message_type": 1}','2026-10-25T21:17:40.500000',NULL,NULL,NULL,NULL,NULL,0,'[{"kind": "bthome", "title": "BTHome sensor", "rows": [["Version", "2"], ["Moving", "198"]]}]','2026-10-27T23:50:20.500000','medium',1,'2026-10-26T10:35:20.500000','high');
INSERT INTO "devices" VALUES('04:54:3B:DE:37:CF','Ruuvi Innovations Ltd.','polar',NULL,0,'2026-10-25T00:32:20.500000','2026-10-28T22:48:20.500000',34,'attack',1,'["fe96", "abcd", "0000180D-0000-1000-8000-00805F9B34FB", "FD6F", "wifi-sig:flock-oui", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "fc25", "fcb4", "wifi-sig:router-ssid", "wifi-sig:pwnagotchi", "wifi-sig:fleet-router-oui", "0000013b-0000-1000-8000-00805f9b34fb", "000000d9-0000-1000-8000-00805f9b34fb", "fe30", "00000434-0000-1000-8000-00805f9b34fb", "0000060c-0000-1000-8000-00805f9b34fb", "wifi-sig:smart-setup-ssid", "00000826-0000-1000-8000-00805f9b34fb", "fce4", "fe54", "183a"]','both',NULL,NULL,NULL,0,'temp','2026-10-28T21:09:20.500000',NULL,NULL,3,'{"64432": "12235d7791cdae05b6a68873e31c83a1f4a2", "1177": "03232f28fbeda1875a8d5f14d2e1", "3411": "08d339c742", "1": "bace1717b9c7", "204": "5b4198", "76": "024dd6d5ba3cfe1f3f272fc6003e2a8a91ee493f80e230", "772": "1e46fa", "117": "4204af0170b9", "1104": "44", "2100": "8d", "19371": "cb", "220": "95bfd10916050ea8d6", "1021": "40", "65535": "03", "60552": "0073f9940812ec5fbe", "3014": "9064b318", "65132": "914f33e2c3", "221": "1b", "631": "d8", "2533": "44", "47554": "016b"}','{"0000FCB2-0000-1000-8000-00805F9B34FB": "2135", "0000fffa-0000-1000-8000-00805f9b34fb": "0def08d2e0e6d86c8b72e9e23a89ba6d365d7c61", "0000fe2c-0000-1000-8000-00805f9b34fb": "0bab06", "0000181a-0000-1000-8000-00805f9b34fb": "997a1f5d7d4368b2b432155d5f60e5", "000005a7-0000-1000-8000-00805f9b34fb": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"}',192,'2026-10-28T18:34:00.500000','Somfy RTS','{"action_code": 11, "activity": "recent interaction", "screen_on": null, "primary_icloud_device": false, "airdrop_receiving": true, "wifi_on": false, "airpods_connected": false, "watch_locked": false, "auto_unlock_enabled": true}','2026-10-26T03:18:00.500000','{"device_class": "unknown", "power": "on"}','2026-10-28T08:42:40.500000',NULL,NULL,'{"message_type": 0}','2026-10-28T18:34:00.500000',NULL,NULL,'{"network_id": 33, "near_owner": true}','2026-10-25T00:32:20.500000',NULL,0,'[{"kind": "sensor", "title": "Govee thermometer", "rows": [["Temperature", "-16.8 \u00b0C"], ["Humidity", "22 %"], ["Battery", "18 %"]], "chip": "-16.8 \u00b0C \u00b7 22 %", "alert": false, "model": "Govee H5074"}]','2026-10-28T09:54:00.500000','high',0,NULL,'high');
INSERT INTO "devices" VALUES('20:DA:45:0A:81:8B','Master Lock','immedia semiconductor',NULL,0,'2026-10-25T02:02:20.500000','2026-10-29T00:22:00.500000',26,'attack',1,'["00001108-0000-1000-8000-00805F9B34FB", "wifi-sig:dji-droneid", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "183a", "2A668FA4-2902-4468-8568-000010008000", "fc81", "0000180d-0000-1000-8000-00805f9b34fb", "wifi-sig:pwnagotchi"]','both',NULL,2,NULL,0,'off',NULL,NULL,NULL,NULL,'{"60552": "00c7a3249c14", "331": "ca2394ddcaeccfe572c6efb243380852d4f1ba96135839", "2504": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "302": "60f0e94f35f6840ddc480698c7", "76": "16", "1643": "23", "1275": "72", "3038": "b6", "117": "42052380076e"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0d9a0f48ae302d5e078ec6320531e15638bd6b02913b", "0000feaa-0000-1000-8000-00805f9b34fb": "40161fae2c6635bf754055fea84ce45f2defff2355bc0ffff526b5c87b794d031589", "0000fc58-0000-1000-8000-00805f9b34fb": "82f7", "0000fe95-0000-1000-8000-00805f9b34fb": "4000d51d3f0410024af6", "0000fcd2-0000-1000-8000-00805f9b34fb": "4000d7b2b8f2", "00000124-0000-1000-8000-00805f9b34fb": "00"}',192,'2026-10-29T00:22:00.500000','vantiva',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 0}','2026-10-28T23:30:40.500000','{"model": "Acurite-Tower", "temperature_C": 24.1}','2026-10-25T07:41:40.500000',NULL,NULL,NULL,0,'[{"kind": "sensor", "title": "Govee thermometer", "rows": [["Temperature", "18.3 \u00b0C"], ["Humidity", "31 %"], ["Battery", "67 %"]], "chip": "18.3 \u00b0C \u00b7 31 %", "alert": false, "model": "Govee H5074"}]','2026-10-28T16:32:20.500000','high',1,'2026-10-28T21:43:00.500000','high');
INSERT INTO "devices" VALUES('CD:5E:DF:7F:E2:35','Salutica Allied Solutions','macmini',NULL,0,NULL,'2026-10-29T01:10:00.500000',29,'attack',0,'["wifi-sig:camera-oui", "wifi-sig:pwnagotchi", "2141E110-0000-1000-8000-00805F9B34FB", "wifi-sig:axon-ssid", "0000181C-0000-1000-8000-00805F9B34FB", "6E400001-B5A3-F393-E0A9-E50E24DCCA9E", "00000001-ba2a-46c9-ae49-01b0961f68bb", "0000FFF6-0000-1000-8000-00805F9B34FB", "wifi-sig:axon-oui", "000003b1-0000-1000-8000-00805f9b34fb", "wifi-sig:speaker-oui", "D0611E78-0000-1000-8000-00805F9B34FB"]','both',NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,3,'{"23234": "01e7", "295": "040195d6d6f4b5b2a54046", "10526": "5f87baa80be6c6", "3900": "1a", "2409": "ea009234966836a7d759b0", "1177": "035c805a65c0d52f2aca6c43bfda", "2100": "e5", "3066": "e9", "65535": "c5", "2240": "f30f60", "2218": "06", "3014": "2fbe42655b98c95ff25e60d6e2ec092351cbd9c0f5b6b7467062", "1794": "6db002493e1790691e6ee4310c894918f966cd218b", "1": "80", "1437": "f8d522", "2923": "a848bd1bf754d5433c0c1ec4fa28c2303e07964a446891c40779", "76": "07000500", "3840": "58cd", "34817": "207b569ce87c3add4b", "117": "42048e41071b", "88": "00"}','{"0000fe95-0000-1000-8000-00805f9b34fb": "400086d525091048eaba", "0000fffa-0000-1000-8000-00805f9b34fb": "0d8a2d4034a1c523b90a2206", "0000fe2c-0000-1000-8000-00805f9b34fb": "abc73e", "00000bd3-0000-1000-8000-00805f9b34fb": ""}',192,'2026-10-28T02:47:00.500000','aeroplane',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 2, "auth_type": "network remote ID", "auth_page": 0, "auth_last_page": 52, "auth_length": 161, "auth_time": "2024-09-13T05:44:37Z"}','2026-10-29T01:10:00.500000','{"model": "Acurite-Tower", "temperature_C": 6.4}','2026-10-27T16:15:40.500000',NULL,NULL,NULL,0,'[{"kind": "sensor", "title": "Ruuvi tag", "rows": [["Temperature", "-0.9 \u00b0C"], ["Humidity", "46 %"], ["Pressure", "760.5 hPa"], ["Battery voltage", "49.11 V"]], "chip": "-0.9 \u00b0C \u00b7 46 %", "alert": false, "model": "RuuviTag"}]','2026-10-26T07:46:00.500000','high',1,'2026-10-28T15:31:00.500000',NULL);
INSERT INTO "devices" VALUES('F3:DB:AA:23:5D:01','Pitpatpet Ltd','emergency',NULL,0,'2026-10-25T03:12:20.500000','2026-10-29T00:34:00.500000',22,'attack',1,'["fedd", "wifi-sig:dashcam-oui", "wifi-sig:pwnagotchi", "00000620-0000-1000-8000-00805f9b34fb", "0000fffa-0000-1000-8000-00805f9b34fb", "wifi-sig:axon-ssid", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "fca9", "fc3d", "B5E22DE9-31EE-42AB-BE6A-9BE0837AA344", "fd2a", "wifi-sig:remote-id-fr", "00000040-0000-1000-8000-00805f9b34fb"]','both',NULL,2,'garage
left',0,'off',NULL,NULL,NULL,3,'{"566": "04", "3905": "d2", "65535": "c7", "369": "502b9feddf8610c32fda9a27", "3014": "c22076b1", "76": "09000005", "43981": "9f49", "7909": "ac50426855ffda", "117": "3a95", "2409": "958dad2d86714840544393", "220": "b49a950235032153be", "12545": "28e1a63aabccbde79c1cc27d7296d6478e66b061965ca2a74e5f45de0a91c1", "1794": "e00e12b6718ea8a2522433671b9fc080e0cf4083a8"}','{"00000006-0000-1000-8000-00805f9b34fb": "00", "0000fd4d-0000-1000-8000-00805f9b34fb": "5ff0", "0000fffa-0000-1000-8000-00805f9b34fb": "0dab2964", "0000fe2c-0000-1000-8000-00805f9b34fb": "0f0993"}',64,'2026-10-29T00:34:00.500000','extension frame','{"action_code": 13, "activity": "driving", "screen_on": null, "primary_icloud_device": true, "airdrop_receiving": false, "wifi_on": false, "airpods_connected": true, "watch_locked": true, "auto_unlock_enabled": false}','2026-10-28T00:52:20.500000',NULL,NULL,NULL,NULL,'{"message_type": 2, "auth_type": "reserved (6)", "auth_page": 4}','2026-10-29T00:32:40.500000',NULL,NULL,NULL,NULL,NULL,1,'[{"kind": "sensor", "title": "Oral-B toothbrush", "rows": [["State", "idle"], ["Brushing time", "3:33"]], "model": "Oral-B"}]','2026-10-27T22:39:20.500000','high',0,NULL,'high');
INSERT INTO "devices" VALUES('18:6F:8F:B3:6F:97','Ruuvi Innovations Ltd.','camera',NULL,0,'2026-10-25T03:18:00.500000','2026-10-28T21:02:20.500000',29,'network',1,'["00000124-0000-1000-8000-00805f9b34fb", "fedd", "wifi-sig:car-ssid", "wifi-sig:hidden-cam-ssid", "fdc7", "FD6F", "6E400001-B5A3-F393-E0A9-E50E24DCCA9E", "0000fd6f00001000800000805f9b34fb", "wifi-sig:elrs-ssid", "5B833E20-6BC7-4802-8E9A-723CECA4BD8F", "wifi-sig:fleet-router-oui", "wifi-sig:pwnagotchi", "_spotify-connect._tcp", "lorawan-operator", "0000FEAB-0000-1000-8000-00805F9B34FB", "fcb0", "wifi-sig:porkchop", "feb0", "fd4d", "6E40FEC1-0000-1000-8000-00805F9B34FB", "fe54"]','both',NULL,NULL,'garage
left',0,NULL,NULL,NULL,NULL,3,'{"1177": "0504bc2aea3b1e000000000000dfee140000ad88af0188aa", "76": "10012e", "3840": "42ab", "909": "ec0b1e9482d048314883", "61632": "22", "65535": "57", "2409": "2eae982e72280dfa94c91c", "117": "f4e0", "3990": "5b", "3226": "75", "3616": "3d84acea010aff4f86a57567db99b1be2a", "1": "6b9f20767f5d", "196": "00", "2739": "cc192e5902242f", "220": "7ea73707c4012dcd21", "1210": "6e", "2218": "060065396134"}','{"0000FCB2-0000-1000-8000-00805F9B34FB": "2ae7f0", "0000fcb2-0000-1000-8000-00805f9b34fb": "86c2c902", "0000feaa-0000-1000-8000-00805f9b34fb": "074569", "0000fe2c-0000-1000-8000-00805f9b34fb": "50d858", "0000fe95-0000-1000-8000-00805f9b34fb": "4000df57ff0810489c", "0000fffa-0000-1000-8000-00805f9b34fb": "0d0b27532af2d55fbe6a797756f4d22c040af7", "00000969-0000-1000-8000-00805f9b34fb": "5386a7", "0000fcd2-0000-1000-8000-00805f9b34fb": "404404e1de91"}',192,'2026-10-28T20:21:20.500000','taser international',NULL,NULL,'{"device_class": "unknown", "power": "on"}','2026-10-25T21:16:20.500000',NULL,NULL,'{"message_type": 2, "auth_type": "specific method", "auth_page": 3}','2026-10-28T20:21:20.500000',NULL,NULL,'{"network_id": 42, "near_owner": true}','2026-10-25T05:59:20.500000',NULL,0,'[{"kind": "sensor", "title": "Ruuvi tag", "rows": [["Temperature", "6.1 \u00b0C"], ["Humidity", "27 %"], ["Pressure", "651.3 hPa"], ["Battery voltage", "3.39 V"], ["Movements", "20"]], "chip": "6.1 \u00b0C \u00b7 27 %", "alert": false, "model": "RuuviTag"}]','2026-10-28T09:03:40.500000','high',1,'2026-10-26T14:11:00.500000',NULL);
INSERT INTO "devices" VALUES('FB:C0:E9:61:B7:3E','Apple, Inc.','AirPods (1st generation)',NULL,0,'2026-10-25T04:18:20.500000','2026-10-29T00:39:00.500000',25,'audio',0,'["fea5", "fc8f", "FD6F", "0000fd6f00001000800000805f9b34fb", "00000196-0000-1000-8000-00805f9b34fb", "0000180D-0000-1000-8000-00805F9B34FB", "abcd", "0000180d-0000-1000-8000-00805f9b34fb", "180f", "0000A201-0000-1000-8000-00805F9B34FB", "fe22", "1846"]','both',NULL,NULL,NULL,0,NULL,NULL,NULL,NULL,3,'{"76": "61dc37", "3840": "e5e9", "3172": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "12546": "143c9c4a502b66c006436f394627565f46ef9891a29a3febc04b3bde48", "427": "449cc0696d6d24eedf5b9a3f7a26", "1177": "0523cd2c3ffc8ea635aba1afc6db0660982c2b85176eede3", "3625": "36afcb4ed5", "911": "0bae3ae7e734a2c23e0a", "60552": "001d4404ca5e", "1422": "f9521a", "527": "4c714d", "3460": "07", "23230": "3d", "65535": "68", "107": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "34817": "625a454d56d05f178d", "220": "64c18107b20931e92b", "12416": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"}','{"0000181a00001000800000805f9b34fb": "36cb03", "0000fe95-0000-1000-8000-00805f9b34fb": "4000c679a7041002225a", "0000180d-0000-1000-8000-00805f9b34fb": "0c58", "fe2c": "6ab7", "0000fffa-0000-1000-8000-00805f9b34fb": "0d396cc7cd3dc6abb41e", "0000FE2C-0000-1000-8000-00805F9B34FB": "85bca0", "0000fe2c-0000-1000-8000-00805f9b34fb": "dac5", "0000feaa-0000-1000-8000-00805f9b34fb": "88ea114edab56e09629d3af38e966400ec1df37eec4797"}',64,'2026-10-28T12:41:00.500000','Mesh Radio','{"action_code": 6, "activity": "unknown (0x06)", "screen_on": null, "primary_icloud_device": false, "airdrop_receiving": false, "wifi_on": false, "airpods_connected": false, "watch_locked": true, "auto_unlock_enabled": true}','2026-10-28T09:49:00.500000',NULL,NULL,NULL,NULL,'{"message_type": 6}','2026-10-28T16:02:00.500000','{"model": "Acurite-Tower", "temperature_C": 14.3}','2026-10-26T06:52:40.500000',NULL,NULL,NULL,1,'[{"kind": "sensor", "title": "Ruuvi tag", "rows": [["Temperature", "45.8 \u00b0C"], ["Humidity", "28 %"], ["Pressure", "1146.5 hPa"], ["Battery voltage", "3.35 V"], ["Movements", "96"]], "chip": "45.8 \u00b0C \u00b7 28 %", "alert": false, "model": "RuuviTag"}]','2026-10-26T01:01:00.500000','high',0,NULL,NULL);
INSERT INTO "devices" VALUES('6A:50:45:1B:C4:00','Nokia Mobile Phones','acer',NULL,0,'2026-10-25T04:48:20.500000','2026-10-29T01:12:00.500000',18,'attack',0,'["6E400001-B5A3-F393-E0A9-E50E24DCCA9E", "0000180D-0000-1000-8000-00805F9B34FB", "fe2c", "0000087f-0000-1000-8000-00805f9b34fb", "fe83", "wifi-sig:flock-ssid", "wifi-sig:pwnagotchi", "00000434-0000-1000-8000-00805f9b34fb", "0000FD6F-0000-1000-8000-00805F9B34FB", "000005eb-0000-1000-8000-00805f9b34fb"]','both',NULL,1,'garage
left',0,'off',NULL,NULL,NULL,NULL,'{"1": "3036f2a34b9d", "3707": "878487", "76": "029e25cf69318855e018ddadbf4bb7e7596a4e940516ee", "15342": "2e", "56999": "6b", "65535": "c4", "34817": "ac99899005ffbc132b", "1177": "0366bb4ecc6a54c833e64377b969", "196": "fcf1a2d3c70f5ad591c9b4", "421": "f1", "2168": "", "117": "420400a8607f", "2218": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0de24a451a51b23cdc25f5333641786edc5108", "0000014b-0000-1000-8000-00805f9b34fb": "00", "0000fdcd-0000-1000-8000-00805f9b34fb": "0982bc4aeb41f2f152cfb4ae", "0000181a-0000-1000-8000-00805f9b34fb": "c74f84708863004b5370b83c81", "00000977-0000-1000-8000-00805f9b34fb": "c6fb4e4604", "000005d6-0000-1000-8000-00805f9b34fb": "e5f540108c77f4ddc0a16dd5fec5222e8a6cb11af371a06acccfbd07"}',192,'2026-10-28T00:32:20.500000','HC-03',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 4, "operator_latitude": 101.831913, "operator_longitude": 87.1704028, "operator_location": "pilot (live GNSS)"}','2026-10-28T04:28:40.500000',NULL,NULL,NULL,NULL,NULL,1,'[{"kind": "sensor", "title": "Ruuvi tag", "rows": [["Temperature", "-59.8 \u00b0C"], ["Humidity", "51 %"], ["Pressure", "1023.3 hPa"], ["Battery voltage", "47.47 V"]], "chip": "-59.8 \u00b0C \u00b7 51 %", "alert": false, "model": "RuuviTag"}]','2026-10-29T01:12:00.500000','high',1,'2026-10-25T04:48:20.500000','high');
INSERT INTO "devices" VALUES('34:70:C8:73:F4:3C','dormakaba Holding AG','wh65',NULL,0,'2026-10-25T07:39:40.500000','2026-10-29T00:33:00.500000',24,'attack',1,'["0000FEF3-0000-1000-8000-00805F9B34FB", "0000060c-0000-1000-8000-00805f9b34fb", "0000fe6c-0000-1000-8000-00805f9b34fb", "wifi-sig:fleetcam-oui", "wifi-sig:pwnagotchi", "00000087-0000-1000-8000-00805f9b34fb", "89D3502B-0000-1000-8000-00805F9B34FB", "fd5e"]','both',NULL,1,'garage
left',0,'temp','2026-10-25T21:16:40.500000',NULL,NULL,2,'{"3172": "4afb41bf81014c81fe01a941b2a64e7ade", "47586": "78", "1704": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "76": "05000703010f200005", "117": "4205db0182b6", "4345": "08e648fdf4", "1": "b8", "911": "a6153e", "6": "f022", "196": "1da35017e2401909d8003ea7", "220": "aa56b04e095660dd85", "60552": "0098da963eabb13a7f", "65535": "b55a", "47554": "0141", "845": "d35f3e9e"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0ddf56f7", "00000087-0000-1000-8000-00805f9b34fb": "", "0000fcd2-0000-1000-8000-00805f9b34fb": "4028d5c05acf", "0000fdc5-0000-1000-8000-00805f9b34fb": "ee28", "0000fe95-0000-1000-8000-00805f9b34fb": "4000e96e6108100100"}',64,'2026-10-28T17:53:40.500000','Seiko Epson Corporation',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 5}','2026-10-27T22:08:20.500000','{"model": "Acurite-Tower", "temperature_C": -0.6}','2026-10-27T15:30:40.500000',NULL,NULL,NULL,0,'[{"kind": "sensor", "title": "Xiaomi sensor", "rows": [["Soil moisture", "0 %"], ["Product id", "0x6EE9"]], "chip": "soil 0 %", "alert": false}]','2026-10-28T20:11:20.500000','high',0,NULL,'high');
INSERT INTO "devices" VALUES('24:BE:72:DB:22:2B','Samsung Electronics Co. Ltd.','gyroplane',NULL,0,'2026-10-25T08:42:00.500000','2026-10-28T23:40:40.500000',28,'attack',0,'["00000b99-0000-1000-8000-00805f9b34fb", "fce1", "wifi-sig:drone-oui", "wifi-sig:pwnagotchi", "0000FE33-0000-1000-8000-00805F9B34FB", "0000070a-0000-1000-8000-00805f9b34fb", "wifi-sig:fleetcam-oui", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid"]','both',NULL,1,'garage
left',0,NULL,NULL,NULL,NULL,3,'{"117": "0a13", "3616": "93bc26c988eaa3a1b221250da7c94e1a0f257e1fd9f62c4ba544976ccc92", "331": "bf", "1076": "338b3496", "2053": "df", "65535": "53", "2504": "71e4f568", "76": "070701ffff2d8b5ac51602cd5f", "10178": "85fe", "6": "73d3", "1794": "69e47ec0d03a0656dfadc39548baa64c5c7f9b7bfa", "34817": "0ea643da031bab7cfa", "2409": "eae1aea090966d3cad39b0"}','{"00000006-0000-1000-8000-00805f9b34fb": "e21e20dadefe6a76f52b576efbecd8b520f74edf2721122ff0fc", "0000fffa-0000-1000-8000-00805f9b34fb": "0d5a0c", "0000fe95-0000-1000-8000-00805f9b34fb": "40001fa2c609103858f0", "0000fd5000001000800000805f9b34fb": "db4a0d", "00000e20-0000-1000-8000-00805f9b34fb": "3d84acea010aff4f86a57567db99b1be2a", "0000feaa-0000-1000-8000-00805f9b34fb": "402610daa78fecef88beb6e7c2afae5541b1a551", "0000fe2c-0000-1000-8000-00805f9b34fb": "95e790"}',64,'2026-10-27T23:09:20.500000','Atrius cart tag',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 0}','2026-10-27T08:24:00.500000','{"model": "Acurite-Tower", "temperature_C": 12.4}','2026-10-25T11:04:20.500000',NULL,NULL,NULL,0,NULL,NULL,'high',0,NULL,NULL);
INSERT INTO "devices" VALUES('70:94:81:0D:37:44','XUNTONG','Generic Attribute',NULL,0,'2026-10-25T12:29:40.500000','2026-10-28T19:41:00.500000',24,'camera',1,'["00000520-0000-1000-8000-00805f9b34fb", "fe4a", "0000038f-0000-1000-8000-00805f9b34fb", "0000ffff-0000-1000-8000-00805f9b34fb", "6A4E3200-0000-1000-8000-00805F9B34FB", "0000fd6f00001000800000805f9b34fb", "0000180d-0000-1000-8000-00805f9b34fb", "fda8", "fdaf", "fd8a", "fd3d", "wifi-sig:shotspotter-oui", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid", "fc90", "fe30"]','both',NULL,2,NULL,0,'temp','2026-10-26T23:36:00.500000',NULL,NULL,3,'{"2504": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "65535": "50", "3634": "00", "1947": "03", "76": "0c0002115993a94c7d974df79abfe493bfd5d000780502a922", "64": "0f3af126", "117": "42058a40b6e3", "3344": "5e", "34043": "84", "220": "89693230e36a67e82e", "6": "8e0a", "1177": "038383fb7882189ab7dfba496b47", "60552": "00abc57f7c3d", "2409": "579d9523015752d1022064", "845": "5bfb1d55", "5436": "0e127f9cb551b2"}','{"0000fffa-0000-1000-8000-00805f9b34fb": "0d3a6752a6d9dc01fb9b185497eca97472e931", "0000181200001000800000805f9b34fb": "bfd42a", "0000feaa-0000-1000-8000-00805f9b34fb": "4130bce0da66a6a282de6d18461779482994adaf0a", "00003101-0000-1000-8000-00805f9b34fb": "00", "0000FE2C00001000800000805F9B34FB": "6480a7", "fe2c": "6d11411c", "0000fe95-0000-1000-8000-00805f9b34fb": "40000346480410be684f", "0000fcb2-0000-1000-8000-00805f9b34fb": "dc526e06", "00000909-0000-1000-8000-00805f9b34fb": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "0000fcd2-0000-1000-8000-00805f9b34fb": "401ba2e0281d"}',64,'2026-10-28T02:34:00.500000','tello-',NULL,NULL,NULL,NULL,NULL,NULL,'{"message_type": 6}','2026-10-27T18:02:00.500000','{"model": "Acurite-Tower", "temperature_C": 9.4}','2026-10-27T05:19:00.500000','{"network_id": 220, "near_owner": false}','2026-10-27T07:07:00.500000',NULL,0,'[{"kind": "bthome", "title": "BTHome sensor", "rows": [["Version", "2"], ["Garage door", "162"]]}]','2026-10-28T19:41:00.500000','high',0,NULL,NULL);
INSERT INTO "devices" VALUES('ZZ:ZZ',NULL,NULL,NULL,NULL,'2026-10-25T01:00:00',NULL,0,NULL,0,NULL,'zigbee',NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL,NULL,NULL,0,NULL,NULL);
INSERT INTO "devices" VALUES('11:22:33:44:55:66',NULL,NULL,NULL,1,'never','2026-10-25T02:30:00',0,NULL,0,'oops',NULL,NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,NULL,'{"x": "00"}',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL,NULL,NULL,0,NULL,NULL);
CREATE TABLE ear_heard (
    mac TEXT NOT NULL,
    ear_id INTEGER NOT NULL,
    listener TEXT NOT NULL,
    last_heard TEXT NOT NULL,
    last_rssi INTEGER,
    best_rssi INTEGER,
    hits INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (mac, ear_id, listener)
) WITHOUT ROWID;
INSERT INTO "ear_heard" VALUES('04:54:3B:DE:37:CF',1,'wifi','2026-10-28T12:51:00',-60,-50,2);
INSERT INTO "ear_heard" VALUES('04:B4:5B:A0:3A:25',1,'ble','2026-10-25T23:50:00',-60,-50,2);
INSERT INTO "ear_heard" VALUES('04:B4:5B:A0:3A:25',99,'ble','2026-10-25T03:00:00',NULL,NULL,1);
INSERT INTO "ear_heard" VALUES('0C:A1:45:D2:00:4A',1,'ble','2026-10-27T01:14:40',-60,-50,2);
INSERT INTO "ear_heard" VALUES('0C:A1:45:D2:00:4A',1,'wifi','2026-10-25T18:36:00',-60,-50,2);
INSERT INTO "ear_heard" VALUES('24:BE:72:DB:22:2B',1,'ble','2026-10-25T22:32:20',-60,-50,2);
INSERT INTO "ear_heard" VALUES('34:70:C8:73:F4:3C',1,'ble','2026-10-26T06:58:00',-60,-50,2);
INSERT INTO "ear_heard" VALUES('34:70:C8:73:F4:3C',1,'wifi','2026-10-28T10:31:00',-60,-50,6);
INSERT INTO "ear_heard" VALUES('5E:87:E1:66:FD:88',1,'ble','2026-10-27T02:35:20',-60,-50,2);
INSERT INTO "ear_heard" VALUES('5E:87:E1:66:FD:88',1,'wifi','2026-10-25T19:57:40',-60,-50,2);
INSERT INTO "ear_heard" VALUES('6A:50:45:1B:C4:00',1,'ble','2026-10-27T06:50:40',-60,-50,2);
INSERT INTO "ear_heard" VALUES('6A:50:45:1B:C4:00',1,'wifi','2026-10-27T02:34:40',-60,-50,2);
INSERT INTO "ear_heard" VALUES('70:94:81:0D:37:44',1,'ble','2026-10-26T13:29:00',-60,-50,2);
INSERT INTO "ear_heard" VALUES('CD:5E:DF:7F:E2:35',1,'ble','2026-10-26T14:11:20',-60,-50,2);
INSERT INTO "ear_heard" VALUES('CD:5E:DF:7F:E2:35',1,'wifi','2026-10-28T05:56:20',-60,-50,2);
INSERT INTO "ear_heard" VALUES('F3:DB:AA:23:5D:01',1,'wifi','2026-10-28T17:48:20',-60,-50,4);
INSERT INTO "ear_heard" VALUES('FB:C0:E9:61:B7:3E',1,'ble','2026-10-28T04:50:20',-60,-50,2);
CREATE TABLE ears (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    token_hint TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    last_contact TEXT,
    last_address TEXT,
    software TEXT,
    heard_total INTEGER NOT NULL DEFAULT 0
, zone TEXT, ring TEXT, rssi_offsets TEXT);
INSERT INTO "ears" VALUES(1,'garden','hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh','abcd',1,'2026-10-25T00:00:00','2026-10-28T17:48:20','10.0.0.9','ear/1.0',57,NULL,NULL,NULL);
CREATE TABLE hourly_seen (
    hour TEXT NOT NULL,      -- local time, "YYYY-MM-DDTHH"
    mac TEXT NOT NULL,
    PRIMARY KEY (hour, mac)
) WITHOUT ROWID;
INSERT INTO "hourly_seen" VALUES('2026-10-25T00','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-25T00','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-25T00','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T00','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T01','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T02','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T02','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T02','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T03','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-25T03','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T03','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T03','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-25T04','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-25T04','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T04','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T05','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-25T05','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T05','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T06','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T06','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T07','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T07','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-25T07','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-25T08','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T08','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T08','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-25T08','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T08','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T09','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T09','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T10','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-25T10','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-25T11','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-25T12','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T13','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T13','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T13','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T13','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-25T14','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-25T14','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T14','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T15','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T15','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T16','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-25T16','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T17','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T17','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-25T17','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T18','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T18','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T18','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T18','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-25T19','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-25T19','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T19','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-25T20','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-25T20','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T20','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T20','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-25T21','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-25T22','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-25T22','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T22','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-25T23','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-25T23','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-26T00','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T00','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-26T01','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-26T01','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T01','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-26T02','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-26T03','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-26T04','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T04','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T04','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T04','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-26T04','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-26T05','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T05','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T05','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T05','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-26T06','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T06','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T06','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-26T07','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-26T08','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T08','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T08','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-26T08','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-26T09','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T09','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T09','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-26T10','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-26T10','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T11','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T11','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T11','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-26T12','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T12','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-26T13','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-26T13','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-26T14','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-26T14','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T15','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-26T16','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-26T16','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T16','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T16','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-26T17','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T17','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T18','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T19','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T19','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-26T19','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-26T20','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-26T21','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-26T22','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-26T22','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-26T22','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-26T22','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-26T23','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T00','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-27T00','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T01','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T01','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T02','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T02','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T03','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T03','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T04','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T04','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T04','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T05','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T06','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T06','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T06','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T07','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-27T07','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T07','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T07','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T08','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T08','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T08','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T08','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-27T09','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-27T10','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-27T10','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T10','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T10','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T10','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-27T11','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-27T11','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T11','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T12','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-27T12','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T12','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T12','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T13','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-27T14','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-27T14','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T15','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T15','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T16','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-27T16','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T16','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T17','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-27T18','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-27T19','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T19','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T19','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T20','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-27T21','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-27T21','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-27T21','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-27T21','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-27T22','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-27T22','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-27T23','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-27T23','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-27T23','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-27T23','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-28T00','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-28T00','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-28T00','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T00','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T01','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T01','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-28T01','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-28T01','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-28T02','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T03','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T03','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T03','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T04','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-28T04','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T04','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-28T05','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-28T05','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-28T05','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T06','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T06','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-28T07','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T08','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T08','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-28T08','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-28T09','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T09','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-28T09','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T09','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T11','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T11','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T12','0C:A1:45:D2:00:4A');
INSERT INTO "hourly_seen" VALUES('2026-10-28T12','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T12','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T12','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T13','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T13','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T13','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-28T15','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T15','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('2026-10-28T15','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T16','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T16','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T17','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-28T17','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-28T18','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T18','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T19','04:B4:5B:A0:3A:25');
INSERT INTO "hourly_seen" VALUES('2026-10-28T19','70:94:81:0D:37:44');
INSERT INTO "hourly_seen" VALUES('2026-10-28T20','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T20','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-28T20','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-28T21','18:6F:8F:B3:6F:97');
INSERT INTO "hourly_seen" VALUES('2026-10-28T21','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T21','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T22','04:54:3B:DE:37:CF');
INSERT INTO "hourly_seen" VALUES('2026-10-28T23','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T23','24:BE:72:DB:22:2B');
INSERT INTO "hourly_seen" VALUES('2026-10-28T23','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-29T00','20:DA:45:0A:81:8B');
INSERT INTO "hourly_seen" VALUES('2026-10-29T00','34:70:C8:73:F4:3C');
INSERT INTO "hourly_seen" VALUES('2026-10-29T00','5E:87:E1:66:FD:88');
INSERT INTO "hourly_seen" VALUES('2026-10-29T00','F3:DB:AA:23:5D:01');
INSERT INTO "hourly_seen" VALUES('2026-10-29T00','FB:C0:E9:61:B7:3E');
INSERT INTO "hourly_seen" VALUES('2026-10-29T01','6A:50:45:1B:C4:00');
INSERT INTO "hourly_seen" VALUES('2026-10-29T01','CD:5E:DF:7F:E2:35');
INSERT INTO "hourly_seen" VALUES('garbage','24:BE:72:DB:22:2B');
CREATE TABLE identities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
INSERT INTO "identities" VALUES(1,'IRK: key0','2026-10-24 21:00:00');
INSERT INTO "identities" VALUES(2,'Car','2026-10-24 21:00:00');
INSERT INTO "identities" VALUES(3,'Pat','2026-10-24 21:00:00');
CREATE TABLE irk_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    label TEXT NOT NULL,
    irk_hex TEXT NOT NULL UNIQUE,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
INSERT INTO "irk_keys" VALUES(1,'key0','d075cdf63e394fd3952adc9dff6afcf3','2026-10-24 21:00:01');
INSERT INTO "irk_keys" VALUES(2,'key1','b8514f865a2a8a58ba07f2ab9a1b1a0f','2026-10-24 21:00:01');
CREATE TABLE mesh_hits (
    network TEXT NOT NULL,
    node TEXT NOT NULL,
    ts TEXT NOT NULL,
    PRIMARY KEY (network, node, ts)
) WITHOUT ROWID;
INSERT INTO "mesh_hits" VALUES('meshcore','!cd02138c','2026-10-24T23:28');
INSERT INTO "mesh_hits" VALUES('meshcore','!4ba0ecab','2026-10-25T03:27');
INSERT INTO "mesh_hits" VALUES('meshcore','!e0c528ff','2026-10-25T03:27');
INSERT INTO "mesh_hits" VALUES('meshcore','!8aa5bdee','2026-10-25T03:28');
INSERT INTO "mesh_hits" VALUES('aprs','!f47ceaaf','2026-10-25T14:29');
INSERT INTO "mesh_hits" VALUES('meshtastic','!4ba0ecab','2026-10-25T16:54');
INSERT INTO "mesh_hits" VALUES('meshtastic','!cd02138c','2026-10-25T16:54');
INSERT INTO "mesh_hits" VALUES('meshtastic','!e0c528ff','2026-10-25T16:54');
INSERT INTO "mesh_hits" VALUES('meshtastic','!e0c528ff','2026-10-26T04:20');
INSERT INTO "mesh_hits" VALUES('meshtastic','!f47ceaaf','2026-10-26T04:20');
INSERT INTO "mesh_hits" VALUES('meshtastic','!cd02138c','2026-10-26T04:21');
INSERT INTO "mesh_hits" VALUES('meshcore','!4ba0ecab','2026-10-27T15:59');
INSERT INTO "mesh_hits" VALUES('meshtastic','!e0c528ff','2026-10-28T16:00');
INSERT INTO "mesh_hits" VALUES('aprs','!4ba0ecab','2026-10-28T19:21');
INSERT INTO "mesh_hits" VALUES('aprs','!cd02138c','2026-10-28T19:21');
INSERT INTO "mesh_hits" VALUES('meshtastic','!cd02138c','2026-10-28T22:17');
INSERT INTO "mesh_hits" VALUES('aprs','!f47ceaaf','2026-10-28T23:17');
INSERT INTO "mesh_hits" VALUES('aprs','!f47ceaaf','2026-10-28T23:21');
INSERT INTO "mesh_hits" VALUES('aprs','!f47ceaaf','2026-10-29T00:20');
CREATE TABLE mesh_links (
    network TEXT NOT NULL,
    a TEXT NOT NULL,
    b TEXT NOT NULL,
    packets INTEGER NOT NULL DEFAULT 0,
    last_seen TEXT,
    snr REAL,
    PRIMARY KEY (network, a, b)
) WITHOUT ROWID;
INSERT INTO "mesh_links" VALUES('aprs','!cd02138c','!f47ceaaf',32,'2026-09-30T01:22:40.500000',NULL);
INSERT INTO "mesh_links" VALUES('meshcore','!e0c528ff','me',4,'2026-10-26T23:57:20.500000',NULL);
INSERT INTO "mesh_links" VALUES('meshcore','zz','aa',1,'2026-10-25T01:00:00',NULL);
INSERT INTO "mesh_links" VALUES('meshtastic','!4ba0ecab','me',9,'2026-10-26T10:25:20.500000',1.5);
CREATE TABLE mesh_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    received_at TIMESTAMP NOT NULL,
    network TEXT NOT NULL,
    channel TEXT,
    channel_idx INTEGER,
    sender_id TEXT,
    sender_name TEXT,
    text TEXT NOT NULL,
    rssi REAL,
    snr REAL,
    hops INTEGER
, repeats INTEGER NOT NULL DEFAULT 0, path TEXT);
INSERT INTO "mesh_messages" VALUES(16,'2026-10-26T18:30:00.500000','meshtastic','#test',151,'!f47ceaaf','hello','back\slash Hola',NULL,-4.25,0,0,'a1,b2');
INSERT INTO "mesh_messages" VALUES(17,'2026-10-26T22:41:00.500000','meshtastic','APRS',175,'!e0c528ff','50%','ping',-45.0,5.25,NULL,0,NULL);
INSERT INTO "mesh_messages" VALUES(18,'2026-10-27T00:37:40.500000','aprs','#test',54,'!4ba0ecab','a_b','ÆØÅ back\slash',-51.0,6.5,1,0,NULL);
INSERT INTO "mesh_messages" VALUES(19,'2026-10-27T08:29:00.500000','meshtastic','LongFast',179,NULL,'hello','hello',-109.0,-12.75,NULL,0,NULL);
INSERT INTO "mesh_messages" VALUES(20,'2026-10-27T13:20:20.500000','meshtastic','APRS',54,'!8aa5bdee','back\slash','hello ping 50%',-88.0,NULL,NULL,0,NULL);
INSERT INTO "mesh_messages" VALUES(21,'2026-10-28T06:04:20.500000','meshcore','#test',143,'!4ba0ecab',NULL,'hello',-104.0,-12.5,5,0,NULL);
INSERT INTO "mesh_messages" VALUES(22,'2026-10-28T09:48:40.500000','meshtastic','Public',248,'!cd02138c','QSL','hello a_b',NULL,-19.25,NULL,0,NULL);
INSERT INTO "mesh_messages" VALUES(23,'2026-10-28T17:32:20.500000','meshcore','Public',73,NULL,'net','net a_b ping',-85.0,NULL,1,0,NULL);
INSERT INTO "mesh_messages" VALUES(24,'2026-10-28T19:11:00.500000','aprs','LongFast',199,NULL,'ÆØÅ','net',-58.0,NULL,NULL,0,'a1,b2');
INSERT INTO "mesh_messages" VALUES(25,'2026-10-29T00:20:40.500000','aprs','LongFast',232,NULL,'50%','a_b ping back\slash',NULL,-18.0,NULL,0,'a1,b2');
INSERT INTO "mesh_messages" VALUES(26,'2026-10-25T02:40:00','meshtastic',NULL,NULL,NULL,NULL,'late',NULL,NULL,NULL,0,NULL);
INSERT INTO "mesh_messages" VALUES(27,'2026-10-25T02:20:00','meshtastic',NULL,NULL,NULL,NULL,'later',NULL,NULL,NULL,0,NULL);
CREATE TABLE mesh_nodes (
    network TEXT NOT NULL,
    node TEXT NOT NULL,
    name TEXT,
    short_name TEXT,
    role TEXT,
    lat REAL,
    lon REAL,
    public_key TEXT,
    first_seen TIMESTAMP,
    last_seen TIMESTAMP,
    packets INTEGER NOT NULL DEFAULT 0,
    rssi REAL,
    best_rssi REAL,
    snr REAL,
    hops INTEGER,
    min_hops INTEGER, hw TEXT, battery REAL, voltage REAL, ch_util REAL, air_util REAL, temp REAL, humidity REAL, uptime REAL, telemetry_at TEXT,
    PRIMARY KEY (network, node)
);
INSERT INTO "mesh_nodes" VALUES('meshtastic','!8aa5bdee','ÆØÅ','BW','client',61.2185,-32.5627,'abababababababababababababababababababababababababababababababab','2026-10-27T00:06:20.500000','2026-10-28T00:06:20.500000',346,-57.0,NULL,NULL,NULL,0,'TBEAM',NULL,68.1,NULL,19.6,NULL,NULL,NULL,'2026-10-28T05:51:20.500000');
INSERT INTO "mesh_nodes" VALUES('meshtastic','!4ba0ecab',NULL,NULL,NULL,NULL,-136.3258,NULL,'2026-10-26T17:36:00.500000','2026-10-27T17:36:00.500000',292,-128.0,-50.0,2.25,NULL,0,'TBEAM',NULL,NULL,3.5,NULL,45.5,10.4,18.0,NULL);
INSERT INTO "mesh_nodes" VALUES('meshtastic','!e0c528ff','Hola','BW',NULL,32.0953,-85.6688,NULL,'2026-10-26T15:27:00.500000','2026-10-27T15:27:00.500000',287,NULL,NULL,2.25,4,NULL,NULL,86.6,NULL,91.0,NULL,43.3,63.7,6.0,'2026-10-28T20:11:00.500000');
CREATE TABLE mesh_positions (
    network TEXT NOT NULL,
    node TEXT NOT NULL,
    ts TEXT NOT NULL,
    lat REAL NOT NULL,
    lon REAL NOT NULL,
    PRIMARY KEY (network, node, ts)
) WITHOUT ROWID;
INSERT INTO "mesh_positions" VALUES('aprs','!4ba0ecab','2026-10-25T02:41:50.500000',14.717,22.0005);
INSERT INTO "mesh_positions" VALUES('aprs','!4ba0ecab','2026-10-26T19:12:11.500000',21.0656,109.3094);
INSERT INTO "mesh_positions" VALUES('aprs','!8aa5bdee','2026-10-25T02:41:57.500000',62.4085,-14.5823);
INSERT INTO "mesh_positions" VALUES('aprs','!cd02138c','2026-10-26T20:11:45.500000',32.3667,-16.1951);
INSERT INTO "mesh_positions" VALUES('aprs','!e0c528ff','2026-10-26T12:39:02.500000',-57.8087,-6.7347);
INSERT INTO "mesh_positions" VALUES('aprs','!f47ceaaf','2026-10-26T13:39:31.500000',-8.3353,-133.434);
INSERT INTO "mesh_positions" VALUES('meshtastic','!cd02138c','2026-10-25T21:09:19.500000',-86.5253,68.1009);
CREATE TABLE mesh_signal (
    network TEXT NOT NULL,
    ts TEXT NOT NULL,
    packets INTEGER NOT NULL DEFAULT 0,
    rssi_sum REAL NOT NULL DEFAULT 0,
    rssi_n INTEGER NOT NULL DEFAULT 0,
    rssi_min REAL,
    rssi_max REAL,
    snr_sum REAL NOT NULL DEFAULT 0,
    snr_n INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (network, ts)
) WITHOUT ROWID;
INSERT INTO "mesh_signal" VALUES('aprs','2026-10-25T14:29',1,-81.0,1,-81.0,-81.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('aprs','2026-10-28T19:21',6,0.0,0,NULL,NULL,2.5,1);
INSERT INTO "mesh_signal" VALUES('aprs','2026-10-28T23:17',2,-89.0,1,-89.0,-89.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('aprs','2026-10-28T23:21',3,-59.0,1,-59.0,-59.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('aprs','2026-10-29T00:20',5,-67.0,1,-67.0,-67.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshcore','2026-10-24T23:28',4,-59.0,1,-59.0,-59.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshcore','2026-10-25T03:27',1,0.0,0,NULL,NULL,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshcore','2026-10-25T03:28',6,-52.0,1,-52.0,-52.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshcore','2026-10-27T15:59',4,-130.0,1,-130.0,-130.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshtastic','2026-10-25T16:54',7,-99.0,1,-99.0,-99.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshtastic','2026-10-26T04:20',6,-62.0,1,-62.0,-62.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshtastic','2026-10-26T04:21',8,0.0,0,NULL,NULL,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshtastic','2026-10-28T16:00',8,-80.0,1,-80.0,-80.0,2.5,1);
INSERT INTO "mesh_signal" VALUES('meshtastic','2026-10-28T22:17',8,-61.0,1,-61.0,-61.0,2.5,1);
CREATE TABLE mesh_telemetry (
    network TEXT NOT NULL,
    node TEXT NOT NULL,
    ts TEXT NOT NULL,
    battery REAL, voltage REAL, ch_util REAL, air_util REAL, temp REAL, humidity REAL, uptime REAL,
    PRIMARY KEY (network, node, ts)
) WITHOUT ROWID;
INSERT INTO "mesh_telemetry" VALUES('aprs','!4ba0ecab','2026-10-25T02:41:50.500000',29.8,4.4,NULL,47.6,42.8,36.8,20.1);
INSERT INTO "mesh_telemetry" VALUES('aprs','!4ba0ecab','2026-10-26T19:12:11.500000',NULL,NULL,NULL,NULL,4.7,27.9,47.7);
INSERT INTO "mesh_telemetry" VALUES('aprs','!8aa5bdee','2026-10-25T02:41:57.500000',60.3,36.2,98.8,NULL,89.5,NULL,NULL);
INSERT INTO "mesh_telemetry" VALUES('aprs','!cd02138c','2026-10-26T20:11:45.500000',NULL,11.8,NULL,86.2,84.0,56.9,30.1);
INSERT INTO "mesh_telemetry" VALUES('aprs','!e0c528ff','2026-10-26T12:39:02.500000',96.4,51.7,83.7,50.6,0.8,90.8,48.5);
INSERT INTO "mesh_telemetry" VALUES('aprs','!f47ceaaf','2026-10-26T13:39:31.500000',NULL,8.2,NULL,NULL,25.6,NULL,NULL);
INSERT INTO "mesh_telemetry" VALUES('meshtastic','!cd02138c','2026-10-25T21:09:19.500000',77.0,31.9,19.6,68.0,21.9,74.5,93.3);
CREATE TABLE name_vendor_map (
    name TEXT PRIMARY KEY COLLATE NOCASE,
    vendor TEXT NOT NULL
);
INSERT INTO "name_vendor_map" VALUES('Pixel 9','Google');
CREATE TABLE rf_band (
    freq TEXT NOT NULL,
    bucket TEXT NOT NULL,
    avg REAL,
    max REAL,
    n INTEGER NOT NULL DEFAULT 0,
    decodes INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (freq, bucket)
) WITHOUT ROWID;
INSERT INTO "rf_band" VALUES('315M','2026-10-24T21:10:00',-67.0,-53.7,431,7);
INSERT INTO "rf_band" VALUES('315M','2026-10-26T11:40:00',-71.5,-49.8,267,35);
INSERT INTO "rf_band" VALUES('315M','2026-10-27T20:05:00',-60.9,-50.5,62,32);
INSERT INTO "rf_band" VALUES('433.92M','2026-10-26T11:40:00',-72.6,-35.4,243,11);
INSERT INTO "rf_band" VALUES('433.92M','2026-10-27T03:15:00',-86.3,-56.2,311,29);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-22T20:15:00',-101.9,-72.6,234,39);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-24T07:15:00',-57.8,-46.6,133,17);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-25T19:15:00',-62.7,-23.3,430,16);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-27T03:15:00',-86.8,-40.3,102,21);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-27T13:15:00',-72.9,-81.1,152,14);
INSERT INTO "rf_band" VALUES('433.92M + 868.3M','2026-10-27T20:05:00',-104.5,-28.4,553,17);
INSERT INTO "rf_band" VALUES('868.3M','2026-10-24T07:15:00',-109.7,-93.2,84,16);
INSERT INTO "rf_band" VALUES('868.3M','2026-10-27T03:10:00',-105.3,-40.1,403,11);
CREATE TABLE rf_band_events (
    freq TEXT NOT NULL,
    started TEXT NOT NULL,
    ended TEXT,
    baseline REAL,
    peak REAL,
    PRIMARY KEY (freq, started)
) WITHOUT ROWID;
INSERT INTO "rf_band_events" VALUES('433.92M','2026-10-27T03:28:00.500000','2026-10-27T03:30:00.500000',NULL,-39.4);
INSERT INTO "rf_band_events" VALUES('433.92M + 868.3M','2026-10-25T16:56:20.500000','2026-10-25T16:58:20.500000',NULL,-53.1);
INSERT INTO "rf_band_events" VALUES('868.3M','2026-10-24T19:46:00.500000',NULL,-99.3,-45.4);
INSERT INTO "rf_band_events" VALUES('868.3M','2026-10-25T16:08:00.500000',NULL,NULL,-52.8);
INSERT INTO "rf_band_events" VALUES('868.3M','2026-10-27T03:28:00.500000',NULL,-102.9,-54.5);
CREATE TABLE rf_hits (
    key TEXT NOT NULL,
    ts TEXT NOT NULL,
    cat TEXT NOT NULL,
    info TEXT,
    PRIMARY KEY (key, ts)
) WITHOUT ROWID;
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-25T08:11:00','remote','21.5 °C');
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-26T03:45:00','weather','21.5 °C');
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-26T19:10:00','other','21.5 °C');
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-26T20:34:00','car','ch 2');
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-29T01:11:00','remote','ch 2');
INSERT INTO "rf_hits" VALUES('Acurite-Tower:1:42','2026-10-29T01:12:00','remote','');
INSERT INTO "rf_hits" VALUES('Nexus-TH:3:7','2026-10-27T14:49:00','other','21.5 °C');
INSERT INTO "rf_hits" VALUES('Oregon:9','2026-10-25T14:28:00','car','');
INSERT INTO "rf_hits" VALUES('Oregon:9','2026-10-27T01:00:00','weather',NULL);
INSERT INTO "rf_hits" VALUES('x','2026-10-25T14:00:00','weather',NULL);
CREATE TABLE rf_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    model TEXT,
    device_key TEXT,
    rssi REAL,
    raw_json TEXT NOT NULL
);
INSERT INTO "rf_log" VALUES(4855,'2026-10-25 00:30:55','burst','b4849',-79.0,'{"k": 4849}');
INSERT INTO "rf_log" VALUES(4856,'2026-10-25 00:30:56','burst','b4850',-80.0,'{"k": 4850}');
INSERT INTO "rf_log" VALUES(4857,'2026-10-25 00:30:57','burst','b4851',-81.0,'{"k": 4851}');
INSERT INTO "rf_log" VALUES(4858,'2026-10-25 00:30:58','burst','b4852',-82.0,'{"k": 4852}');
INSERT INTO "rf_log" VALUES(4859,'2026-10-25 00:30:59','burst','b4853',-83.0,'{"k": 4853}');
INSERT INTO "rf_log" VALUES(4860,'2026-10-25 00:30:00','burst','b4854',-84.0,'{"k": 4854}');
INSERT INTO "rf_log" VALUES(4861,'2026-10-25 00:30:01','burst','b4855',-85.0,'{"k": 4855}');
INSERT INTO "rf_log" VALUES(4862,'2026-10-25 00:30:02','burst','b4856',-86.0,'{"k": 4856}');
INSERT INTO "rf_log" VALUES(4863,'2026-10-25 00:30:03','burst','b4857',-87.0,'{"k": 4857}');
INSERT INTO "rf_log" VALUES(4864,'2026-10-25 00:30:04','burst','b4858',-88.0,'{"k": 4858}');
INSERT INTO "rf_log" VALUES(4865,'2026-10-25 00:30:05','burst','b4859',-89.0,'{"k": 4859}');
INSERT INTO "rf_log" VALUES(4866,'2026-10-25 00:30:06','burst','b4860',0.0,'{"k": 4860}');
INSERT INTO "rf_log" VALUES(4867,'2026-10-25 00:30:07','burst','b4861',-1.0,'{"k": 4861}');
INSERT INTO "rf_log" VALUES(4868,'2026-10-25 00:30:08','burst','b4862',-2.0,'{"k": 4862}');
INSERT INTO "rf_log" VALUES(4869,'2026-10-25 00:30:09','burst','b4863',-3.0,'{"k": 4863}');
INSERT INTO "rf_log" VALUES(4870,'2026-10-25 00:30:10','burst','b4864',-4.0,'{"k": 4864}');
INSERT INTO "rf_log" VALUES(4871,'2026-10-25 00:30:11','burst','b4865',-5.0,'{"k": 4865}');
INSERT INTO "rf_log" VALUES(4872,'2026-10-25 00:30:12','burst','b4866',-6.0,'{"k": 4866}');
INSERT INTO "rf_log" VALUES(4873,'2026-10-25 00:30:13','burst','b4867',-7.0,'{"k": 4867}');
INSERT INTO "rf_log" VALUES(4874,'2026-10-25 00:30:14','burst','b4868',-8.0,'{"k": 4868}');
INSERT INTO "rf_log" VALUES(4875,'2026-10-25 00:30:15','burst','b4869',-9.0,'{"k": 4869}');
INSERT INTO "rf_log" VALUES(4876,'2026-10-25 00:30:16','burst','b4870',-10.0,'{"k": 4870}');
INSERT INTO "rf_log" VALUES(4877,'2026-10-25 00:30:17','burst','b4871',-11.0,'{"k": 4871}');
INSERT INTO "rf_log" VALUES(4878,'2026-10-25 00:30:18','burst','b4872',-12.0,'{"k": 4872}');
INSERT INTO "rf_log" VALUES(4879,'2026-10-25 00:30:19','burst','b4873',-13.0,'{"k": 4873}');
INSERT INTO "rf_log" VALUES(4880,'2026-10-25 00:30:20','burst','b4874',-14.0,'{"k": 4874}');
INSERT INTO "rf_log" VALUES(4881,'2026-10-25 00:30:21','burst','b4875',-15.0,'{"k": 4875}');
INSERT INTO "rf_log" VALUES(4882,'2026-10-25 00:30:22','burst','b4876',-16.0,'{"k": 4876}');
INSERT INTO "rf_log" VALUES(4883,'2026-10-25 00:30:23','burst','b4877',-17.0,'{"k": 4877}');
INSERT INTO "rf_log" VALUES(4884,'2026-10-25 00:30:24','burst','b4878',-18.0,'{"k": 4878}');
INSERT INTO "rf_log" VALUES(4885,'2026-10-25 00:30:25','burst','b4879',-19.0,'{"k": 4879}');
INSERT INTO "rf_log" VALUES(4886,'2026-10-25 00:30:26','burst','b4880',-20.0,'{"k": 4880}');
INSERT INTO "rf_log" VALUES(4887,'2026-10-25 00:30:27','burst','b4881',-21.0,'{"k": 4881}');
INSERT INTO "rf_log" VALUES(4888,'2026-10-25 00:30:28','burst','b4882',-22.0,'{"k": 4882}');
INSERT INTO "rf_log" VALUES(4889,'2026-10-25 00:30:29','burst','b4883',-23.0,'{"k": 4883}');
INSERT INTO "rf_log" VALUES(4890,'2026-10-25 00:30:30','burst','b4884',-24.0,'{"k": 4884}');
INSERT INTO "rf_log" VALUES(4891,'2026-10-25 00:30:31','burst','b4885',-25.0,'{"k": 4885}');
INSERT INTO "rf_log" VALUES(4892,'2026-10-25 00:30:32','burst','b4886',-26.0,'{"k": 4886}');
INSERT INTO "rf_log" VALUES(4893,'2026-10-25 00:30:33','burst','b4887',-27.0,'{"k": 4887}');
INSERT INTO "rf_log" VALUES(4894,'2026-10-25 00:30:34','burst','b4888',-28.0,'{"k": 4888}');
INSERT INTO "rf_log" VALUES(4895,'2026-10-25 00:30:35','burst','b4889',-29.0,'{"k": 4889}');
INSERT INTO "rf_log" VALUES(4896,'2026-10-25 00:30:36','burst','b4890',-30.0,'{"k": 4890}');
INSERT INTO "rf_log" VALUES(4897,'2026-10-25 00:30:37','burst','b4891',-31.0,'{"k": 4891}');
INSERT INTO "rf_log" VALUES(4898,'2026-10-25 00:30:38','burst','b4892',-32.0,'{"k": 4892}');
INSERT INTO "rf_log" VALUES(4899,'2026-10-25 00:30:39','burst','b4893',-33.0,'{"k": 4893}');
INSERT INTO "rf_log" VALUES(4900,'2026-10-25 00:30:40','burst','b4894',-34.0,'{"k": 4894}');
INSERT INTO "rf_log" VALUES(4901,'2026-10-25 00:30:41','burst','b4895',-35.0,'{"k": 4895}');
INSERT INTO "rf_log" VALUES(4902,'2026-10-25 00:30:42','burst','b4896',-36.0,'{"k": 4896}');
INSERT INTO "rf_log" VALUES(4903,'2026-10-25 00:30:43','burst','b4897',-37.0,'{"k": 4897}');
INSERT INTO "rf_log" VALUES(4904,'2026-10-25 00:30:44','burst','b4898',-38.0,'{"k": 4898}');
INSERT INTO "rf_log" VALUES(4905,'2026-10-25 00:30:45','burst','b4899',-39.0,'{"k": 4899}');
INSERT INTO "rf_log" VALUES(4906,'2026-10-25 00:30:46','burst','b4900',-40.0,'{"k": 4900}');
INSERT INTO "rf_log" VALUES(4907,'2026-10-25 00:30:47','burst','b4901',-41.0,'{"k": 4901}');
INSERT INTO "rf_log" VALUES(4908,'2026-10-25 00:30:48','burst','b4902',-42.0,'{"k": 4902}');
INSERT INTO "rf_log" VALUES(4909,'2026-10-25 00:30:49','burst','b4903',-43.0,'{"k": 4903}');
INSERT INTO "rf_log" VALUES(4910,'2026-10-25 00:30:50','burst','b4904',-44.0,'{"k": 4904}');
INSERT INTO "rf_log" VALUES(4911,'2026-10-25 00:30:51','burst','b4905',-45.0,'{"k": 4905}');
INSERT INTO "rf_log" VALUES(4912,'2026-10-25 00:30:52','burst','b4906',-46.0,'{"k": 4906}');
INSERT INTO "rf_log" VALUES(4913,'2026-10-25 00:30:53','burst','b4907',-47.0,'{"k": 4907}');
INSERT INTO "rf_log" VALUES(4914,'2026-10-25 00:30:54','burst','b4908',-48.0,'{"k": 4908}');
INSERT INTO "rf_log" VALUES(4915,'2026-10-25 00:30:55','burst','b4909',-49.0,'{"k": 4909}');
INSERT INTO "rf_log" VALUES(4916,'2026-10-25 00:30:56','burst','b4910',-50.0,'{"k": 4910}');
INSERT INTO "rf_log" VALUES(4917,'2026-10-25 00:30:57','burst','b4911',-51.0,'{"k": 4911}');
INSERT INTO "rf_log" VALUES(4918,'2026-10-25 00:30:58','burst','b4912',-52.0,'{"k": 4912}');
INSERT INTO "rf_log" VALUES(4919,'2026-10-25 00:30:59','burst','b4913',-53.0,'{"k": 4913}');
INSERT INTO "rf_log" VALUES(4920,'2026-10-25 00:30:00','burst','b4914',-54.0,'{"k": 4914}');
INSERT INTO "rf_log" VALUES(4921,'2026-10-25 00:30:01','burst','b4915',-55.0,'{"k": 4915}');
INSERT INTO "rf_log" VALUES(4922,'2026-10-25 00:30:02','burst','b4916',-56.0,'{"k": 4916}');
INSERT INTO "rf_log" VALUES(4923,'2026-10-25 00:30:03','burst','b4917',-57.0,'{"k": 4917}');
INSERT INTO "rf_log" VALUES(4924,'2026-10-25 00:30:04','burst','b4918',-58.0,'{"k": 4918}');
INSERT INTO "rf_log" VALUES(4925,'2026-10-25 00:30:05','burst','b4919',-59.0,'{"k": 4919}');
INSERT INTO "rf_log" VALUES(4926,'2026-10-25 00:30:06','burst','b4920',-60.0,'{"k": 4920}');
INSERT INTO "rf_log" VALUES(4927,'2026-10-25 00:30:07','burst','b4921',-61.0,'{"k": 4921}');
INSERT INTO "rf_log" VALUES(4928,'2026-10-25 00:30:08','burst','b4922',-62.0,'{"k": 4922}');
INSERT INTO "rf_log" VALUES(4929,'2026-10-25 00:30:09','burst','b4923',-63.0,'{"k": 4923}');
INSERT INTO "rf_log" VALUES(4930,'2026-10-25 00:30:10','burst','b4924',-64.0,'{"k": 4924}');
INSERT INTO "rf_log" VALUES(4931,'2026-10-25 00:30:11','burst','b4925',-65.0,'{"k": 4925}');
INSERT INTO "rf_log" VALUES(4932,'2026-10-25 00:30:12','burst','b4926',-66.0,'{"k": 4926}');
INSERT INTO "rf_log" VALUES(4933,'2026-10-25 00:30:13','burst','b4927',-67.0,'{"k": 4927}');
INSERT INTO "rf_log" VALUES(4934,'2026-10-25 00:30:14','burst','b4928',-68.0,'{"k": 4928}');
INSERT INTO "rf_log" VALUES(4935,'2026-10-25 00:30:15','burst','b4929',-69.0,'{"k": 4929}');
INSERT INTO "rf_log" VALUES(4936,'2026-10-25 00:30:16','burst','b4930',-70.0,'{"k": 4930}');
INSERT INTO "rf_log" VALUES(4937,'2026-10-25 00:30:17','burst','b4931',-71.0,'{"k": 4931}');
INSERT INTO "rf_log" VALUES(4938,'2026-10-25 00:30:18','burst','b4932',-72.0,'{"k": 4932}');
INSERT INTO "rf_log" VALUES(4939,'2026-10-25 00:30:19','burst','b4933',-73.0,'{"k": 4933}');
INSERT INTO "rf_log" VALUES(4940,'2026-10-25 00:30:20','burst','b4934',-74.0,'{"k": 4934}');
INSERT INTO "rf_log" VALUES(4941,'2026-10-25 00:30:21','burst','b4935',-75.0,'{"k": 4935}');
INSERT INTO "rf_log" VALUES(4942,'2026-10-25 00:30:22','burst','b4936',-76.0,'{"k": 4936}');
INSERT INTO "rf_log" VALUES(4943,'2026-10-25 00:30:23','burst','b4937',-77.0,'{"k": 4937}');
INSERT INTO "rf_log" VALUES(4944,'2026-10-25 00:30:24','burst','b4938',-78.0,'{"k": 4938}');
INSERT INTO "rf_log" VALUES(4945,'2026-10-25 00:30:25','burst','b4939',-79.0,'{"k": 4939}');
INSERT INTO "rf_log" VALUES(4946,'2026-10-25 00:30:26','burst','b4940',-80.0,'{"k": 4940}');
INSERT INTO "rf_log" VALUES(4947,'2026-10-25 00:30:27','burst','b4941',-81.0,'{"k": 4941}');
INSERT INTO "rf_log" VALUES(4948,'2026-10-25 00:30:28','burst','b4942',-82.0,'{"k": 4942}');
INSERT INTO "rf_log" VALUES(4949,'2026-10-25 00:30:29','burst','b4943',-83.0,'{"k": 4943}');
INSERT INTO "rf_log" VALUES(4950,'2026-10-25 00:30:30','burst','b4944',-84.0,'{"k": 4944}');
INSERT INTO "rf_log" VALUES(4951,'2026-10-25 00:30:31','burst','b4945',-85.0,'{"k": 4945}');
INSERT INTO "rf_log" VALUES(4952,'2026-10-25 00:30:32','burst','b4946',-86.0,'{"k": 4946}');
INSERT INTO "rf_log" VALUES(4953,'2026-10-25 00:30:33','burst','b4947',-87.0,'{"k": 4947}');
INSERT INTO "rf_log" VALUES(4954,'2026-10-25 00:30:34','burst','b4948',-88.0,'{"k": 4948}');
INSERT INTO "rf_log" VALUES(4955,'2026-10-25 00:30:35','burst','b4949',-89.0,'{"k": 4949}');
INSERT INTO "rf_log" VALUES(4956,'2026-10-25 00:30:36','burst','b4950',0.0,'{"k": 4950}');
INSERT INTO "rf_log" VALUES(4957,'2026-10-25 00:30:37','burst','b4951',-1.0,'{"k": 4951}');
INSERT INTO "rf_log" VALUES(4958,'2026-10-25 00:30:38','burst','b4952',-2.0,'{"k": 4952}');
INSERT INTO "rf_log" VALUES(4959,'2026-10-25 00:30:39','burst','b4953',-3.0,'{"k": 4953}');
INSERT INTO "rf_log" VALUES(4960,'2026-10-25 00:30:40','burst','b4954',-4.0,'{"k": 4954}');
INSERT INTO "rf_log" VALUES(4961,'2026-10-25 00:30:41','burst','b4955',-5.0,'{"k": 4955}');
INSERT INTO "rf_log" VALUES(4962,'2026-10-25 00:30:42','burst','b4956',-6.0,'{"k": 4956}');
INSERT INTO "rf_log" VALUES(4963,'2026-10-25 00:30:43','burst','b4957',-7.0,'{"k": 4957}');
INSERT INTO "rf_log" VALUES(4964,'2026-10-25 00:30:44','burst','b4958',-8.0,'{"k": 4958}');
INSERT INTO "rf_log" VALUES(4965,'2026-10-25 00:30:45','burst','b4959',-9.0,'{"k": 4959}');
INSERT INTO "rf_log" VALUES(4966,'2026-10-25 00:30:46','burst','b4960',-10.0,'{"k": 4960}');
INSERT INTO "rf_log" VALUES(4967,'2026-10-25 00:30:47','burst','b4961',-11.0,'{"k": 4961}');
INSERT INTO "rf_log" VALUES(4968,'2026-10-25 00:30:48','burst','b4962',-12.0,'{"k": 4962}');
INSERT INTO "rf_log" VALUES(4969,'2026-10-25 00:30:49','burst','b4963',-13.0,'{"k": 4963}');
INSERT INTO "rf_log" VALUES(4970,'2026-10-25 00:30:50','burst','b4964',-14.0,'{"k": 4964}');
INSERT INTO "rf_log" VALUES(4971,'2026-10-25 00:30:51','burst','b4965',-15.0,'{"k": 4965}');
INSERT INTO "rf_log" VALUES(4972,'2026-10-25 00:30:52','burst','b4966',-16.0,'{"k": 4966}');
INSERT INTO "rf_log" VALUES(4973,'2026-10-25 00:30:53','burst','b4967',-17.0,'{"k": 4967}');
INSERT INTO "rf_log" VALUES(4974,'2026-10-25 00:30:54','burst','b4968',-18.0,'{"k": 4968}');
INSERT INTO "rf_log" VALUES(4975,'2026-10-25 00:30:55','burst','b4969',-19.0,'{"k": 4969}');
INSERT INTO "rf_log" VALUES(4976,'2026-10-25 00:30:56','burst','b4970',-20.0,'{"k": 4970}');
INSERT INTO "rf_log" VALUES(4977,'2026-10-25 00:30:57','burst','b4971',-21.0,'{"k": 4971}');
INSERT INTO "rf_log" VALUES(4978,'2026-10-25 00:30:58','burst','b4972',-22.0,'{"k": 4972}');
INSERT INTO "rf_log" VALUES(4979,'2026-10-25 00:30:59','burst','b4973',-23.0,'{"k": 4973}');
INSERT INTO "rf_log" VALUES(4980,'2026-10-25 00:30:00','burst','b4974',-24.0,'{"k": 4974}');
INSERT INTO "rf_log" VALUES(4981,'2026-10-25 00:30:01','burst','b4975',-25.0,'{"k": 4975}');
INSERT INTO "rf_log" VALUES(4982,'2026-10-25 00:30:02','burst','b4976',-26.0,'{"k": 4976}');
INSERT INTO "rf_log" VALUES(4983,'2026-10-25 00:30:03','burst','b4977',-27.0,'{"k": 4977}');
INSERT INTO "rf_log" VALUES(4984,'2026-10-25 00:30:04','burst','b4978',-28.0,'{"k": 4978}');
INSERT INTO "rf_log" VALUES(4985,'2026-10-25 00:30:05','burst','b4979',-29.0,'{"k": 4979}');
INSERT INTO "rf_log" VALUES(4986,'2026-10-25 00:30:06','burst','b4980',-30.0,'{"k": 4980}');
INSERT INTO "rf_log" VALUES(4987,'2026-10-25 00:30:07','burst','b4981',-31.0,'{"k": 4981}');
INSERT INTO "rf_log" VALUES(4988,'2026-10-25 00:30:08','burst','b4982',-32.0,'{"k": 4982}');
INSERT INTO "rf_log" VALUES(4989,'2026-10-25 00:30:09','burst','b4983',-33.0,'{"k": 4983}');
INSERT INTO "rf_log" VALUES(4990,'2026-10-25 00:30:10','burst','b4984',-34.0,'{"k": 4984}');
INSERT INTO "rf_log" VALUES(4991,'2026-10-25 00:30:11','burst','b4985',-35.0,'{"k": 4985}');
INSERT INTO "rf_log" VALUES(4992,'2026-10-25 00:30:12','burst','b4986',-36.0,'{"k": 4986}');
INSERT INTO "rf_log" VALUES(4993,'2026-10-25 00:30:13','burst','b4987',-37.0,'{"k": 4987}');
INSERT INTO "rf_log" VALUES(4994,'2026-10-25 00:30:14','burst','b4988',-38.0,'{"k": 4988}');
INSERT INTO "rf_log" VALUES(4995,'2026-10-25 00:30:15','burst','b4989',-39.0,'{"k": 4989}');
INSERT INTO "rf_log" VALUES(4996,'2026-10-25 00:30:16','burst','b4990',-40.0,'{"k": 4990}');
INSERT INTO "rf_log" VALUES(4997,'2026-10-25 00:30:17','burst','b4991',-41.0,'{"k": 4991}');
INSERT INTO "rf_log" VALUES(4998,'2026-10-25 00:30:18','burst','b4992',-42.0,'{"k": 4992}');
INSERT INTO "rf_log" VALUES(4999,'2026-10-25 00:30:19','burst','b4993',-43.0,'{"k": 4993}');
INSERT INTO "rf_log" VALUES(5000,'2026-10-25 00:30:20','burst','b4994',-44.0,'{"k": 4994}');
INSERT INTO "rf_log" VALUES(5001,'2026-10-25 00:30:21','burst','b4995',-45.0,'{"k": 4995}');
INSERT INTO "rf_log" VALUES(5002,'2026-10-25 00:30:22','burst','b4996',-46.0,'{"k": 4996}');
INSERT INTO "rf_log" VALUES(5003,'2026-10-25 00:30:23','burst','b4997',-47.0,'{"k": 4997}');
INSERT INTO "rf_log" VALUES(5004,'2026-10-25 00:30:24','burst','b4998',-48.0,'{"k": 4998}');
INSERT INTO "rf_log" VALUES(5005,'2026-10-25 00:30:25','burst','b4999',-49.0,'{"k": 4999}');
INSERT INTO "rf_log" VALUES(5006,'2026-10-25 00:30:26','burst','b5000',-50.0,'{"k": 5000}');
INSERT INTO "rf_log" VALUES(5007,'2026-10-25 00:30:27','burst','b5001',-51.0,'{"k": 5001}');
INSERT INTO "rf_log" VALUES(5008,'2026-10-25 00:30:28','burst','b5002',-52.0,'{"k": 5002}');
INSERT INTO "rf_log" VALUES(5009,'2026-10-25 00:30:29','Nexus',NULL,-7.6,'{"model": "Nexus", "id": 230, "t": "\u00e9"}');
INSERT INTO "rf_log" VALUES(5010,'2026-10-25 00:30:30','Acurite','x',-3.9,'{"model": "Acurite", "id": 47, "t": "\u00e9"}');
INSERT INTO "rf_log" VALUES(5011,'2026-10-25 00:30:31',NULL,'TPMS:abc',-0.7,'{"model": null, "id": 142, "t": "\u00e9"}');
INSERT INTO "rf_log" VALUES(5012,'2026-10-25 00:30:32','Nexus','x',-8.5,'{"model": "Nexus", "id": 103, "t": "\u00e9"}');
INSERT INTO "rf_log" VALUES(5013,'2026-10-25 00:30:33','Acurite','Oregon:9',-25.3,'{"model": "Acurite", "id": 147, "t": "\u00e9"}');
INSERT INTO "rf_log" VALUES(5014,'2026-10-25 00:30:34','burst','b0',0.0,'{"k": 0}');
INSERT INTO "rf_log" VALUES(5015,'2026-10-25 00:30:35','burst','b1',-1.0,'{"k": 1}');
INSERT INTO "rf_log" VALUES(5016,'2026-10-25 00:30:36','burst','b2',-2.0,'{"k": 2}');
INSERT INTO "rf_log" VALUES(5017,'2026-10-25 00:30:37','burst','b3',-3.0,'{"k": 3}');
INSERT INTO "rf_log" VALUES(5018,'2026-10-25 00:30:38','burst','b4',-4.0,'{"k": 4}');
INSERT INTO "rf_log" VALUES(5019,'2026-10-25 00:30:39','burst','b5',-5.0,'{"k": 5}');
INSERT INTO "rf_log" VALUES(5020,'2026-10-25 00:30:40','burst','b6',-6.0,'{"k": 6}');
INSERT INTO "rf_log" VALUES(5021,'2026-10-25 00:30:41','burst','b7',-7.0,'{"k": 7}');
INSERT INTO "rf_log" VALUES(5022,'2026-10-25 00:30:42','burst','b8',-8.0,'{"k": 8}');
INSERT INTO "rf_log" VALUES(5023,'2026-10-25 00:30:43','burst','b9',-9.0,'{"k": 9}');
INSERT INTO "rf_log" VALUES(5024,'2026-10-25 00:30:44','burst','b10',-10.0,'{"k": 10}');
INSERT INTO "rf_log" VALUES(5025,'2026-10-25 00:30:45','burst','b11',-11.0,'{"k": 11}');
INSERT INTO "rf_log" VALUES(5026,'2026-10-25 00:30:46','burst','b12',-12.0,'{"k": 12}');
INSERT INTO "rf_log" VALUES(5027,'2026-10-25 00:30:47','burst','b13',-13.0,'{"k": 13}');
INSERT INTO "rf_log" VALUES(5028,'2026-10-25 00:30:48','burst','b14',-14.0,'{"k": 14}');
INSERT INTO "rf_log" VALUES(5029,'2026-10-25 00:30:49','burst','b15',-15.0,'{"k": 15}');
INSERT INTO "rf_log" VALUES(5030,'2026-10-25 00:30:50','burst','b16',-16.0,'{"k": 16}');
INSERT INTO "rf_log" VALUES(5031,'2026-10-25 00:30:51','burst','b17',-17.0,'{"k": 17}');
INSERT INTO "rf_log" VALUES(5032,'2026-10-25 00:30:52','burst','b18',-18.0,'{"k": 18}');
INSERT INTO "rf_log" VALUES(5033,'2026-10-25 00:30:53','burst','b19',-19.0,'{"k": 19}');
INSERT INTO "rf_log" VALUES(5034,'2026-10-25 00:30:54','burst','b20',-20.0,'{"k": 20}');
INSERT INTO "rf_log" VALUES(5035,'2026-10-25 00:30:55','burst','b21',-21.0,'{"k": 21}');
INSERT INTO "rf_log" VALUES(5036,'2026-10-25 00:30:56','burst','b22',-22.0,'{"k": 22}');
INSERT INTO "rf_log" VALUES(5037,'2026-10-25 00:30:57','burst','b23',-23.0,'{"k": 23}');
INSERT INTO "rf_log" VALUES(5038,'2026-10-25 00:30:58','burst','b24',-24.0,'{"k": 24}');
INSERT INTO "rf_log" VALUES(5039,'2026-10-25 00:30:59','burst','b25',-25.0,'{"k": 25}');
INSERT INTO "rf_log" VALUES(5040,'2026-10-25 00:30:00','burst','b26',-26.0,'{"k": 26}');
INSERT INTO "rf_log" VALUES(5041,'2026-10-25 00:30:01','burst','b27',-27.0,'{"k": 27}');
INSERT INTO "rf_log" VALUES(5042,'2026-10-25 00:30:02','burst','b28',-28.0,'{"k": 28}');
INSERT INTO "rf_log" VALUES(5043,'2026-10-25 00:30:03','burst','b29',-29.0,'{"k": 29}');
INSERT INTO "rf_log" VALUES(5044,'2026-10-25 00:30:04','burst','b30',-30.0,'{"k": 30}');
INSERT INTO "rf_log" VALUES(5045,'2026-10-25 00:30:05','burst','b31',-31.0,'{"k": 31}');
INSERT INTO "rf_log" VALUES(5046,'2026-10-25 00:30:06','burst','b32',-32.0,'{"k": 32}');
INSERT INTO "rf_log" VALUES(5047,'2026-10-25 00:30:07','burst','b33',-33.0,'{"k": 33}');
INSERT INTO "rf_log" VALUES(5048,'2026-10-25 00:30:08','burst','b34',-34.0,'{"k": 34}');
INSERT INTO "rf_log" VALUES(5049,'2026-10-25 00:30:09','burst','b35',-35.0,'{"k": 35}');
INSERT INTO "rf_log" VALUES(5050,'2026-10-25 00:30:10','burst','b36',-36.0,'{"k": 36}');
INSERT INTO "rf_log" VALUES(5051,'2026-10-25 00:30:11','burst','b37',-37.0,'{"k": 37}');
INSERT INTO "rf_log" VALUES(5052,'2026-10-25 00:30:12','burst','b38',-38.0,'{"k": 38}');
INSERT INTO "rf_log" VALUES(5053,'2026-10-25 00:30:13','burst','b39',-39.0,'{"k": 39}');
INSERT INTO "rf_log" VALUES(5054,'2026-10-25 00:30:14',NULL,'Oregon:9',-7.6,'{"model": null, "id": 144, "t": "\u00e9"}');
CREATE TABLE rf_readings (
    device_key TEXT NOT NULL,
    ts TEXT NOT NULL,
    values_json TEXT NOT NULL,
    rssi REAL,
    PRIMARY KEY (device_key, ts)
) WITHOUT ROWID;
INSERT INTO "rf_readings" VALUES('Acurite-Tower:1:42','2026-10-25T00:10:00','{"temperature": -4.5, "humidity": 69.2, "rain_mm": 88.2}',NULL);
INSERT INTO "rf_readings" VALUES('Acurite-Tower:1:42','2026-10-27T08:40:00','{"humidity": 57.6, "channel": 2.9, "rain_mm": 6.9}',-1.8);
INSERT INTO "rf_readings" VALUES('Nexus-TH:3:7','2026-10-25T13:10:00','{"rain_mm": 65.5}',-28.8);
INSERT INTO "rf_readings" VALUES('Oregon:9','2026-10-26T01:10:00','{"humidity": 18.2, "channel": 2.2}',-20.8);
INSERT INTO "rf_readings" VALUES('bad','2026-10-25T01:00:00','{"model": "x"}',NULL);
INSERT INTO "rf_readings" VALUES('x','2026-10-25T20:40:00','{"temperature": 31.6, "humidity": 34.2, "rain_mm": 25.8}',NULL);
INSERT INTO "rf_readings" VALUES('x','2026-10-26T19:10:00','{"humidity": 74.1}',-5.1);
INSERT INTO "rf_readings" VALUES('x','2026-10-27T14:45:00','{"temperature": 38.2, "humidity": 25.8, "channel": 1.3}',-18.0);
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT
);
INSERT INTO "settings" VALUES('ntfy_topic','bw-alerts');
INSERT INTO "settings" VALUES('ntfy_enabled','1');
INSERT INTO "settings" VALUES('ntfy_server','https://n.example');
INSERT INTO "settings" VALUES('ntfy_token','');
INSERT INTO "settings" VALUES('notify_new_device','1');
INSERT INTO "settings" VALUES('type_alert_types','camera');
INSERT INTO "settings" VALUES('watched_absence_minutes',' 12 ');
INSERT INTO "settings" VALUES('heartbeat_url','https://hb.example/x');
INSERT INTO "settings" VALUES('prune_days','+30');
INSERT INTO "settings" VALUES('web_port','');
INSERT INTO "settings" VALUES('min_alert_confidence','medium');
INSERT INTO "settings" VALUES('watch_names','');
INSERT INTO "settings" VALUES('trusted_ssids','home
work
');
INSERT INTO "settings" VALUES('rf_jam_threshold_db','15');
INSERT INTO "settings" VALUES('auth_enabled','1');
INSERT INTO "settings" VALUES('auth_username','admin');
INSERT INTO "settings" VALUES('wigle_api_name','AID1');
INSERT INTO "settings" VALUES('wigle_api_token','wt');
INSERT INTO "settings" VALUES('site_token_hash','deadbeef');
INSERT INTO "settings" VALUES('sites','[{"name": "b"}]');
INSERT INTO "settings" VALUES('exclude_list','AA:BB:CC
# x
');
INSERT INTO "settings" VALUES('mesh_config','{bad');
INSERT INTO "settings" VALUES('mesh_meshtastic',' /dev/ttyUSB0 ');
INSERT INTO "settings" VALUES('mesh_keep_days','x');
INSERT INTO "settings" VALUES('mesh_sniffers','a

 b 
');
INSERT INTO "settings" VALUES('mesh_hashtags','x #y  zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz');
INSERT INTO "settings" VALUES('rtl433_enabled','1');
INSERT INTO "settings" VALUES('rtl433_frequencies','');
INSERT INTO "settings" VALUES('rtl433_meters','eu');
INSERT INTO "settings" VALUES('classifier_version','7');
INSERT INTO "settings" VALUES('hourly_seen_backfill','1');
CREATE TABLE sightings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mac TEXT NOT NULL,
    timestamp TIMESTAMP NOT NULL,
    rssi INTEGER,
    FOREIGN KEY (mac) REFERENCES devices(mac)
);
INSERT INTO "sightings" VALUES(1,'5E:87:E1:66:FD:88','2026-10-25T00:05:20.500000',-46);
INSERT INTO "sightings" VALUES(2,'04:B4:5B:A0:3A:25','2026-10-25T00:06:20.500000',-75);
INSERT INTO "sightings" VALUES(3,'0C:A1:45:D2:00:4A','2026-10-25T00:12:20.500000',-94);
INSERT INTO "sightings" VALUES(4,'04:54:3B:DE:37:CF','2026-10-25T00:32:20.500000',-71);
INSERT INTO "sightings" VALUES(5,'5E:87:E1:66:FD:88','2026-10-25T01:02:20.500000',-57);
INSERT INTO "sightings" VALUES(6,'20:DA:45:0A:81:8B','2026-10-25T02:02:20.500000',-51);
INSERT INTO "sightings" VALUES(7,'0C:A1:45:D2:00:4A','2026-10-25T02:12:20.500000',-53);
INSERT INTO "sightings" VALUES(8,'20:DA:45:0A:81:8B','2026-10-25T02:12:20.500000',-42);
INSERT INTO "sightings" VALUES(9,'0C:A1:45:D2:00:4A','2026-10-25T02:05:20.500000',-51);
INSERT INTO "sightings" VALUES(10,'F3:DB:AA:23:5D:01','2026-10-25T03:12:20.500000',-61);
INSERT INTO "sightings" VALUES(11,'04:54:3B:DE:37:CF','2026-10-25T03:12:40.500000',-58);
INSERT INTO "sightings" VALUES(12,'18:6F:8F:B3:6F:97','2026-10-25T03:18:00.500000',-51);
INSERT INTO "sightings" VALUES(13,'0C:A1:45:D2:00:4A','2026-10-25T03:58:20.500000',-44);
INSERT INTO "sightings" VALUES(14,'CD:5E:DF:7F:E2:35','2026-10-25T04:08:20.500000',-70);
INSERT INTO "sightings" VALUES(15,'FB:C0:E9:61:B7:3E','2026-10-25T04:18:20.500000',-51);
INSERT INTO "sightings" VALUES(16,'6A:50:45:1B:C4:00','2026-10-25T04:48:20.500000',-55);
INSERT INTO "sightings" VALUES(17,'CD:5E:DF:7F:E2:35','2026-10-25T05:19:20.500000',-93);
INSERT INTO "sightings" VALUES(18,'04:B4:5B:A0:3A:25','2026-10-25T05:54:20.500000',-66);
INSERT INTO "sightings" VALUES(19,'18:6F:8F:B3:6F:97','2026-10-25T05:59:20.500000',-64);
INSERT INTO "sightings" VALUES(20,'FB:C0:E9:61:B7:3E','2026-10-25T06:19:20.500000',-84);
INSERT INTO "sightings" VALUES(21,'CD:5E:DF:7F:E2:35','2026-10-25T06:49:20.500000',-60);
INSERT INTO "sightings" VALUES(22,'34:70:C8:73:F4:3C','2026-10-25T07:39:40.500000',-55);
INSERT INTO "sightings" VALUES(23,'F3:DB:AA:23:5D:01','2026-10-25T07:40:40.500000',-51);
INSERT INTO "sightings" VALUES(24,'20:DA:45:0A:81:8B','2026-10-25T07:41:40.500000',-90);
INSERT INTO "sightings" VALUES(25,'5E:87:E1:66:FD:88','2026-10-25T08:22:00.500000',-56);
INSERT INTO "sightings" VALUES(26,'5E:87:E1:66:FD:88','2026-10-25T08:32:00.500000',-65);
INSERT INTO "sightings" VALUES(27,'18:6F:8F:B3:6F:97','2026-10-25T08:37:00.500000',-70);
INSERT INTO "sightings" VALUES(28,'24:BE:72:DB:22:2B','2026-10-25T08:42:00.500000',-95);
INSERT INTO "sightings" VALUES(29,'34:70:C8:73:F4:3C','2026-10-25T08:52:00.500000',-42);
INSERT INTO "sightings" VALUES(30,'5E:87:E1:66:FD:88','2026-10-25T08:53:00.500000',-58);
INSERT INTO "sightings" VALUES(31,'CD:5E:DF:7F:E2:35','2026-10-25T08:54:00.500000',-57);
INSERT INTO "sightings" VALUES(32,'18:6F:8F:B3:6F:97','2026-10-25T09:24:00.500000',-61);
INSERT INTO "sightings" VALUES(33,'20:DA:45:0A:81:8B','2026-10-25T09:54:00.500000',-61);
INSERT INTO "sightings" VALUES(34,'FB:C0:E9:61:B7:3E','2026-10-25T10:24:00.500000',-55);
INSERT INTO "sightings" VALUES(35,'04:B4:5B:A0:3A:25','2026-10-25T10:44:00.500000',-71);
INSERT INTO "sightings" VALUES(36,'24:BE:72:DB:22:2B','2026-10-25T11:04:20.500000',-48);
INSERT INTO "sightings" VALUES(37,'34:70:C8:73:F4:3C','2026-10-25T11:05:20.500000',-90);
INSERT INTO "sightings" VALUES(38,'20:DA:45:0A:81:8B','2026-10-25T11:05:40.500000',-74);
INSERT INTO "sightings" VALUES(39,'5E:87:E1:66:FD:88','2026-10-25T11:15:40.500000',NULL);
INSERT INTO "sightings" VALUES(40,'24:BE:72:DB:22:2B','2026-10-25T11:21:00.500000',-69);
INSERT INTO "sightings" VALUES(41,'04:54:3B:DE:37:CF','2026-10-25T11:31:00.500000',-72);
INSERT INTO "sightings" VALUES(42,'0C:A1:45:D2:00:4A','2026-10-25T11:31:20.500000',-77);
INSERT INTO "sightings" VALUES(43,'34:70:C8:73:F4:3C','2026-10-25T12:11:20.500000',-87);
INSERT INTO "sightings" VALUES(44,'18:6F:8F:B3:6F:97','2026-10-25T12:12:20.500000',-50);
INSERT INTO "sightings" VALUES(45,'20:DA:45:0A:81:8B','2026-10-25T12:29:20.500000',-69);
INSERT INTO "sightings" VALUES(46,'70:94:81:0D:37:44','2026-10-25T12:29:40.500000',-43);
INSERT INTO "sightings" VALUES(47,'6A:50:45:1B:C4:00','2026-10-25T12:30:40.500000',-71);
INSERT INTO "sightings" VALUES(48,'FB:C0:E9:61:B7:3E','2026-10-25T12:31:00.500000',-49);
INSERT INTO "sightings" VALUES(49,'18:6F:8F:B3:6F:97','2026-10-25T12:31:20.500000',-90);
INSERT INTO "sightings" VALUES(50,'20:DA:45:0A:81:8B','2026-10-25T13:01:20.500000',-59);
INSERT INTO "sightings" VALUES(51,'5E:87:E1:66:FD:88','2026-10-25T13:11:40.500000',-51);
INSERT INTO "sightings" VALUES(52,'20:DA:45:0A:81:8B','2026-10-25T13:12:40.500000',-49);
INSERT INTO "sightings" VALUES(53,'70:94:81:0D:37:44','2026-10-25T13:42:40.500000',-46);
INSERT INTO "sightings" VALUES(54,'24:BE:72:DB:22:2B','2026-10-25T13:52:40.500000',-48);
INSERT INTO "sightings" VALUES(55,'04:54:3B:DE:37:CF','2026-10-25T14:13:00.500000',-88);
INSERT INTO "sightings" VALUES(56,'04:54:3B:DE:37:CF','2026-10-25T14:18:00.500000',-55);
INSERT INTO "sightings" VALUES(57,'FB:C0:E9:61:B7:3E','2026-10-25T14:28:00.500000',-75);
INSERT INTO "sightings" VALUES(58,'20:DA:45:0A:81:8B','2026-10-25T14:35:20.500000',-70);
INSERT INTO "sightings" VALUES(59,'CD:5E:DF:7F:E2:35','2026-10-25T15:05:20.500000',-65);
INSERT INTO "sightings" VALUES(60,'20:DA:45:0A:81:8B','2026-10-25T15:35:20.500000',-90);
INSERT INTO "sightings" VALUES(61,'CD:5E:DF:7F:E2:35','2026-10-25T16:05:20.500000',-70);
INSERT INTO "sightings" VALUES(62,'CD:5E:DF:7F:E2:35','2026-10-25T16:15:20.500000',-71);
INSERT INTO "sightings" VALUES(63,'04:B4:5B:A0:3A:25','2026-10-25T16:50:20.500000',-61);
INSERT INTO "sightings" VALUES(64,'FB:C0:E9:61:B7:3E','2026-10-25T17:02:20.500000',-43);
INSERT INTO "sightings" VALUES(65,'5E:87:E1:66:FD:88','2026-10-25T17:32:20.500000',-39);
INSERT INTO "sightings" VALUES(66,'F3:DB:AA:23:5D:01','2026-10-25T17:42:40.500000',-50);
INSERT INTO "sightings" VALUES(67,'CD:5E:DF:7F:E2:35','2026-10-25T18:12:40.500000',-75);
INSERT INTO "sightings" VALUES(68,'0C:A1:45:D2:00:4A','2026-10-25T18:22:40.500000',-94);
INSERT INTO "sightings" VALUES(69,'CD:5E:DF:7F:E2:35','2026-10-25T18:28:00.500000',-55);
INSERT INTO "sightings" VALUES(70,'F3:DB:AA:23:5D:01','2026-10-25T18:28:20.500000',-65);
INSERT INTO "sightings" VALUES(71,'5E:87:E1:66:FD:88','2026-10-25T18:35:00.500000',-77);
INSERT INTO "sightings" VALUES(72,'5E:87:E1:66:FD:88','2026-10-25T19:16:00.500000',-47);
INSERT INTO "sightings" VALUES(73,'34:70:C8:73:F4:3C','2026-10-25T19:47:40.500000',-56);
INSERT INTO "sightings" VALUES(74,'CD:5E:DF:7F:E2:35','2026-10-25T19:58:40.500000',-68);
INSERT INTO "sightings" VALUES(75,'04:B4:5B:A0:3A:25','2026-10-25T20:08:40.500000',-58);
INSERT INTO "sightings" VALUES(76,'24:BE:72:DB:22:2B','2026-10-25T20:09:40.500000',-44);
INSERT INTO "sightings" VALUES(77,'20:DA:45:0A:81:8B','2026-10-25T20:19:40.500000',-69);
INSERT INTO "sightings" VALUES(78,'20:DA:45:0A:81:8B','2026-10-25T20:29:40.500000',-72);
INSERT INTO "sightings" VALUES(79,'18:6F:8F:B3:6F:97','2026-10-25T20:35:00.500000',-50);
INSERT INTO "sightings" VALUES(80,'18:6F:8F:B3:6F:97','2026-10-25T21:16:20.500000',NULL);
INSERT INTO "sightings" VALUES(81,'F3:DB:AA:23:5D:01','2026-10-25T21:16:40.500000',-73);
INSERT INTO "sightings" VALUES(82,'0C:A1:45:D2:00:4A','2026-10-25T21:17:40.500000',-40);
INSERT INTO "sightings" VALUES(83,'FB:C0:E9:61:B7:3E','2026-10-25T21:27:40.500000',-68);
INSERT INTO "sightings" VALUES(84,'FB:C0:E9:61:B7:3E','2026-10-25T21:28:40.500000',-86);
INSERT INTO "sightings" VALUES(85,'5E:87:E1:66:FD:88','2026-10-25T21:38:40.500000',-83);
INSERT INTO "sightings" VALUES(86,'F3:DB:AA:23:5D:01','2026-10-25T21:50:40.500000',-49);
INSERT INTO "sightings" VALUES(87,'6A:50:45:1B:C4:00','2026-10-25T21:56:00.500000',NULL);
INSERT INTO "sightings" VALUES(88,'24:BE:72:DB:22:2B','2026-10-25T22:26:00.500000',-64);
INSERT INTO "sightings" VALUES(89,'04:54:3B:DE:37:CF','2026-10-25T22:31:00.500000',-69);
INSERT INTO "sightings" VALUES(90,'18:6F:8F:B3:6F:97','2026-10-25T22:31:20.500000',NULL);
INSERT INTO "sightings" VALUES(91,'18:6F:8F:B3:6F:97','2026-10-25T22:43:20.500000',NULL);
INSERT INTO "sightings" VALUES(92,'18:6F:8F:B3:6F:97','2026-10-25T23:19:40.500000',-93);
INSERT INTO "sightings" VALUES(93,'70:94:81:0D:37:44','2026-10-25T23:20:00.500000',-54);
INSERT INTO "sightings" VALUES(94,'70:94:81:0D:37:44','2026-10-25T23:55:00.500000',-57);
INSERT INTO "sightings" VALUES(95,'20:DA:45:0A:81:8B','2026-10-26T00:00:00.500000',-43);
INSERT INTO "sightings" VALUES(96,'34:70:C8:73:F4:3C','2026-10-26T00:31:00.500000',-58);
INSERT INTO "sightings" VALUES(97,'FB:C0:E9:61:B7:3E','2026-10-26T01:01:00.500000',NULL);
INSERT INTO "sightings" VALUES(98,'5E:87:E1:66:FD:88','2026-10-26T01:02:00.500000',-57);
INSERT INTO "sightings" VALUES(99,'0C:A1:45:D2:00:4A','2026-10-26T01:14:00.500000',-56);
INSERT INTO "sightings" VALUES(100,'FB:C0:E9:61:B7:3E','2026-10-26T01:15:00.500000',-75);
INSERT INTO "sightings" VALUES(101,'5E:87:E1:66:FD:88','2026-10-26T01:21:00.500000',-38);
INSERT INTO "sightings" VALUES(102,'6A:50:45:1B:C4:00','2026-10-26T02:01:00.500000',-84);
INSERT INTO "sightings" VALUES(103,'F3:DB:AA:23:5D:01','2026-10-26T03:01:00.500000',-48);
INSERT INTO "sightings" VALUES(104,'70:94:81:0D:37:44','2026-10-26T03:07:00.500000',-57);
INSERT INTO "sightings" VALUES(105,'04:54:3B:DE:37:CF','2026-10-26T03:18:00.500000',-78);
INSERT INTO "sightings" VALUES(106,'34:70:C8:73:F4:3C','2026-10-26T03:28:00.500000',-59);
INSERT INTO "sightings" VALUES(107,'CD:5E:DF:7F:E2:35','2026-10-26T03:29:20.500000',-68);
INSERT INTO "sightings" VALUES(108,'18:6F:8F:B3:6F:97','2026-10-26T03:59:40.500000',-76);
INSERT INTO "sightings" VALUES(109,'F3:DB:AA:23:5D:01','2026-10-26T04:00:00.500000',-61);
INSERT INTO "sightings" VALUES(110,'04:54:3B:DE:37:CF','2026-10-26T04:00:20.500000',-84);
INSERT INTO "sightings" VALUES(111,'04:54:3B:DE:37:CF','2026-10-26T04:06:20.500000',NULL);
INSERT INTO "sightings" VALUES(112,'70:94:81:0D:37:44','2026-10-26T04:16:20.500000',NULL);
INSERT INTO "sightings" VALUES(113,'20:DA:45:0A:81:8B','2026-10-26T04:51:20.500000',NULL);
INSERT INTO "sightings" VALUES(114,'70:94:81:0D:37:44','2026-10-26T04:52:20.500000',-93);
INSERT INTO "sightings" VALUES(115,'5E:87:E1:66:FD:88','2026-10-26T04:53:40.500000',-57);
INSERT INTO "sightings" VALUES(116,'04:54:3B:DE:37:CF','2026-10-26T05:39:40.500000',-41);
INSERT INTO "sightings" VALUES(117,'18:6F:8F:B3:6F:97','2026-10-26T05:40:20.500000',-66);
INSERT INTO "sightings" VALUES(118,'24:BE:72:DB:22:2B','2026-10-26T05:40:40.500000',-41);
INSERT INTO "sightings" VALUES(119,'CD:5E:DF:7F:E2:35','2026-10-26T05:41:40.500000',-80);
INSERT INTO "sightings" VALUES(120,'5E:87:E1:66:FD:88','2026-10-26T06:51:40.500000',-74);
INSERT INTO "sightings" VALUES(121,'FB:C0:E9:61:B7:3E','2026-10-26T06:52:40.500000',-38);
INSERT INTO "sightings" VALUES(122,'18:6F:8F:B3:6F:97','2026-10-26T06:57:40.500000',-80);
INSERT INTO "sightings" VALUES(123,'04:B4:5B:A0:3A:25','2026-10-26T07:28:20.500000',-76);
INSERT INTO "sightings" VALUES(124,'F3:DB:AA:23:5D:01','2026-10-26T07:38:20.500000',-53);
INSERT INTO "sightings" VALUES(125,'04:54:3B:DE:37:CF','2026-10-26T07:43:20.500000',-47);
INSERT INTO "sightings" VALUES(126,'04:B4:5B:A0:3A:25','2026-10-26T07:44:20.500000',-56);
INSERT INTO "sightings" VALUES(127,'18:6F:8F:B3:6F:97','2026-10-26T07:44:40.500000',-82);
INSERT INTO "sightings" VALUES(128,'20:DA:45:0A:81:8B','2026-10-26T07:45:00.500000',-90);
INSERT INTO "sightings" VALUES(129,'CD:5E:DF:7F:E2:35','2026-10-26T07:46:00.500000',-72);
INSERT INTO "sightings" VALUES(130,'18:6F:8F:B3:6F:97','2026-10-26T07:46:20.500000',-93);
INSERT INTO "sightings" VALUES(131,'6A:50:45:1B:C4:00','2026-10-26T07:56:20.500000',-83);
INSERT INTO "sightings" VALUES(132,'04:B4:5B:A0:3A:25','2026-10-26T07:57:20.500000',-66);
INSERT INTO "sightings" VALUES(133,'6A:50:45:1B:C4:00','2026-10-26T08:13:20.500000',-50);
INSERT INTO "sightings" VALUES(134,'F3:DB:AA:23:5D:01','2026-10-26T08:13:40.500000',-79);
INSERT INTO "sightings" VALUES(135,'24:BE:72:DB:22:2B','2026-10-26T08:43:40.500000',-95);
INSERT INTO "sightings" VALUES(136,'5E:87:E1:66:FD:88','2026-10-26T08:54:00.500000',-52);
INSERT INTO "sightings" VALUES(137,'04:54:3B:DE:37:CF','2026-10-26T09:19:00.500000',NULL);
INSERT INTO "sightings" VALUES(138,'FB:C0:E9:61:B7:3E','2026-10-26T09:25:00.500000',-51);
INSERT INTO "sightings" VALUES(139,'5E:87:E1:66:FD:88','2026-10-26T09:55:20.500000',-54);
INSERT INTO "sightings" VALUES(140,'0C:A1:45:D2:00:4A','2026-10-26T10:35:20.500000',-68);
INSERT INTO "sightings" VALUES(141,'24:BE:72:DB:22:2B','2026-10-26T10:40:20.500000',NULL);
INSERT INTO "sightings" VALUES(142,'70:94:81:0D:37:44','2026-10-26T11:10:20.500000',-79);
INSERT INTO "sightings" VALUES(143,'18:6F:8F:B3:6F:97','2026-10-26T11:11:20.500000',-80);
INSERT INTO "sightings" VALUES(144,'24:BE:72:DB:22:2B','2026-10-26T11:11:40.500000',-38);
INSERT INTO "sightings" VALUES(145,'70:94:81:0D:37:44','2026-10-26T11:47:40.500000',-48);
INSERT INTO "sightings" VALUES(146,'18:6F:8F:B3:6F:97','2026-10-26T12:17:40.500000',-83);
INSERT INTO "sightings" VALUES(147,'34:70:C8:73:F4:3C','2026-10-26T12:47:40.500000',-75);
INSERT INTO "sightings" VALUES(148,'04:B4:5B:A0:3A:25','2026-10-26T13:35:00.500000',-77);
INSERT INTO "sightings" VALUES(149,'0C:A1:45:D2:00:4A','2026-10-26T13:41:00.500000',-95);
INSERT INTO "sightings" VALUES(150,'18:6F:8F:B3:6F:97','2026-10-26T14:11:00.500000',-74);
INSERT INTO "sightings" VALUES(151,'04:B4:5B:A0:3A:25','2026-10-26T14:41:20.500000',NULL);
INSERT INTO "sightings" VALUES(152,'34:70:C8:73:F4:3C','2026-10-26T15:27:00.500000',-52);
INSERT INTO "sightings" VALUES(153,'04:B4:5B:A0:3A:25','2026-10-26T16:38:00.500000',-90);
INSERT INTO "sightings" VALUES(154,'CD:5E:DF:7F:E2:35','2026-10-26T16:39:00.500000',-62);
INSERT INTO "sightings" VALUES(155,'18:6F:8F:B3:6F:97','2026-10-26T16:59:20.500000',-65);
INSERT INTO "sightings" VALUES(156,'24:BE:72:DB:22:2B','2026-10-26T16:59:40.500000',-87);
INSERT INTO "sightings" VALUES(157,'5E:87:E1:66:FD:88','2026-10-26T17:00:00.500000',-58);
INSERT INTO "sightings" VALUES(158,'04:54:3B:DE:37:CF','2026-10-26T17:40:00.500000',-41);
INSERT INTO "sightings" VALUES(159,'5E:87:E1:66:FD:88','2026-10-26T18:20:00.500000',-40);
INSERT INTO "sightings" VALUES(160,'5E:87:E1:66:FD:88','2026-10-26T19:00:00.500000',-43);
INSERT INTO "sightings" VALUES(161,'34:70:C8:73:F4:3C','2026-10-26T19:12:20.500000',-43);
INSERT INTO "sightings" VALUES(162,'04:54:3B:DE:37:CF','2026-10-26T19:42:20.500000',-53);
INSERT INTO "sightings" VALUES(163,'0C:A1:45:D2:00:4A','2026-10-26T20:23:20.500000',-90);
INSERT INTO "sightings" VALUES(164,'0C:A1:45:D2:00:4A','2026-10-26T21:41:00.500000',-76);
INSERT INTO "sightings" VALUES(165,'04:B4:5B:A0:3A:25','2026-10-26T22:21:00.500000',-61);
INSERT INTO "sightings" VALUES(166,'24:BE:72:DB:22:2B','2026-10-26T22:31:00.500000',-71);
INSERT INTO "sightings" VALUES(167,'18:6F:8F:B3:6F:97','2026-10-26T22:41:20.500000',-59);
INSERT INTO "sightings" VALUES(168,'04:54:3B:DE:37:CF','2026-10-26T22:42:20.500000',-89);
INSERT INTO "sightings" VALUES(169,'24:BE:72:DB:22:2B','2026-10-26T22:52:20.500000',-52);
INSERT INTO "sightings" VALUES(170,'70:94:81:0D:37:44','2026-10-26T23:27:20.500000',-40);
INSERT INTO "sightings" VALUES(171,'0C:A1:45:D2:00:4A','2026-10-27T00:27:20.500000',-76);
INSERT INTO "sightings" VALUES(172,'24:BE:72:DB:22:2B','2026-10-27T00:27:40.500000',-63);
INSERT INTO "sightings" VALUES(173,'24:BE:72:DB:22:2B','2026-10-27T01:12:40.500000',-65);
INSERT INTO "sightings" VALUES(174,'04:B4:5B:A0:3A:25','2026-10-27T01:13:40.500000',-61);
INSERT INTO "sightings" VALUES(175,'04:B4:5B:A0:3A:25','2026-10-27T01:54:40.500000',-51);
INSERT INTO "sightings" VALUES(176,'CD:5E:DF:7F:E2:35','2026-10-27T02:24:40.500000',-78);
INSERT INTO "sightings" VALUES(177,'34:70:C8:73:F4:3C','2026-10-27T02:36:40.500000',-88);
INSERT INTO "sightings" VALUES(178,'CD:5E:DF:7F:E2:35','2026-10-27T03:06:40.500000',-47);
INSERT INTO "sightings" VALUES(179,'24:BE:72:DB:22:2B','2026-10-27T03:39:00.500000',-39);
INSERT INTO "sightings" VALUES(180,'5E:87:E1:66:FD:88','2026-10-27T04:09:00.500000',-54);
INSERT INTO "sightings" VALUES(181,'CD:5E:DF:7F:E2:35','2026-10-27T04:54:00.500000',-40);
INSERT INTO "sightings" VALUES(182,'70:94:81:0D:37:44','2026-10-27T04:59:00.500000',-36);
INSERT INTO "sightings" VALUES(183,'70:94:81:0D:37:44','2026-10-27T05:09:00.500000',-86);
INSERT INTO "sightings" VALUES(184,'70:94:81:0D:37:44','2026-10-27T05:19:00.500000',-73);
INSERT INTO "sightings" VALUES(185,'70:94:81:0D:37:44','2026-10-27T06:09:20.500000',-58);
INSERT INTO "sightings" VALUES(186,'34:70:C8:73:F4:3C','2026-10-27T06:19:40.500000',-75);
INSERT INTO "sightings" VALUES(187,'70:94:81:0D:37:44','2026-10-27T06:51:00.500000',-93);
INSERT INTO "sightings" VALUES(188,'04:B4:5B:A0:3A:25','2026-10-27T06:52:00.500000',-81);
INSERT INTO "sightings" VALUES(189,'0C:A1:45:D2:00:4A','2026-10-27T07:02:00.500000',-93);
INSERT INTO "sightings" VALUES(190,'70:94:81:0D:37:44','2026-10-27T07:07:00.500000',-74);
INSERT INTO "sightings" VALUES(191,'CD:5E:DF:7F:E2:35','2026-10-27T07:37:00.500000',-50);
INSERT INTO "sightings" VALUES(192,'20:DA:45:0A:81:8B','2026-10-27T07:38:00.500000',-52);
INSERT INTO "sightings" VALUES(193,'04:B4:5B:A0:3A:25','2026-10-27T08:09:00.500000',-43);
INSERT INTO "sightings" VALUES(194,'24:BE:72:DB:22:2B','2026-10-27T08:24:00.500000',-52);
INSERT INTO "sightings" VALUES(195,'F3:DB:AA:23:5D:01','2026-10-27T08:34:00.500000',-66);
INSERT INTO "sightings" VALUES(196,'CD:5E:DF:7F:E2:35','2026-10-27T08:44:20.500000',-90);
INSERT INTO "sightings" VALUES(197,'6A:50:45:1B:C4:00','2026-10-27T09:44:20.500000',-47);
INSERT INTO "sightings" VALUES(198,'04:54:3B:DE:37:CF','2026-10-27T10:19:20.500000',NULL);
INSERT INTO "sightings" VALUES(199,'6A:50:45:1B:C4:00','2026-10-27T10:24:20.500000',-82);
INSERT INTO "sightings" VALUES(200,'04:B4:5B:A0:3A:25','2026-10-27T10:30:20.500000',-64);
INSERT INTO "sightings" VALUES(201,'5E:87:E1:66:FD:88','2026-10-27T10:40:20.500000',-78);
INSERT INTO "sightings" VALUES(202,'34:70:C8:73:F4:3C','2026-10-27T10:51:20.500000',-91);
INSERT INTO "sightings" VALUES(203,'5E:87:E1:66:FD:88','2026-10-27T11:22:20.500000',-80);
INSERT INTO "sightings" VALUES(204,'24:BE:72:DB:22:2B','2026-10-27T11:37:20.500000',NULL);
INSERT INTO "sightings" VALUES(205,'0C:A1:45:D2:00:4A','2026-10-27T11:42:40.500000',-43);
INSERT INTO "sightings" VALUES(206,'04:54:3B:DE:37:CF','2026-10-27T12:12:40.500000',-48);
INSERT INTO "sightings" VALUES(207,'CD:5E:DF:7F:E2:35','2026-10-27T12:52:40.500000',-95);
INSERT INTO "sightings" VALUES(208,'CD:5E:DF:7F:E2:35','2026-10-27T12:57:40.500000',-74);
INSERT INTO "sightings" VALUES(209,'5E:87:E1:66:FD:88','2026-10-27T12:58:00.500000',-40);
INSERT INTO "sightings" VALUES(210,'24:BE:72:DB:22:2B','2026-10-27T12:59:00.500000',-53);
INSERT INTO "sightings" VALUES(211,'24:BE:72:DB:22:2B','2026-10-27T13:09:00.500000',-94);
INSERT INTO "sightings" VALUES(212,'70:94:81:0D:37:44','2026-10-27T13:09:20.500000',-82);
INSERT INTO "sightings" VALUES(213,'04:54:3B:DE:37:CF','2026-10-27T13:19:20.500000',-72);
INSERT INTO "sightings" VALUES(214,'24:BE:72:DB:22:2B','2026-10-27T13:30:40.500000',-38);
INSERT INTO "sightings" VALUES(215,'04:B4:5B:A0:3A:25','2026-10-27T13:36:40.500000',-42);
INSERT INTO "sightings" VALUES(216,'FB:C0:E9:61:B7:3E','2026-10-27T13:43:00.500000',-40);
INSERT INTO "sightings" VALUES(217,'5E:87:E1:66:FD:88','2026-10-27T13:53:00.500000',-65);
INSERT INTO "sightings" VALUES(218,'70:94:81:0D:37:44','2026-10-27T13:53:20.500000',-92);
INSERT INTO "sightings" VALUES(219,'0C:A1:45:D2:00:4A','2026-10-27T14:03:20.500000',-38);
INSERT INTO "sightings" VALUES(220,'20:DA:45:0A:81:8B','2026-10-27T14:19:20.500000',-36);
INSERT INTO "sightings" VALUES(221,'5E:87:E1:66:FD:88','2026-10-27T15:29:40.500000',-79);
INSERT INTO "sightings" VALUES(222,'34:70:C8:73:F4:3C','2026-10-27T15:30:40.500000',-53);
INSERT INTO "sightings" VALUES(223,'70:94:81:0D:37:44','2026-10-27T16:05:40.500000',-55);
INSERT INTO "sightings" VALUES(224,'CD:5E:DF:7F:E2:35','2026-10-27T16:15:40.500000',-60);
INSERT INTO "sightings" VALUES(225,'18:6F:8F:B3:6F:97','2026-10-27T16:50:40.500000',-89);
INSERT INTO "sightings" VALUES(226,'34:70:C8:73:F4:3C','2026-10-27T17:20:40.500000',-87);
INSERT INTO "sightings" VALUES(227,'34:70:C8:73:F4:3C','2026-10-27T17:21:40.500000',-43);
INSERT INTO "sightings" VALUES(228,'70:94:81:0D:37:44','2026-10-27T18:02:00.500000',-62);
INSERT INTO "sightings" VALUES(229,'20:DA:45:0A:81:8B','2026-10-27T18:02:20.500000',-41);
INSERT INTO "sightings" VALUES(230,'5E:87:E1:66:FD:88','2026-10-27T18:03:00.500000',-45);
INSERT INTO "sightings" VALUES(231,'04:54:3B:DE:37:CF','2026-10-27T18:13:00.500000',-90);
INSERT INTO "sightings" VALUES(232,'04:B4:5B:A0:3A:25','2026-10-27T18:43:20.500000',-61);
INSERT INTO "sightings" VALUES(233,'F3:DB:AA:23:5D:01','2026-10-27T18:44:20.500000',-84);
INSERT INTO "sightings" VALUES(234,'70:94:81:0D:37:44','2026-10-27T18:46:20.500000',-73);
INSERT INTO "sightings" VALUES(235,'20:DA:45:0A:81:8B','2026-10-27T19:26:40.500000',-53);
INSERT INTO "sightings" VALUES(236,'5E:87:E1:66:FD:88','2026-10-27T19:31:40.500000',-50);
INSERT INTO "sightings" VALUES(237,'FB:C0:E9:61:B7:3E','2026-10-27T19:42:40.500000',-68);
INSERT INTO "sightings" VALUES(238,'24:BE:72:DB:22:2B','2026-10-27T20:17:40.500000',-64);
INSERT INTO "sightings" VALUES(239,'6A:50:45:1B:C4:00','2026-10-27T20:20:20.500000',NULL);
INSERT INTO "sightings" VALUES(240,'5E:87:E1:66:FD:88','2026-10-27T20:20:40.500000',-74);
INSERT INTO "sightings" VALUES(241,'F3:DB:AA:23:5D:01','2026-10-27T20:21:40.500000',NULL);
INSERT INTO "sightings" VALUES(242,'24:BE:72:DB:22:2B','2026-10-27T20:31:40.500000',-79);
INSERT INTO "sightings" VALUES(243,'34:70:C8:73:F4:3C','2026-10-27T20:41:40.500000',NULL);
INSERT INTO "sightings" VALUES(244,'CD:5E:DF:7F:E2:35','2026-10-27T20:42:00.500000',-74);
INSERT INTO "sightings" VALUES(245,'5E:87:E1:66:FD:88','2026-10-27T21:03:00.500000',-62);
INSERT INTO "sightings" VALUES(246,'04:54:3B:DE:37:CF','2026-10-27T21:33:00.500000',-54);
INSERT INTO "sightings" VALUES(247,'6A:50:45:1B:C4:00','2026-10-27T21:38:00.500000',-42);
INSERT INTO "sightings" VALUES(248,'CD:5E:DF:7F:E2:35','2026-10-27T21:38:20.500000',-88);
INSERT INTO "sightings" VALUES(249,'5E:87:E1:66:FD:88','2026-10-27T21:48:20.500000',-78);
INSERT INTO "sightings" VALUES(250,'5E:87:E1:66:FD:88','2026-10-27T21:53:20.500000',-44);
INSERT INTO "sightings" VALUES(251,'34:70:C8:73:F4:3C','2026-10-27T22:08:20.500000',-56);
INSERT INTO "sightings" VALUES(252,'F3:DB:AA:23:5D:01','2026-10-27T22:39:20.500000',-42);
INSERT INTO "sightings" VALUES(253,'24:BE:72:DB:22:2B','2026-10-27T23:09:20.500000',-59);
INSERT INTO "sightings" VALUES(254,'18:6F:8F:B3:6F:97','2026-10-27T23:10:20.500000',-47);
INSERT INTO "sightings" VALUES(255,'CD:5E:DF:7F:E2:35','2026-10-27T23:20:20.500000',-64);
INSERT INTO "sightings" VALUES(256,'0C:A1:45:D2:00:4A','2026-10-27T23:50:20.500000',-57);
INSERT INTO "sightings" VALUES(257,'24:BE:72:DB:22:2B','2026-10-27T23:51:20.500000',-85);
INSERT INTO "sightings" VALUES(258,'6A:50:45:1B:C4:00','2026-10-28T00:01:20.500000',-86);
INSERT INTO "sightings" VALUES(259,'FB:C0:E9:61:B7:3E','2026-10-28T00:31:20.500000',-88);
INSERT INTO "sightings" VALUES(260,'6A:50:45:1B:C4:00','2026-10-28T00:32:20.500000',-90);
INSERT INTO "sightings" VALUES(261,'34:70:C8:73:F4:3C','2026-10-28T00:47:20.500000',-91);
INSERT INTO "sightings" VALUES(262,'F3:DB:AA:23:5D:01','2026-10-28T00:52:20.500000',-85);
INSERT INTO "sightings" VALUES(263,'04:54:3B:DE:37:CF','2026-10-28T01:02:20.500000',-44);
INSERT INTO "sightings" VALUES(264,'70:94:81:0D:37:44','2026-10-28T01:12:20.500000',-53);
INSERT INTO "sightings" VALUES(265,'04:54:3B:DE:37:CF','2026-10-28T01:22:40.500000',-73);
INSERT INTO "sightings" VALUES(266,'04:B4:5B:A0:3A:25','2026-10-28T01:23:00.500000',-85);
INSERT INTO "sightings" VALUES(267,'04:54:3B:DE:37:CF','2026-10-28T01:24:00.500000',-58);
INSERT INTO "sightings" VALUES(268,'F3:DB:AA:23:5D:01','2026-10-28T01:34:00.500000',-76);
INSERT INTO "sightings" VALUES(269,'34:70:C8:73:F4:3C','2026-10-28T02:04:00.500000',-59);
INSERT INTO "sightings" VALUES(270,'CD:5E:DF:7F:E2:35','2026-10-28T02:14:00.500000',-90);
INSERT INTO "sightings" VALUES(271,'04:54:3B:DE:37:CF','2026-10-28T02:24:00.500000',-73);
INSERT INTO "sightings" VALUES(272,'70:94:81:0D:37:44','2026-10-28T02:34:00.500000',-56);
INSERT INTO "sightings" VALUES(273,'04:B4:5B:A0:3A:25','2026-10-28T02:41:00.500000',-77);
INSERT INTO "sightings" VALUES(274,'F3:DB:AA:23:5D:01','2026-10-28T02:46:00.500000',-55);
INSERT INTO "sightings" VALUES(275,'CD:5E:DF:7F:E2:35','2026-10-28T02:47:00.500000',-38);
INSERT INTO "sightings" VALUES(276,'04:54:3B:DE:37:CF','2026-10-28T03:28:00.500000',-95);
INSERT INTO "sightings" VALUES(277,'20:DA:45:0A:81:8B','2026-10-28T03:58:20.500000',-59);
INSERT INTO "sightings" VALUES(278,'F3:DB:AA:23:5D:01','2026-10-28T03:58:40.500000',-56);
INSERT INTO "sightings" VALUES(279,'6A:50:45:1B:C4:00','2026-10-28T04:28:40.500000',-49);
INSERT INTO "sightings" VALUES(280,'04:B4:5B:A0:3A:25','2026-10-28T04:30:00.500000',-53);
INSERT INTO "sightings" VALUES(281,'04:B4:5B:A0:3A:25','2026-10-28T04:30:20.500000',-82);
INSERT INTO "sightings" VALUES(282,'20:DA:45:0A:81:8B','2026-10-28T04:40:20.500000',-79);
INSERT INTO "sightings" VALUES(283,'5E:87:E1:66:FD:88','2026-10-28T05:20:20.500000',-71);
INSERT INTO "sightings" VALUES(284,'34:70:C8:73:F4:3C','2026-10-28T05:35:20.500000',-69);
INSERT INTO "sightings" VALUES(285,'FB:C0:E9:61:B7:3E','2026-10-28T05:40:20.500000',-53);
INSERT INTO "sightings" VALUES(286,'04:54:3B:DE:37:CF','2026-10-28T06:01:20.500000',-66);
INSERT INTO "sightings" VALUES(287,'6A:50:45:1B:C4:00','2026-10-28T06:25:20.500000',-82);
INSERT INTO "sightings" VALUES(288,'FB:C0:E9:61:B7:3E','2026-10-28T07:00:20.500000',-92);
INSERT INTO "sightings" VALUES(289,'FB:C0:E9:61:B7:3E','2026-10-28T07:10:20.500000',-37);
INSERT INTO "sightings" VALUES(290,'04:B4:5B:A0:3A:25','2026-10-28T08:41:40.500000',-44);
INSERT INTO "sightings" VALUES(291,'04:54:3B:DE:37:CF','2026-10-28T08:42:40.500000',-52);
INSERT INTO "sightings" VALUES(292,'5E:87:E1:66:FD:88','2026-10-28T08:47:40.500000',NULL);
INSERT INTO "sightings" VALUES(293,'04:54:3B:DE:37:CF','2026-10-28T09:02:40.500000',-87);
INSERT INTO "sightings" VALUES(294,'18:6F:8F:B3:6F:97','2026-10-28T09:03:40.500000',-51);
INSERT INTO "sightings" VALUES(295,'FB:C0:E9:61:B7:3E','2026-10-28T09:43:40.500000',-67);
INSERT INTO "sightings" VALUES(296,'FB:C0:E9:61:B7:3E','2026-10-28T09:49:00.500000',-59);
INSERT INTO "sightings" VALUES(297,'04:54:3B:DE:37:CF','2026-10-28T09:54:00.500000',-50);
INSERT INTO "sightings" VALUES(298,'0C:A1:45:D2:00:4A','2026-10-28T09:55:00.500000',-42);
INSERT INTO "sightings" VALUES(299,'18:6F:8F:B3:6F:97','2026-10-28T11:01:00.500000',-58);
INSERT INTO "sightings" VALUES(300,'24:BE:72:DB:22:2B','2026-10-28T11:31:00.500000',-65);
INSERT INTO "sightings" VALUES(301,'FB:C0:E9:61:B7:3E','2026-10-28T12:41:00.500000',-44);
INSERT INTO "sightings" VALUES(302,'F3:DB:AA:23:5D:01','2026-10-28T12:52:00.500000',-43);
INSERT INTO "sightings" VALUES(303,'18:6F:8F:B3:6F:97','2026-10-28T12:52:20.500000',NULL);
INSERT INTO "sightings" VALUES(304,'0C:A1:45:D2:00:4A','2026-10-28T12:52:40.500000',-71);
INSERT INTO "sightings" VALUES(305,'6A:50:45:1B:C4:00','2026-10-28T13:23:40.500000',-90);
INSERT INTO "sightings" VALUES(306,'6A:50:45:1B:C4:00','2026-10-28T13:33:40.500000',-82);
INSERT INTO "sightings" VALUES(307,'6A:50:45:1B:C4:00','2026-10-28T13:43:40.500000',NULL);
INSERT INTO "sightings" VALUES(308,'18:6F:8F:B3:6F:97','2026-10-28T13:48:40.500000',-38);
INSERT INTO "sightings" VALUES(309,'04:54:3B:DE:37:CF','2026-10-28T13:54:40.500000',-54);
INSERT INTO "sightings" VALUES(310,'FB:C0:E9:61:B7:3E','2026-10-28T15:00:40.500000',-44);
INSERT INTO "sightings" VALUES(311,'04:54:3B:DE:37:CF','2026-10-28T15:01:00.500000',-50);
INSERT INTO "sightings" VALUES(312,'CD:5E:DF:7F:E2:35','2026-10-28T15:31:00.500000',-51);
INSERT INTO "sightings" VALUES(313,'FB:C0:E9:61:B7:3E','2026-10-28T16:02:00.500000',-49);
INSERT INTO "sightings" VALUES(314,'20:DA:45:0A:81:8B','2026-10-28T16:32:20.500000',NULL);
INSERT INTO "sightings" VALUES(315,'FB:C0:E9:61:B7:3E','2026-10-28T17:02:20.500000',-69);
INSERT INTO "sightings" VALUES(316,'34:70:C8:73:F4:3C','2026-10-28T17:53:40.500000',-87);
INSERT INTO "sightings" VALUES(317,'04:54:3B:DE:37:CF','2026-10-28T18:33:40.500000',NULL);
INSERT INTO "sightings" VALUES(318,'04:54:3B:DE:37:CF','2026-10-28T18:34:00.500000',NULL);
INSERT INTO "sightings" VALUES(319,'20:DA:45:0A:81:8B','2026-10-28T18:34:20.500000',-57);
INSERT INTO "sightings" VALUES(320,'04:B4:5B:A0:3A:25','2026-10-28T19:09:40.500000',-81);
INSERT INTO "sightings" VALUES(321,'70:94:81:0D:37:44','2026-10-28T19:41:00.500000',NULL);
INSERT INTO "sightings" VALUES(322,'34:70:C8:73:F4:3C','2026-10-28T20:11:20.500000',-39);
INSERT INTO "sightings" VALUES(323,'18:6F:8F:B3:6F:97','2026-10-28T20:21:20.500000',NULL);
INSERT INTO "sightings" VALUES(324,'F3:DB:AA:23:5D:01','2026-10-28T20:32:20.500000',-57);
INSERT INTO "sightings" VALUES(325,'18:6F:8F:B3:6F:97','2026-10-28T21:02:20.500000',-37);
INSERT INTO "sightings" VALUES(326,'24:BE:72:DB:22:2B','2026-10-28T21:12:40.500000',-37);
INSERT INTO "sightings" VALUES(327,'20:DA:45:0A:81:8B','2026-10-28T21:43:00.500000',NULL);
INSERT INTO "sightings" VALUES(328,'04:54:3B:DE:37:CF','2026-10-28T22:48:20.500000',-57);
INSERT INTO "sightings" VALUES(329,'5E:87:E1:66:FD:88','2026-10-28T23:19:20.500000',-86);
INSERT INTO "sightings" VALUES(330,'20:DA:45:0A:81:8B','2026-10-28T23:30:40.500000',-63);
INSERT INTO "sightings" VALUES(331,'24:BE:72:DB:22:2B','2026-10-28T23:40:40.500000',-65);
INSERT INTO "sightings" VALUES(332,'20:DA:45:0A:81:8B','2026-10-29T00:22:00.500000',-61);
INSERT INTO "sightings" VALUES(333,'F3:DB:AA:23:5D:01','2026-10-29T00:32:40.500000',-73);
INSERT INTO "sightings" VALUES(334,'34:70:C8:73:F4:3C','2026-10-29T00:33:00.500000',-87);
INSERT INTO "sightings" VALUES(335,'F3:DB:AA:23:5D:01','2026-10-29T00:34:00.500000',-86);
INSERT INTO "sightings" VALUES(336,'FB:C0:E9:61:B7:3E','2026-10-29T00:39:00.500000',NULL);
INSERT INTO "sightings" VALUES(337,'5E:87:E1:66:FD:88','2026-10-29T00:40:00.500000',-85);
INSERT INTO "sightings" VALUES(338,'CD:5E:DF:7F:E2:35','2026-10-29T01:10:00.500000',-84);
INSERT INTO "sightings" VALUES(339,'6A:50:45:1B:C4:00','2026-10-29T01:12:00.500000',-63);
INSERT INTO "sightings" VALUES(340,'AA:AA:AA:AA:AA:AA','2026-10-25T10:00:00',-50);
INSERT INTO "sightings" VALUES(341,'34:70:C8:73:F4:3C','yesterday',-40);
CREATE TABLE type_alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mac TEXT NOT NULL,
    device_type TEXT,
    reason TEXT NOT NULL DEFAULT 'type',   -- 'type' (type alert) or 'watched'
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    dismissed_at TEXT
);
INSERT INTO "type_alerts" VALUES(1,'F3:DB:AA:23:5D:01','phone','watched','2026-10-25T18:28:20.500000','2026-10-25T18:28:20.500000','2026-10-25T19:46:40.500000');
INSERT INTO "type_alerts" VALUES(2,'20:DA:45:0A:81:8B','attack','watched','2026-10-28T21:43:00.500000','2026-10-28T21:43:00.500000',NULL);
INSERT INTO "type_alerts" VALUES(3,'00:00:00:00:00:01',NULL,'odd','2026-10-25T01:00:00','2026-10-25T01:00:00',NULL);
CREATE TABLE wigle_lookup_cache (
    mac TEXT PRIMARY KEY,
    vendor TEXT,
    checked_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
INSERT INTO "wigle_lookup_cache" VALUES('00:11:22:33:44:55','Acme','2026-10-25 01:15:00');
INSERT INTO "wigle_lookup_cache" VALUES('00:11:22:33:44:56',NULL,'2026-10-26 09:00:00');
CREATE INDEX idx_type_alerts_open ON type_alerts(dismissed_at, mac);
CREATE INDEX idx_rf_hits_ts ON rf_hits(ts);
CREATE INDEX idx_rf_readings_ts ON rf_readings(ts);
CREATE INDEX idx_ear_heard_ear ON ear_heard(ear_id, last_heard);
CREATE INDEX idx_sightings_mac_time ON sightings(mac, timestamp);
CREATE INDEX idx_sightings_timestamp ON sightings(timestamp);
CREATE INDEX idx_identities_name ON identities(name COLLATE NOCASE);
CREATE INDEX idx_devices_last_seen_sort ON devices(COALESCE(last_seen, ''));
CREATE INDEX idx_devices_first_seen ON devices(first_seen);
CREATE INDEX idx_mesh_messages_time ON mesh_messages(received_at);
CREATE INDEX idx_mesh_hits_ts ON mesh_hits(ts);
CREATE INDEX idx_mesh_telemetry_ts ON mesh_telemetry(ts);
CREATE INDEX idx_mesh_positions_ts ON mesh_positions(ts);
CREATE INDEX idx_devices_identity_id ON devices(identity_id);
CREATE INDEX idx_devices_group_id ON devices(group_id);
CREATE TRIGGER devices_randomized_insert AFTER INSERT ON devices
            BEGIN UPDATE devices SET randomized = CASE WHEN (NEW.mac GLOB '[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]' AND lower(substr(NEW.mac, 2, 1)) IN ('2', '3', '6', '7', 'a', 'b', 'e', 'f')) THEN 1 ELSE 0 END
            WHERE mac = NEW.mac; END;
CREATE TRIGGER devices_randomized_update AFTER UPDATE OF mac ON devices
            BEGIN UPDATE devices SET randomized = CASE WHEN (NEW.mac GLOB '[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]' AND lower(substr(NEW.mac, 2, 1)) IN ('2', '3', '6', '7', 'a', 'b', 'e', 'f')) THEN 1 ELSE 0 END
            WHERE mac = NEW.mac; END;
CREATE INDEX idx_devices_randomized_last_seen ON devices(randomized, COALESCE(last_seen, ''));
DELETE FROM "sqlite_sequence";
INSERT INTO "sqlite_sequence" VALUES('device_groups',41);
INSERT INTO "sqlite_sequence" VALUES('irk_keys',2);
INSERT INTO "sqlite_sequence" VALUES('ears',1);
INSERT INTO "sqlite_sequence" VALUES('identities',3);
INSERT INTO "sqlite_sequence" VALUES('sightings',341);
INSERT INTO "sqlite_sequence" VALUES('mesh_messages',27);
INSERT INTO "sqlite_sequence" VALUES('type_alerts',3);
INSERT INTO "sqlite_sequence" VALUES('rf_log',5054);
COMMIT;

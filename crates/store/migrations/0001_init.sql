-- palantarr's schema. Data kept for a user is keyed by their id
-- (`User::id`: their lowercased email, or `default` on a server with no
-- login).

-- A user's settings: one JSON document, whatever the UI keeps there. A
-- document rather than columns, so a new setting is a UI change, not a
-- migration. `written_at` says when each top-level key was last written
-- or removed (a JSON object of times), for a server following this one:
-- the newest of each key wins.
CREATE TABLE user_settings (
    owner       TEXT NOT NULL PRIMARY KEY,
    settings    TEXT NOT NULL,
    written_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- Storage of a user's own that copies of what's theirs are kept in: `link`
-- is what reaches it, sealed whole; `options` when and how, as they chose;
-- `state` how the copies went (JSON the server keeps).
CREATE TABLE user_storage (
    owner       TEXT NOT NULL,
    id          TEXT NOT NULL,
    plugin      TEXT NOT NULL,
    link        TEXT NOT NULL,
    options     TEXT NOT NULL,
    state       TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (owner, id)
);

-- Settings for the whole instance (an admin's default Home layout, say),
-- apart from users' so `user_settings` stays users only.
CREATE TABLE instance_settings (
    key         TEXT NOT NULL PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- What plugins keep: JSON documents in collections, by plugin. `owner` is a
-- user's id for data kept for that user, or '' for the plugin's own.
-- `version` counts writes, so a plugin can update without losing another
-- writer's change.
CREATE TABLE plugin_data (
    plugin      TEXT NOT NULL,
    owner       TEXT NOT NULL,
    collection  TEXT NOT NULL,
    key         TEXT NOT NULL,
    value       TEXT NOT NULL,
    version     INTEGER NOT NULL,
    updated_at  TEXT NOT NULL,
    -- When it was last read, to the day, in a collection with a bound
    -- (a manifest's `store_bounds`).
    used_at     TEXT,
    PRIMARY KEY (plugin, owner, collection, key)
);

-- The last change to each of a user's documents (`owner` not ''), in the
-- order made (`seq`, never reused): what a server following this one pulls
-- since where it got to, deletions included. Kept by triggers, so no write
-- is missed. A deletion counts as a write: its `version` is one more than
-- the document's last, and a document written again after one goes on
-- from it, so a version is never seen twice for one key.
CREATE TABLE plugin_data_changes (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    plugin      TEXT NOT NULL,
    owner       TEXT NOT NULL,
    collection  TEXT NOT NULL,
    key         TEXT NOT NULL,
    version     INTEGER NOT NULL,
    deleted     INTEGER NOT NULL,
    changed_at  TEXT NOT NULL,
    UNIQUE (plugin, owner, collection, key)
);

CREATE INDEX plugin_data_changes_by_owner ON plugin_data_changes (owner, seq);

CREATE TRIGGER plugin_data_inserted AFTER INSERT ON plugin_data WHEN NEW.owner <> '' BEGIN
    DELETE FROM plugin_data_changes
     WHERE plugin = NEW.plugin AND owner = NEW.owner AND collection = NEW.collection AND key = NEW.key;
    INSERT INTO plugin_data_changes (plugin, owner, collection, key, version, deleted, changed_at)
    VALUES (NEW.plugin, NEW.owner, NEW.collection, NEW.key, NEW.version, 0, NEW.updated_at);
END;

CREATE TRIGGER plugin_data_updated AFTER UPDATE ON plugin_data WHEN NEW.owner <> '' BEGIN
    DELETE FROM plugin_data_changes
     WHERE plugin = NEW.plugin AND owner = NEW.owner AND collection = NEW.collection AND key = NEW.key;
    INSERT INTO plugin_data_changes (plugin, owner, collection, key, version, deleted, changed_at)
    VALUES (NEW.plugin, NEW.owner, NEW.collection, NEW.key, NEW.version, 0, NEW.updated_at);
END;

CREATE TRIGGER plugin_data_deleted AFTER DELETE ON plugin_data WHEN OLD.owner <> '' BEGIN
    DELETE FROM plugin_data_changes
     WHERE plugin = OLD.plugin AND owner = OLD.owner AND collection = OLD.collection AND key = OLD.key;
    INSERT INTO plugin_data_changes (plugin, owner, collection, key, version, deleted, changed_at)
    VALUES (OLD.plugin, OLD.owner, OLD.collection, OLD.key, OLD.version + 1, 1,
            strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'));
END;

-- A server following another (`PALANTARR_FOLLOWS`), per user here: how far
-- it pulled the other's changes (their `seq`) and pushed its own (this
-- one's), and for each document the versions last in step on both sides
-- (`local_version` 0: changed here since, to push over `remote_version`).
CREATE TABLE sync_cursors (
    server  TEXT NOT NULL,
    owner   TEXT NOT NULL,
    pulled  INTEGER NOT NULL,
    pushed  INTEGER NOT NULL,
    -- The other's `seq` of the last change sent it.
    sent    INTEGER NOT NULL DEFAULT 0,
    -- The other's runs (`store_runs`) when last pulled from, as JSON.
    runs    TEXT NOT NULL DEFAULT '[]',
    -- While everything is read again, the other having gone another way: the
    -- last of its changes that were there before.
    common  INTEGER,
    PRIMARY KEY (server, owner)
);

-- Each time this store was opened: a random id, and the last change (`seq`)
-- before it. A store put back from a backup has another run from there, by
-- which one following it knows (see `history.rs`).
CREATE TABLE store_runs (
    n      INTEGER PRIMARY KEY AUTOINCREMENT,
    id     TEXT NOT NULL,
    first  INTEGER NOT NULL
);

CREATE TABLE sync_bases (
    server          TEXT NOT NULL,
    plugin          TEXT NOT NULL,
    owner           TEXT NOT NULL,
    collection      TEXT NOT NULL,
    key             TEXT NOT NULL,
    local_version   INTEGER NOT NULL,
    remote_version  INTEGER NOT NULL,
    -- The other's `seq` when they were, or a later one; not known for some.
    remote_seq      INTEGER,
    -- In step before the other went another way, and not met there since.
    unmet           INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (server, plugin, owner, collection, key)
);

-- Files plugins keep for a user, by their bytes' SHA-256: a row once all of
-- one is there. The bytes are a file beside the database (`files/`), one
-- for all who keep the same. A document names a file by its `$.file.sha256`;
-- `seen_at` is when one was last sent or named, and a file no document names
-- goes some time after.
CREATE TABLE user_files (
    plugin   TEXT NOT NULL,
    owner    TEXT NOT NULL,
    sha256   TEXT NOT NULL,
    size     INTEGER NOT NULL,
    seen_at  TEXT NOT NULL,
    PRIMARY KEY (plugin, owner, sha256)
);

CREATE INDEX user_files_by_owner ON user_files (owner);
CREATE INDEX user_files_by_digest ON user_files (sha256);

-- Those files' bytes, in a backup alone: a part a row, in order. A restored
-- database's are put beside it when it opens, and the rows go.
CREATE TABLE user_file_bytes (
    sha256  TEXT NOT NULL,
    part    INTEGER NOT NULL,
    bytes   BLOB NOT NULL,
    PRIMARY KEY (sha256, part)
);

-- A user's own tags on items, the library's `tag` field. An item is named
-- by its media type and its external ids, opaque pairs as the merged
-- library links copies (the scheme lowercased): a tag is kept against each
-- of its ids, so it's on whichever copy shares one. A tag is one, ignoring
-- case.
CREATE TABLE user_tags (
    owner       TEXT NOT NULL,
    media_type  TEXT NOT NULL,
    scheme      TEXT NOT NULL,
    value       TEXT NOT NULL,
    tag         TEXT NOT NULL COLLATE NOCASE,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (owner, media_type, scheme, value, tag)
);

-- What each user's documents and tags take (`bytes`), and what of theirs is
-- read into memory together (`listed`: about what it takes there), kept by
-- the triggers below, so that a write is held to a limit without adding them
-- all up. A document's line in plugin_data_changes counts too: it stays once
-- the document goes. Listed are the server's own places, tags, each file,
-- and each collection there's something in.
CREATE TABLE user_bytes (
    owner   TEXT NOT NULL PRIMARY KEY,
    bytes   INTEGER NOT NULL DEFAULT 0,
    listed  INTEGER NOT NULL DEFAULT 0
);
CREATE TRIGGER user_bytes_doc_added AFTER INSERT ON plugin_data WHEN NEW.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes)
    VALUES (NEW.owner, octet_length(NEW.value))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes;
END;
CREATE TRIGGER user_bytes_doc_changed AFTER UPDATE OF value ON plugin_data WHEN NEW.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes)
    VALUES (NEW.owner, octet_length(NEW.value) - octet_length(OLD.value))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes;
END;
CREATE TRIGGER user_bytes_doc_gone AFTER DELETE ON plugin_data WHEN OLD.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes)
    VALUES (OLD.owner, -octet_length(OLD.value))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes;
END;
CREATE TRIGGER user_bytes_change_added AFTER INSERT ON plugin_data_changes WHEN NEW.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes)
    VALUES (NEW.owner, 100 + octet_length(NEW.plugin) + octet_length(NEW.collection) + octet_length(NEW.key))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes;
END;
CREATE TRIGGER user_bytes_change_gone AFTER DELETE ON plugin_data_changes WHEN OLD.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes)
    VALUES (OLD.owner, -(100 + octet_length(OLD.plugin) + octet_length(OLD.collection) + octet_length(OLD.key)))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes;
END;
CREATE TRIGGER user_bytes_tag_added AFTER INSERT ON user_tags WHEN NEW.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes, listed)
    VALUES (NEW.owner, 100 + octet_length(NEW.media_type) + octet_length(NEW.scheme) + octet_length(NEW.value) + octet_length(NEW.tag), 500 + octet_length(NEW.media_type) + octet_length(NEW.scheme) + octet_length(NEW.value) + octet_length(NEW.tag))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes, listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_tag_gone AFTER DELETE ON user_tags WHEN OLD.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, bytes, listed)
    VALUES (OLD.owner, -(100 + octet_length(OLD.media_type) + octet_length(OLD.scheme) + octet_length(OLD.value) + octet_length(OLD.tag)), -(500 + octet_length(OLD.media_type) + octet_length(OLD.scheme) + octet_length(OLD.value) + octet_length(OLD.tag)))
    ON CONFLICT (owner) DO UPDATE SET bytes = bytes + excluded.bytes, listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_place_added AFTER INSERT ON plugin_data WHEN NEW.owner <> '' AND NEW.collection IN ('@places', '@passed') AND json_valid(NEW.value) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (NEW.owner, 100 + octet_length(NEW.value) + 50 * (SELECT COUNT(*) FROM json_tree(NEW.value)))
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_place_changed_from AFTER UPDATE OF value ON plugin_data WHEN OLD.owner <> '' AND OLD.collection IN ('@places', '@passed') AND json_valid(OLD.value) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (OLD.owner, -(100 + octet_length(OLD.value) + 50 * (SELECT COUNT(*) FROM json_tree(OLD.value))))
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_place_changed_to AFTER UPDATE OF value ON plugin_data WHEN NEW.owner <> '' AND NEW.collection IN ('@places', '@passed') AND json_valid(NEW.value) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (NEW.owner, 100 + octet_length(NEW.value) + 50 * (SELECT COUNT(*) FROM json_tree(NEW.value)))
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_place_gone AFTER DELETE ON plugin_data WHEN OLD.owner <> '' AND OLD.collection IN ('@places', '@passed') AND json_valid(OLD.value) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (OLD.owner, -(100 + octet_length(OLD.value) + 50 * (SELECT COUNT(*) FROM json_tree(OLD.value))))
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_collection_begun AFTER INSERT ON plugin_data WHEN NEW.owner <> '' AND NOT EXISTS (
    SELECT 1 FROM plugin_data WHERE plugin = NEW.plugin AND owner = NEW.owner AND collection = NEW.collection AND key <> NEW.key
) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (NEW.owner, 1000)
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_collection_gone AFTER DELETE ON plugin_data WHEN OLD.owner <> '' AND NOT EXISTS (
    SELECT 1 FROM plugin_data WHERE plugin = OLD.plugin AND owner = OLD.owner AND collection = OLD.collection AND key <> OLD.key
) BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (OLD.owner, -1000)
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_file_added AFTER INSERT ON user_files WHEN NEW.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (NEW.owner, 500)
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;
CREATE TRIGGER user_bytes_file_gone AFTER DELETE ON user_files WHEN OLD.owner <> '' BEGIN
    INSERT INTO user_bytes (owner, listed)
    VALUES (OLD.owner, -500)
    ON CONFLICT (owner) DO UPDATE SET listed = listed + excluded.listed;
END;

-- Groups, and the users who belong to them. A user is recorded the first
-- time they're seen. A group is named everywhere by its id, never reused;
-- its label is what it's called. `permissions` is a JSON list of names, for
-- a group an admin made; the built-in groups' are the server's.
CREATE TABLE groups (
    id           TEXT NOT NULL PRIMARY KEY,
    label        TEXT NOT NULL COLLATE NOCASE UNIQUE,
    builtin      INTEGER NOT NULL DEFAULT 0,
    permissions  TEXT NOT NULL DEFAULT '[]'
);

INSERT INTO groups (id, label, builtin) VALUES
    ('admin', 'Admin', 1),
    ('user', 'User', 1),
    ('guest', 'Guest', 1);

CREATE TABLE users (
    id          TEXT NOT NULL PRIMARY KEY,
    name        TEXT NOT NULL,
    grp         TEXT NOT NULL REFERENCES groups (id),
    -- How they got their group: 'first' (the first user seen), 'default'
    -- (everyone after), 'admin' (an admin set it, before they came or since).
    how         TEXT NOT NULL,
    first_seen  TEXT NOT NULL,
    last_seen   TEXT NOT NULL
);

-- Who an admin expects to sign in, and the group they join when they do: a
-- row goes once they have. It lets nobody in; the login does that.
CREATE TABLE expected_users (
    id          TEXT NOT NULL PRIMARY KEY,
    grp         TEXT NOT NULL REFERENCES groups (id),
    added_by    TEXT NOT NULL,
    added_at    TEXT NOT NULL
);

-- What an admin stored for a plugin's declared settings. `value` is the
-- setting's JSON, or for a secret, the sealed text (encrypted by the server;
-- the store never sees it in the clear). `version` per plugin counts changes,
-- so a plugin knows when to fetch them again.
CREATE TABLE plugin_settings (
    plugin      TEXT NOT NULL,
    id          TEXT NOT NULL,
    value       TEXT NOT NULL,
    secret      INTEGER NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (plugin, id)
);

CREATE TABLE plugin_settings_version (
    plugin   TEXT NOT NULL PRIMARY KEY,
    version  INTEGER NOT NULL
);

-- The version of what each plugin keeps, as its manifest numbers it: the
-- newest that has written, and the older one some of it is still of, until
-- the plugin has brought it forward (`problem`: why it couldn't).
CREATE TABLE plugin_data_versions (
    plugin        TEXT NOT NULL PRIMARY KEY,
    version       INTEGER NOT NULL,
    from_version  INTEGER,
    problem       TEXT,
    updated_at    TEXT NOT NULL
);

-- The user each plugin's one upstream account is, as an admin says. No row:
-- nobody's.
CREATE TABLE plugin_accounts (
    plugin      TEXT NOT NULL PRIMARY KEY,
    user        TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- Every plugin that has registered, its last manifest and the Doctor
-- checks it brought: so a plugin that stops answering, or isn't back after a
-- restart, fails its checks and is missed in merged views instead of
-- disappearing. Kept until an admin forgets the plugin.
CREATE TABLE known_plugins (
    id          TEXT NOT NULL PRIMARY KEY,
    name        TEXT NOT NULL,
    url         TEXT NOT NULL,
    -- JSON; null for a plugin bound before it first registered.
    manifest    TEXT,
    first_seen  TEXT NOT NULL,
    last_seen   TEXT NOT NULL,
    -- 1: palantarr installed it (its own pod), so it starts on.
    installed   INTEGER NOT NULL DEFAULT 0
);

-- A check's key: `plugin:<id>`, `plugin-config:<id>`, `plugin-check:<id>:<check>`.
CREATE TABLE doctor_checks (
    key     TEXT NOT NULL PRIMARY KEY,
    plugin  TEXT NOT NULL REFERENCES known_plugins (id) ON DELETE CASCADE,
    label   TEXT NOT NULL
);

-- Whether a plugin's signature checked out, and how an admin lets its
-- screens run (in the app or framed).
CREATE TABLE plugin_trust (
    plugin      TEXT NOT NULL PRIMARY KEY,
    signed      INTEGER NOT NULL DEFAULT 0,
    issuer      TEXT,
    identity    TEXT,
    -- The repository and ref its certificate says it was built from.
    source_repository TEXT,
    source_ref  TEXT,
    digest      TEXT,
    ui_mode     TEXT NOT NULL DEFAULT 'default',
    updated_at  TEXT NOT NULL
);

-- An in-process (WebAssembly) plugin installed from the app: where its
-- module came from and the module's hash. The module is a file beside the
-- database (`plugins/<id>.wasm`), outside a backup: at start, one missing
-- is fetched from its source again and held to its hash.
CREATE TABLE hosted_plugins (
    id          TEXT NOT NULL PRIMARY KEY,
    source      TEXT NOT NULL,
    sha256      TEXT NOT NULL,
    managed_by  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- A plugin the Kubernetes installer deployed from the app: the image its
-- pod runs. The pod is the cluster's, outside a backup: at start, one
-- missing is deployed again.
CREATE TABLE pod_plugins (
    id          TEXT NOT NULL PRIMARY KEY,
    image       TEXT NOT NULL,
    version     TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- An admin's say on one plugin calling another's capability, acting with a
-- permission, hearing events or running a program (`runs.<program>`: its
-- path on this machine, and the file's and its declaration's SHA-256 as
-- approved, so a changed one isn't run).
CREATE TABLE plugin_capability_grants (
    consumer         TEXT NOT NULL,
    capability       TEXT NOT NULL,
    approved         INTEGER NOT NULL,
    updated_at       TEXT NOT NULL,
    program_path     TEXT,
    program_sha256   TEXT,
    declared_sha256  TEXT,
    PRIMARY KEY (consumer, capability)
);

-- Plugins' scheduled jobs: who holds each one's run, and the runs.
CREATE TABLE scheduled_job_leases (
    plugin        TEXT NOT NULL,
    job_id        TEXT NOT NULL,
    owner         TEXT NOT NULL,
    leased_until  TEXT NOT NULL,
    last_run_at   TEXT,
    -- How often in a row its run was cut off, its plugin or the server
    -- going away; and since when it's owed another, while it is.
    cut_off       INTEGER NOT NULL DEFAULT 0,
    cut_off_at    TEXT,
    PRIMARY KEY (plugin, job_id)
);

CREATE TABLE scheduled_job_runs (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    plugin       TEXT NOT NULL,
    job_id       TEXT NOT NULL,
    started_at   TEXT NOT NULL,
    finished_at  TEXT NOT NULL,
    ok           INTEGER NOT NULL,
    message      TEXT NOT NULL,
    duration_ms  INTEGER NOT NULL,
    -- What the message counts, a line each, as a JSON list: only its job's
    -- last run's.
    details      TEXT NOT NULL DEFAULT '[]'
);

CREATE INDEX scheduled_job_runs_by_job ON scheduled_job_runs (plugin, job_id, id DESC);

CREATE TABLE IF NOT EXISTS sources(server_id TEXT PRIMARY KEY, identity TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS gateway_sessions(
    source TEXT NOT NULL REFERENCES sources(server_id),
    session TEXT NOT NULL, heartbeat TEXT NOT NULL,
    PRIMARY KEY(source,session)
);
CREATE TABLE IF NOT EXISTS tools(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    definition TEXT NOT NULL, revision INTEGER NOT NULL, status TEXT NOT NULL,
    observed_at TEXT NOT NULL, present INTEGER NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS history(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    definition TEXT NOT NULL, revision INTEGER NOT NULL, status TEXT NOT NULL,
    observed_at TEXT NOT NULL, PRIMARY KEY(server_id, tool_name, revision)
);
CREATE TABLE IF NOT EXISTS baselines(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, definition TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS quarantines(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name, sha256)
);
CREATE TABLE IF NOT EXISTS tool_blocks(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS shared_tool_blocks(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS sentinel_stops(server_id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS sentinel_calls(
    id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL, session TEXT NOT NULL,
    tool TEXT NOT NULL, sha256 TEXT, revision INTEGER, started_at TEXT NOT NULL,
    ended_at TEXT, state TEXT NOT NULL, reason TEXT
);
CREATE INDEX IF NOT EXISTS sentinel_calls_tool ON sentinel_calls(source,tool,id);
CREATE INDEX IF NOT EXISTS sentinel_calls_time ON sentinel_calls(started_at);
CREATE VIEW IF NOT EXISTS gateway_routes AS
    SELECT server_id AS route, substr(server_id, 9 + instr(substr(server_id, 9), ':')) AS server_id
    FROM sources
    WHERE substr(server_id, 1, 8) = 'gateway:' AND instr(substr(server_id, 9), ':') > 0;
CREATE VIEW IF NOT EXISTS blocked_tool_routes AS
    SELECT server_id, tool_name FROM tool_blocks
    UNION ALL
    SELECT r.route, b.tool_name FROM gateway_routes r
        JOIN shared_tool_blocks b ON b.server_id = r.server_id;
CREATE TABLE IF NOT EXISTS model_decisions(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    evidence TEXT NOT NULL, PRIMARY KEY(server_id, tool_name, sha256)
);
CREATE TABLE IF NOT EXISTS decision_model(
    id INTEGER PRIMARY KEY CHECK(id=1), artifact TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS model_overrides(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    decision TEXT NOT NULL, PRIMARY KEY(server_id, tool_name, sha256)
);
CREATE TABLE IF NOT EXISTS adaptive_policy(
    id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL,
    feedback INTEGER NOT NULL, model TEXT
);
CREATE TABLE IF NOT EXISTS adaptive_block_policy(
    id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS adaptive_block_decisions(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    source TEXT NOT NULL, evidence TEXT NOT NULL, released INTEGER NOT NULL,
    PRIMARY KEY(server_id,tool_name,sha256)
);
CREATE TABLE IF NOT EXISTS adaptive_feedback(
    id INTEGER PRIMARY KEY, server_group TEXT NOT NULL, tool_name TEXT NOT NULL,
    sha256 TEXT NOT NULL, features TEXT NOT NULL, label INTEGER NOT NULL CHECK(label IN (0,1)),
    UNIQUE(server_group,tool_name,sha256)
);
CREATE TABLE IF NOT EXISTS events(
    id INTEGER PRIMARY KEY, kind TEXT NOT NULL, source TEXT NOT NULL,
    tool TEXT, timestamp TEXT NOT NULL, detail TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_kind_id ON events(kind, id);
CREATE INDEX IF NOT EXISTS events_source_kind_id ON events(source, kind, id);
CREATE INDEX IF NOT EXISTS events_tool_id ON events(source, tool, id);
CREATE TABLE IF NOT EXISTS alerts(id INTEGER PRIMARY KEY CHECK (id=1), cursor INTEGER NOT NULL);
INSERT OR IGNORE INTO alerts VALUES (1, 0);
CREATE TABLE IF NOT EXISTS helper_inventory(
    scope TEXT PRIMARY KEY, entries TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS helper_changes(
    id INTEGER PRIMARY KEY, observed_at TEXT NOT NULL, change TEXT NOT NULL,
    helper TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS monitoring_settings(
    id INTEGER PRIMARY KEY CHECK(id=1), settings TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS approval_policy(
    id INTEGER PRIMARY KEY CHECK(id=1), mode TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS standalone_servers(
    name TEXT PRIMARY KEY, profile TEXT NOT NULL, state TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS disconnected_harnesses(client TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS auto_approvals(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL, mode TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS argument_rules(
    id INTEGER PRIMARY KEY AUTOINCREMENT, server_id TEXT NOT NULL, tool_name TEXT NOT NULL,
    arg TEXT NOT NULL, kind TEXT NOT NULL, config TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS event_chain(id INTEGER PRIMARY KEY, hash TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS output_policy(id INTEGER PRIMARY KEY CHECK(id=1), mode TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pending_asks(
    id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL, session TEXT NOT NULL,
    tool TEXT NOT NULL, sha256 TEXT NOT NULL, preview TEXT, reason TEXT NOT NULL,
    created_at TEXT NOT NULL, expires_at TEXT NOT NULL, state TEXT NOT NULL,
    scope TEXT, decided_at TEXT
);
CREATE TABLE IF NOT EXISTS ask_allowed(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    PRIMARY KEY(server_id, tool_name, sha256)
);
CREATE TABLE IF NOT EXISTS ask_settings(
    id INTEGER PRIMARY KEY CHECK(id=1), mode TEXT NOT NULL, timeout_seconds INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS user_baselines(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL, definition TEXT NOT NULL,
    approved_at TEXT NOT NULL, since_id INTEGER NOT NULL,
    PRIMARY KEY(server_id, tool_name)
);
CREATE TABLE IF NOT EXISTS change_classes(
    id INTEGER PRIMARY KEY AUTOINCREMENT, server_id TEXT NOT NULL, tool_name TEXT NOT NULL,
    revision INTEGER NOT NULL, sha256 TEXT NOT NULL, class TEXT NOT NULL, reason TEXT NOT NULL,
    observed_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS change_classes_tool ON change_classes(server_id, tool_name, id);

-- These are indexes into immutable audit events, not a second audit log.
CREATE TABLE IF NOT EXISTS sentinel_event_refs(
    call_id INTEGER PRIMARY KEY,
    decision_event_id INTEGER NOT NULL,
    finish_event_id INTEGER
);
CREATE TABLE IF NOT EXISTS tool_review_refs(
    server_id TEXT NOT NULL, tool_name TEXT NOT NULL, sha256 TEXT NOT NULL,
    revision INTEGER NOT NULL, approval_event_id INTEGER,
    baseline_event_id INTEGER, change_event_id INTEGER,
    PRIMARY KEY(server_id,tool_name)
);
CREATE TRIGGER IF NOT EXISTS sentinel_call_refs_deleted_v1 AFTER DELETE ON sentinel_calls
BEGIN DELETE FROM sentinel_event_refs WHERE call_id=OLD.id; END;
CREATE TRIGGER IF NOT EXISTS source_review_refs_changed_v1 AFTER UPDATE OF identity ON sources
WHEN OLD.identity<>NEW.identity
BEGIN DELETE FROM tool_review_refs WHERE server_id=OLD.server_id; END;
CREATE TRIGGER IF NOT EXISTS source_review_refs_deleted_v1 AFTER DELETE ON sources
BEGIN DELETE FROM tool_review_refs WHERE server_id=OLD.server_id; END;
CREATE TRIGGER IF NOT EXISTS tool_review_refs_changed_v1 AFTER UPDATE OF sha256,revision,status ON tools
WHEN OLD.sha256<>NEW.sha256 OR OLD.revision<>NEW.revision OR OLD.status<>NEW.status
BEGIN DELETE FROM tool_review_refs WHERE server_id=OLD.server_id AND tool_name=OLD.tool_name; END;
CREATE TRIGGER IF NOT EXISTS tool_review_refs_deleted_v1 AFTER DELETE ON tools
BEGIN DELETE FROM tool_review_refs WHERE server_id=OLD.server_id AND tool_name=OLD.tool_name; END;

CREATE INDEX IF NOT EXISTS history_definition_digest ON history(server_id,tool_name,sha256,revision);

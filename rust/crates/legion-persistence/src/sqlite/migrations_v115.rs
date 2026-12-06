use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(PRODUCT_TARGET_SQL)
}

const PRODUCT_TARGET_SQL: &str = "
CREATE TABLE IF NOT EXISTS product_intent_baselines (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    parent_baseline_id TEXT,
    schema_version INTEGER NOT NULL,
    target_json TEXT NOT NULL,
    digest TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id),
    FOREIGN KEY (project_id, parent_baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id)
);

CREATE TABLE IF NOT EXISTS product_target_state (
    project_id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    accepted_baseline_id TEXT,
    draft_baseline_id TEXT,
    FOREIGN KEY (project_id, accepted_baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id),
    FOREIGN KEY (project_id, draft_baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id)
);

CREATE TABLE IF NOT EXISTS product_member_versions (
    project_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    member_id TEXT NOT NULL,
    digest TEXT NOT NULL,
    content_json TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, kind, member_id, digest)
);

CREATE TABLE IF NOT EXISTS product_baseline_members (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    member_id TEXT NOT NULL,
    digest TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id, kind, member_id),
    FOREIGN KEY (project_id, baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id),
    FOREIGN KEY (project_id, kind, member_id, digest)
        REFERENCES product_member_versions (project_id, kind, member_id, digest)
);

CREATE TABLE IF NOT EXISTS product_baseline_capability_references (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    member_kind TEXT NOT NULL CHECK (member_kind IN ('journey', 'milestone', 'requirement')),
    member_id TEXT NOT NULL,
    capability_kind TEXT NOT NULL DEFAULT 'capability' CHECK (capability_kind = 'capability'),
    capability_id TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id, member_kind, member_id, capability_id),
    FOREIGN KEY (project_id, baseline_id, member_kind, member_id)
        REFERENCES product_baseline_members (project_id, baseline_id, kind, member_id),
    FOREIGN KEY (project_id, baseline_id, capability_kind, capability_id)
        REFERENCES product_baseline_members (project_id, baseline_id, kind, member_id)
);

CREATE TABLE IF NOT EXISTS product_baseline_acceptances (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    digest TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    accepted_at TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id),
    FOREIGN KEY (project_id, baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id)
);

CREATE TABLE IF NOT EXISTS product_baseline_submissions (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    submitted_at TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id),
    FOREIGN KEY (project_id, baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id)
);

CREATE TABLE IF NOT EXISTS product_card_capabilities (
    project_id TEXT NOT NULL,
    card_id TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'capability' CHECK (kind = 'capability'),
    capability_id TEXT NOT NULL,
    capability_digest TEXT NOT NULL,
    PRIMARY KEY (project_id, card_id, capability_id),
    FOREIGN KEY (card_id)
        REFERENCES workflow_board_cards (card_id) ON DELETE CASCADE,
    FOREIGN KEY (project_id, kind, capability_id, capability_digest)
        REFERENCES product_member_versions (project_id, kind, member_id, digest)
);

CREATE INDEX IF NOT EXISTS idx_product_card_capabilities_by_member
ON product_card_capabilities (project_id, capability_id, capability_digest, card_id);

CREATE TABLE IF NOT EXISTS product_command_receipts (
    project_id TEXT NOT NULL,
    command_id TEXT NOT NULL,
    request_digest TEXT NOT NULL,
    response_json TEXT NOT NULL,
    PRIMARY KEY (project_id, command_id)
);

CREATE TABLE IF NOT EXISTS product_intent_origins (
    project_id TEXT NOT NULL,
    baseline_id TEXT NOT NULL,
    record_kind TEXT NOT NULL CHECK (record_kind IN ('creation', 'submission', 'acceptance')),
    source_project_id TEXT NOT NULL,
    PRIMARY KEY (project_id, baseline_id, record_kind),
    FOREIGN KEY (project_id, baseline_id)
        REFERENCES product_intent_baselines (project_id, baseline_id)
);

UPDATE workflow_board_decisions AS d
SET status = 'unresolved', recommendation = COALESCE(d.answer, d.recommendation),
    answer = NULL
WHERE d.status = 'resolved'
  AND d.last_action = 'recommend'
  AND NOT EXISTS (
      SELECT 1 FROM effect_sql_migrations WHERE migration_id = 115
  )
  AND EXISTS (
      SELECT 1 FROM workflow_board_cards c WHERE c.card_id = d.card_id
        AND c.stage = 'spec' AND c.status IN ('active', 'blocked', 'paused')
        AND c.archived_at IS NULL
  )
  AND NOT EXISTS (
      SELECT 1 FROM workflow_board_approvals a WHERE a.card_id = d.card_id
        AND a.gate = 'spec' AND a.status = 'valid'
  );

INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
VALUES (115, 'ProductTarget');
        ";

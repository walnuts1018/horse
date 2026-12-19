ALTER TABLE source_observations
    ADD COLUMN external_source text,
    ADD COLUMN external_line_id text,
    ADD COLUMN registered_by uuid,
    ADD CONSTRAINT source_observations_registration_member_fk
        FOREIGN KEY (household_id, registered_by) REFERENCES household_members (household_id, member_id),
    ADD CONSTRAINT source_observations_external_identity_check CHECK (
        (external_source IS NULL AND external_line_id IS NULL AND registered_by IS NULL)
        OR (
            external_source IS NOT NULL AND length(external_source) BETWEEN 1 AND 120
            AND external_line_id IS NOT NULL AND length(external_line_id) BETWEEN 1 AND 200
            AND registered_by IS NOT NULL
        )
    ),
    ADD CONSTRAINT source_observations_external_identity_key
        UNIQUE (household_id, source_kind, external_source, external_line_id);

CREATE TABLE source_observation_actions (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    document_id uuid NOT NULL,
    observation_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    action text NOT NULL CHECK (action IN ('link', 'unlink', 'ignore')),
    purchase_id uuid,
    reason text CHECK (length(reason) BETWEEN 1 AND 1000),
    agent_name text CHECK (length(agent_name) BETWEEN 1 AND 120),
    previous_links jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(previous_links) = 'array'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (household_id, document_id, observation_id)
        REFERENCES source_observations (household_id, source_document_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, actor_id) REFERENCES household_members (household_id, member_id),
    CHECK (
        (action = 'ignore' AND reason IS NOT NULL AND purchase_id IS NULL)
        OR (action IN ('link', 'unlink') AND reason IS NULL AND purchase_id IS NOT NULL)
    )
);

CREATE INDEX source_observation_actions_current_idx
    ON source_observation_actions (household_id, observation_id, created_at DESC, id DESC);

CREATE INDEX source_observations_page_idx ON source_observations (household_id, id DESC);

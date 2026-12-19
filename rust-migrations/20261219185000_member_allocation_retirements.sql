CREATE TABLE household_member_allocation_retirements (
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    effective_from date NOT NULL,
    retired_through_version bigint NOT NULL CHECK (retired_through_version > 0),
    version bigint NOT NULL CHECK (version > retired_through_version),
    actor_id uuid NOT NULL,
    replacement_effective_from date CHECK (replacement_effective_from <> effective_from),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, effective_from, retired_through_version),
    UNIQUE (household_id, version)
);

CREATE VIEW household_member_allocation_default_history AS
SELECT d.household_id, d.effective_from, d.version, d.member_id, d.weight,
       EXISTS (
           SELECT 1
           FROM household_member_allocation_retirements r
           WHERE r.household_id = d.household_id
             AND r.effective_from = d.effective_from
             AND r.retired_through_version >= d.version
       ) AS retired
FROM household_member_allocation_defaults d;

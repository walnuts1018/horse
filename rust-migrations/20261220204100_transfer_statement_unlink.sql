ALTER TABLE source_observation_actions
    ADD COLUMN transfer_id uuid,
    ADD FOREIGN KEY (household_id, transfer_id) REFERENCES transfers (household_id, id) ON DELETE CASCADE,
    DROP CONSTRAINT source_observation_actions_check,
    ADD CONSTRAINT source_observation_actions_target_check CHECK (
        (action = 'ignore' AND reason IS NOT NULL AND purchase_id IS NULL AND transfer_id IS NULL)
        OR (action = 'link' AND reason IS NULL AND purchase_id IS NOT NULL AND transfer_id IS NULL)
        OR (action = 'unlink' AND reason IS NULL AND (purchase_id IS NULL) <> (transfer_id IS NULL))
    );

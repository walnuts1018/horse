ALTER TABLE source_observation_actions
    DROP CONSTRAINT source_observation_actions_action_check,
    DROP CONSTRAINT source_observation_actions_target_check,
    ADD CONSTRAINT source_observation_actions_action_check CHECK (action IN ('link', 'unlink', 'ignore', 'restore')),
    ADD CONSTRAINT source_observation_actions_target_check CHECK (
        (action = 'ignore' AND reason IS NOT NULL AND purchase_id IS NULL AND transfer_id IS NULL)
        OR (action = 'restore' AND reason IS NULL AND purchase_id IS NULL AND transfer_id IS NULL)
        OR (action = 'link' AND reason IS NULL AND purchase_id IS NOT NULL AND transfer_id IS NULL)
        OR (action = 'unlink' AND reason IS NULL AND (purchase_id IS NULL) <> (transfer_id IS NULL))
    );

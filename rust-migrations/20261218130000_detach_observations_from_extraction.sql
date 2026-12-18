ALTER TABLE source_observations
    ALTER COLUMN extraction_job_id DROP NOT NULL,
    DROP CONSTRAINT source_observations_household_id_source_document_id_extrac_fkey,
    ADD CONSTRAINT source_observations_extraction_job_fkey
        FOREIGN KEY (household_id, source_document_id, extraction_job_id)
        REFERENCES extraction_jobs(household_id, source_document_id, id)
        ON DELETE SET NULL (extraction_job_id);

DROP TABLE extraction_job_attempts;
DROP TABLE gemini_quota_cooldowns, gemini_quota_reservations, gemini_quota_reservation_locks;
DROP TABLE mailbox_cursors, household_mail_forwardings;

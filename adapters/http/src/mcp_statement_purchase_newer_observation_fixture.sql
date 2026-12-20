INSERT INTO source_observations (id,household_id,source_document_id,source_hash,source_kind,transaction_kind,
    source_reference,merchant,occurred_at,amount_yen,raw_observation,created_at)
SELECT '00000000-0000-0000-0000-000000000077',household_id,source_document_id,source_hash,source_kind,transaction_kind,
    source_reference,merchant,occurred_at,amount_yen,jsonb_set(raw_observation,'{region,x}','2'),created_at + interval '1 second'
FROM source_observations WHERE id='00000000-0000-0000-0000-000000000075';

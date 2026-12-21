SELECT EXISTS (
    SELECT 1
    FROM shared_purchase_drafts AS draft
    CROSS JOIN LATERAL jsonb_path_query(draft.payload, '$.**.categoryId') AS ref(value)
    WHERE draft.household_id = $1
        AND translate(lower(regexp_replace(ref.value #>> '{}', '^urn:uuid:', '', 'i')), '-{}', '') = $2
) OR EXISTS (
    SELECT 1
    FROM mcp_purchase_correction_proposals AS proposal
    JOIN purchases AS purchase
        ON purchase.household_id = proposal.household_id AND purchase.id = proposal.purchase_id
    CROSS JOIN LATERAL (
            SELECT jsonb_path_query(proposal.proposed, '$.**.categoryId')
            UNION ALL
            SELECT jsonb_path_query(proposal.proposed, '$.**.category_id')
        ) AS ref(value)
    WHERE proposal.household_id = $1
        AND proposal.withdrawn_at IS NULL
        AND proposal.superseded_by IS NULL
        AND proposal.approval IS NULL
        AND purchase.status = 'POSTED'
        AND purchase.review_status = 'confirmed'
        AND proposal.base_revision = purchase.revision
        AND (
            ref.value #>> '{}' = $3
            OR translate(lower(regexp_replace(ref.value #>> '{}', '^urn:uuid:', '', 'i')), '-{}', '') = $2
        )
) AS in_use

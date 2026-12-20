ALTER TABLE mcp_purchase_review_previews
    DROP CONSTRAINT mcp_purchase_review_previews_action_check,
    ADD CONSTRAINT mcp_purchase_review_previews_action_check
        CHECK (action IN ('confirm', 'reject', 'delete', 'reopen'));

ALTER TABLE mcp_purchase_review_actions
    DROP CONSTRAINT mcp_purchase_review_actions_action_check,
    ADD CONSTRAINT mcp_purchase_review_actions_action_check
        CHECK (action IN ('confirm', 'reject', 'delete', 'reopen'));

CREATE FUNCTION purchase_review_can_reopen(
    target_household uuid,
    target_purchase uuid,
    target_revision bigint,
    viewer_id uuid,
    review_state text
)
RETURNS boolean
LANGUAGE sql
STABLE PARALLEL SAFE
RETURN review_state IN ('confirmed', 'rejected', 'deleted') AND COALESCE(
    (
        SELECT e.payload->'canReopen' = 'true'::jsonb
            AND e.payload->'after'->>'reviewStatus' = review_state
        FROM public.household_events e
        WHERE e.household_id = target_household AND e.entity_kind = 'purchase'
          AND e.entity_id = target_purchase AND e.revision = target_revision
          AND (review_state = 'deleted' OR e.actor_id = viewer_id)
        ORDER BY e.cursor DESC
        LIMIT 1
    ),
    false
);

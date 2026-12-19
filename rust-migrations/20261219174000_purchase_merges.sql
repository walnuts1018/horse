-- 品目のIDを維持したまま会計を移すため、統合トランザクション内だけ参照先の検証を遅延できるようにする。
DO $$
DECLARE
    relation regclass;
    old_name name;
    new_name text;
BEGIN
    FOR relation, new_name IN
        SELECT * FROM (VALUES
            ('purchase_item_member_allocations'::regclass, 'purchase_merge_item_shares_fk'),
            ('purchase_item_tags'::regclass, 'purchase_merge_item_tags_fk'),
            ('product_corrections'::regclass, 'purchase_merge_item_products_fk'),
            ('evidence_links'::regclass, 'purchase_merge_item_evidence_fk')
        ) AS dependencies(relation, new_name)
    LOOP
        SELECT conname INTO STRICT old_name FROM pg_constraint
        WHERE conrelid = relation AND confrelid = 'purchase_items'::regclass AND contype = 'f';
        IF old_name <> new_name THEN
            EXECUTE format('ALTER TABLE %s RENAME CONSTRAINT %I TO %I', relation, old_name, new_name);
        END IF;
        EXECUTE format('ALTER TABLE %s ALTER CONSTRAINT %I DEFERRABLE INITIALLY IMMEDIATE', relation, new_name);
    END LOOP;
END $$;

CREATE TABLE purchase_merges (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    destination_id uuid NOT NULL,
    merged_by uuid NOT NULL,
    idempotency_key text NOT NULL CHECK (char_length(idempotency_key) BETWEEN 1 AND 200),
    preview jsonb NOT NULL CHECK (jsonb_typeof(preview) = 'object'),
    merged_at timestamptz NOT NULL,
    destination_revision bigint NOT NULL CHECK (destination_revision >= 2),
    UNIQUE (household_id, id),
    UNIQUE (household_id, merged_by, idempotency_key),
    FOREIGN KEY (household_id, destination_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, merged_by) REFERENCES household_members(household_id, member_id)
);

CREATE INDEX purchase_merges_destination_idx ON purchase_merges (household_id, destination_id);

CREATE TABLE purchase_merge_sources (
    household_id uuid NOT NULL,
    source_id uuid NOT NULL,
    merge_id uuid NOT NULL,
    original_purchase jsonb NOT NULL CHECK (jsonb_typeof(original_purchase) = 'object'),
    item_ids uuid[] NOT NULL CHECK (cardinality(item_ids) > 0),
    evidence_ids uuid[] NOT NULL,
    PRIMARY KEY (household_id, source_id),
    FOREIGN KEY (household_id, source_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, merge_id) REFERENCES purchase_merges(household_id, id) ON DELETE CASCADE
);

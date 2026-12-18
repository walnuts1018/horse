-- 既存レコードの確認者と確認日時は保存されていない。レビュー状態を移行しても、未記録の確認者や日時は補わない。
ALTER TABLE purchases
    ADD COLUMN review_status text NOT NULL DEFAULT 'confirmed'
        CHECK (review_status IN ('pending', 'confirmed', 'rejected')),
    ADD COLUMN created_by_kind text NOT NULL DEFAULT 'human'
        CHECK (created_by_kind IN ('human', 'agent', 'import')),
    ADD COLUMN confirmed_by_member_id uuid,
    ADD COLUMN confirmed_at timestamptz,
    ADD CONSTRAINT purchases_review_confirmation_check CHECK (
        (confirmed_by_member_id IS NULL AND confirmed_at IS NULL)
        OR (
            review_status = 'confirmed'
            AND confirmed_by_member_id IS NOT NULL
            AND confirmed_at IS NOT NULL
        )
    ),
    ADD CONSTRAINT purchases_review_confirmer_fk
        FOREIGN KEY (household_id, confirmed_by_member_id)
        REFERENCES household_members(household_id, member_id);

ALTER TABLE purchase_items
    ADD COLUMN review_status text NOT NULL DEFAULT 'confirmed'
        CHECK (review_status IN ('pending', 'confirmed', 'rejected')),
    ADD COLUMN created_by_kind text NOT NULL DEFAULT 'human'
        CHECK (created_by_kind IN ('human', 'agent', 'import')),
    ADD COLUMN confirmed_by_member_id uuid,
    ADD COLUMN confirmed_at timestamptz,
    ADD CONSTRAINT purchase_items_review_confirmation_check CHECK (
        (confirmed_by_member_id IS NULL AND confirmed_at IS NULL)
        OR (
            review_status = 'confirmed'
            AND confirmed_by_member_id IS NOT NULL
            AND confirmed_at IS NOT NULL
        )
    ),
    ADD CONSTRAINT purchase_items_review_confirmer_fk
        FOREIGN KEY (household_id, confirmed_by_member_id)
        REFERENCES household_members(household_id, member_id);

ALTER TABLE transfers
    ADD COLUMN settlement_treatment text NOT NULL DEFAULT 'normal'
        CHECK (settlement_treatment IN ('normal', 'waived', 'excluded')),
    ADD COLUMN review_status text NOT NULL DEFAULT 'confirmed'
        CHECK (review_status IN ('pending', 'confirmed', 'rejected')),
    ADD COLUMN created_by_kind text NOT NULL DEFAULT 'human'
        CHECK (created_by_kind IN ('human', 'agent', 'import')),
    ADD COLUMN confirmed_by_member_id uuid,
    ADD COLUMN confirmed_at timestamptz,
    ADD CONSTRAINT transfers_review_confirmation_check CHECK (
        (confirmed_by_member_id IS NULL AND confirmed_at IS NULL)
        OR (
            review_status = 'confirmed'
            AND confirmed_by_member_id IS NOT NULL
            AND confirmed_at IS NOT NULL
        )
    ),
    ADD CONSTRAINT transfers_review_confirmer_fk
        FOREIGN KEY (household_id, confirmed_by_member_id)
        REFERENCES household_members(household_id, member_id);

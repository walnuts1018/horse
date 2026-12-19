ALTER TABLE purchase_items
    DROP CONSTRAINT purchase_items_amount_yen_check,
    ADD CONSTRAINT purchase_items_amount_yen_check
        CHECK (amount_yen BETWEEN -1000000000000 AND 1000000000000);

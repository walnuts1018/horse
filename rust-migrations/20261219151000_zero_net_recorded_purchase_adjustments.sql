ALTER TABLE recorded_purchase_adjustments
    DROP CONSTRAINT recorded_purchase_adjustments_amount_delta_yen_check,
    ADD CONSTRAINT recorded_purchase_adjustments_amount_delta_yen_check
        CHECK (amount_delta_yen BETWEEN -1000000000000 AND 1000000000000);

ALTER TABLE recorded_purchase_adjustment_member_deltas
    DROP CONSTRAINT recorded_purchase_adjustment_member_delt_amount_delta_yen_check,
    ADD CONSTRAINT recorded_purchase_adjustment_member_delta_nonzero
        CHECK (amount_delta_yen <> 0);

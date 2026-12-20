// @generated automatically by Diesel CLI.

pub mod public {
    diesel::table! {
        account_incomes (id) {
            id -> Uuid,
            household_id -> Uuid,
            journal_id -> Uuid,
            account_id -> Uuid,
            occurred_at -> Timestamptz,
            amount_yen -> Int8,
            description -> Text,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        account_movements (id) {
            id -> Uuid,
            household_id -> Uuid,
            journal_id -> Uuid,
            kind -> Text,
            occurred_at -> Timestamptz,
            from_account_id -> Uuid,
            to_account_id -> Uuid,
            amount_yen -> Int8,
            description -> Text,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        accounting_periods (household_id, period_start) {
            household_id -> Uuid,
            period_start -> Date,
            status -> Text,
            revision -> Int8,
            closed_by -> Nullable<Uuid>,
            closed_at -> Nullable<Timestamptz>,
        }
    }

    diesel::table! {
        accounts (id) {
            id -> Uuid,
            household_id -> Uuid,
            pool_id -> Nullable<Uuid>,
            name -> Text,
            kind -> Text,
            created_at -> Timestamptz,
            card_last4 -> Nullable<Text>,
        }
    }

    diesel::table! {
        allocation_defaults (household_id, version, pool_id) {
            household_id -> Uuid,
            version -> Int8,
            pool_id -> Uuid,
            weight -> Int8,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        allocation_rule_weights (rule_id, pool_id) {
            household_id -> Uuid,
            rule_id -> Uuid,
            pool_id -> Uuid,
            weight -> Int8,
        }
    }

    diesel::table! {
        allocation_rules (id) {
            id -> Uuid,
            household_id -> Uuid,
            category_id -> Nullable<Uuid>,
            merchant_key -> Nullable<Text>,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
            product_concept_id -> Nullable<Uuid>,
            product_variant_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        budgets (id) {
            id -> Uuid,
            household_id -> Uuid,
            category_id -> Nullable<Uuid>,
            name -> Text,
            amount_yen -> Int8,
            starts_on -> Date,
            ends_on -> Nullable<Date>,
            archived -> Bool,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        budget_versions (budget_id, effective_from, revision) {
            budget_id -> Uuid,
            household_id -> Uuid,
            revision -> Int8,
            effective_from -> Date,
            category_id -> Nullable<Uuid>,
            name -> Text,
            amount_yen -> Int8,
            starts_on -> Date,
            ends_on -> Nullable<Date>,
            archived -> Bool,
        }
    }

    diesel::table! {
        categories (id) {
            id -> Uuid,
            household_id -> Uuid,
            parent_id -> Nullable<Uuid>,
            name -> Text,
            archived -> Bool,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        correction_member_burdens (correction_id, pool_id, member_id) {
            household_id -> Uuid,
            correction_id -> Uuid,
            item_id -> Nullable<Uuid>,
            pool_id -> Uuid,
            member_id -> Uuid,
            amount_delta_yen -> Int8,
            funding_rule_version -> Int4,
            funding_weight -> Int8,
        }
    }

    diesel::table! {
        evidence_links (id) {
            id -> Uuid,
            household_id -> Uuid,
            source_document_id -> Uuid,
            observation_id -> Nullable<Uuid>,
            source_reference -> Text,
            entity_kind -> Text,
            entity_id -> Uuid,
            item_id -> Nullable<Uuid>,
            evidence_region -> Nullable<Jsonb>,
            observation -> Jsonb,
            created_by -> Uuid,
            created_at -> Timestamptz,
            purchase_id -> Nullable<Uuid>,
            correction_id -> Nullable<Uuid>,
            transfer_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        funding_obligations (id) {
            id -> Uuid,
            household_id -> Uuid,
            schedule_id -> Nullable<Uuid>,
            member_id -> Uuid,
            pool_id -> Uuid,
            period_start -> Date,
            amount_yen -> Int8,
            paid_yen -> Int8,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        funding_schedules (id) {
            id -> Uuid,
            household_id -> Uuid,
            member_id -> Uuid,
            pool_id -> Uuid,
            amount_yen -> Int8,
            cadence -> Text,
            starts_on -> Date,
            ends_on -> Nullable<Date>,
            active -> Bool,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        household_event_stream_cursors (household_id) {
            household_id -> Uuid,
            cursor -> Int8,
        }
    }

    diesel::table! {
        household_events (cursor) {
            cursor -> Int8,
            household_id -> Uuid,
            event_type -> Text,
            entity_kind -> Text,
            entity_id -> Uuid,
            revision -> Int8,
            changed_fields -> Array<Nullable<Text>>,
            payload -> Jsonb,
            actor_id -> Uuid,
            created_at -> Timestamptz,
            stream_cursor -> Int8,
        }
    }

    diesel::table! {
        household_invitations (id) {
            id -> Uuid,
            household_id -> Uuid,
            token_hash -> Bytea,
            role -> Text,
            expires_at -> Timestamptz,
            created_by -> Uuid,
            created_at -> Timestamptz,
            revoked_at -> Nullable<Timestamptz>,
            accepted_by -> Nullable<Uuid>,
            accepted_at -> Nullable<Timestamptz>,
        }
    }

    diesel::table! {
        household_member_allocation_defaults (household_id, effective_from, version, member_id) {
            household_id -> Uuid,
            effective_from -> Date,
            version -> Int8,
            member_id -> Uuid,
            weight -> Int4,
        }
    }

    diesel::table! {
        household_members (household_id, member_id) {
            household_id -> Uuid,
            member_id -> Uuid,
            role -> Text,
            joined_at -> Timestamptz,
            left_at -> Nullable<Timestamptz>,
            display_name_override -> Nullable<Text>,
        }
    }

    diesel::table! {
        households (id) {
            id -> Uuid,
            name -> Text,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
            revision -> Int8,
            default_allocation_version -> Int8,
        }
    }

    diesel::table! {
        idempotency_records (household_id, operation, key) {
            household_id -> Uuid,
            operation -> Text,
            key -> Text,
            request_fingerprint -> Bytea,
            resource_kind -> Text,
            resource_id -> Uuid,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        journal_entries (journal_id, line_no) {
            household_id -> Uuid,
            journal_id -> Uuid,
            line_no -> Int4,
            account_id -> Nullable<Uuid>,
            pool_id -> Nullable<Uuid>,
            member_id -> Nullable<Uuid>,
            debit_yen -> Int8,
            credit_yen -> Int8,
            memo -> Text,
        }
    }

    diesel::table! {
        journals (id) {
            id -> Uuid,
            household_id -> Uuid,
            source_kind -> Text,
            source_id -> Uuid,
            occurred_at -> Timestamptz,
            created_by -> Uuid,
            created_at -> Timestamptz,
            idempotency_key -> Text,
        }
    }

    diesel::table! {
        ledger_entries (id) {
            id -> Uuid,
            household_id -> Uuid,
            journal_id -> Uuid,
            source_kind -> Text,
            source_id -> Uuid,
            occurred_at -> Timestamptz,
            description -> Text,
            amount_yen -> Int8,
            created_at -> Timestamptz,
            from_member_id -> Nullable<Uuid>,
            pool_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        mcp_oauth_grants (id) {
            id -> Uuid,
            household_id -> Uuid,
            issuer -> Text,
            subject -> Text,
            client_id -> Text,
            owner_member_id -> Uuid,
            can_read -> Bool,
            can_write_pending -> Bool,
            can_write_document -> Bool,
            granted_at -> Timestamptz,
            revoked_at -> Nullable<Timestamptz>,
        }
    }

    diesel::table! {
        mcp_oauth_observed_clients (issuer, subject, client_id) {
            issuer -> Text,
            subject -> Text,
            client_id -> Text,
            last_seen_at -> Timestamptz,
        }
    }

    diesel::table! {
        mcp_oauth_subject_links (issuer, subject) {
            issuer -> Text,
            subject -> Text,
            member_id -> Uuid,
        }
    }

    diesel::table! {
        members (id) {
            id -> Uuid,
            oidc_subject -> Text,
            display_name -> Text,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        oidc_sessions (token_hash) {
            token_hash -> Bytea,
            member_id -> Uuid,
            expiry -> Timestamptz,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        oidc_states (state_hash) {
            state_hash -> Bytea,
            nonce -> Text,
            verifier -> Text,
            redirect_to -> Text,
            expires_at -> Timestamptz,
        }
    }

    diesel::table! {
        payment_identifiers (id) {
            id -> Uuid,
            household_id -> Uuid,
            label -> Text,
            kind -> Text,
            member_id -> Nullable<Uuid>,
            used_by_member_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        pool_funding_rules (household_id, pool_id, version) {
            household_id -> Uuid,
            pool_id -> Uuid,
            version -> Int4,
            owner_member_id -> Nullable<Uuid>,
            settlement_policy -> Nullable<Text>,
            created_by -> Uuid,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        pool_funding_shares (household_id, pool_id, version, member_id) {
            household_id -> Uuid,
            pool_id -> Uuid,
            version -> Int4,
            member_id -> Uuid,
            weight -> Int8,
        }
    }

    diesel::table! {
        pools (id) {
            id -> Uuid,
            household_id -> Uuid,
            name -> Text,
            kind -> Text,
            current_funding_version -> Nullable<Int4>,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        product_aliases (id) {
            id -> Uuid,
            household_id -> Uuid,
            variant_id -> Uuid,
            merchant_key -> Text,
            alias_text -> Text,
            normalized_alias -> Text,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        product_concepts (id) {
            id -> Uuid,
            household_id -> Uuid,
            name -> Text,
            normalized_name -> Text,
            category_id -> Nullable<Uuid>,
            archived -> Bool,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        product_corrections (id) {
            id -> Uuid,
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Uuid,
            raw_name -> Text,
            product_variant_id -> Uuid,
            learning_scope -> Text,
            merchant_key -> Text,
            actor_id -> Uuid,
            created_at -> Timestamptz,
            previous_product_variant_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        product_variants (id) {
            id -> Uuid,
            household_id -> Uuid,
            concept_id -> Uuid,
            name -> Text,
            normalized_name -> Text,
            brand -> Text,
            package_size -> Text,
            barcode -> Nullable<Text>,
            archived -> Bool,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        purchase_allocations (item_id, pool_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Uuid,
            pool_id -> Uuid,
            amount_yen -> Int8,
            weight -> Int8,
            rule_version -> Int8,
            rule_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        purchase_correction_allocations (correction_id, line_no) {
            household_id -> Uuid,
            correction_id -> Uuid,
            line_no -> Int4,
            pool_id -> Uuid,
            amount_yen -> Int8,
        }
    }

    diesel::table! {
        purchase_correction_payments (correction_id, line_no) {
            household_id -> Uuid,
            correction_id -> Uuid,
            line_no -> Int4,
            account_id -> Uuid,
            amount_yen -> Int8,
        }
    }

    diesel::table! {
        purchase_corrections (id) {
            id -> Uuid,
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Nullable<Uuid>,
            amount_delta_yen -> Int8,
            reason -> Text,
            effective_period_start -> Date,
            journal_id -> Uuid,
            created_by -> Uuid,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        purchase_item_member_allocations (household_id, purchase_id, item_id, member_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Uuid,
            member_id -> Uuid,
            weight -> Int4,
            amount_yen -> Int8,
        }
    }

    diesel::table! {
        purchase_item_tags (item_id, tag_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Uuid,
            tag_id -> Uuid,
        }
    }

    diesel::table! {
        purchase_items (id) {
            id -> Uuid,
            household_id -> Uuid,
            purchase_id -> Uuid,
            name -> Text,
            amount_yen -> Int8,
            created_at -> Timestamptz,
            category_id -> Nullable<Uuid>,
            revision -> Int8,
            field_revisions -> Jsonb,
            updated_at -> Timestamptz,
            allocation_override -> Bool,
            quantity_numerator -> Nullable<Int8>,
            quantity_denominator -> Nullable<Int8>,
            quantity_unit -> Nullable<Text>,
            printed_unit_price_yen -> Nullable<Int8>,
            printed_unit_price_quantity_numerator -> Nullable<Int8>,
            printed_unit_price_quantity_denominator -> Nullable<Int8>,
            printed_unit_price_unit -> Nullable<Text>,
            product_variant_id -> Nullable<Uuid>,
            created_by_kind -> Text,
            confirmed_by_member_id -> Nullable<Uuid>,
            confirmed_at -> Nullable<Timestamptz>,
        }
    }

    diesel::table! {
        purchase_member_allocation_weights (household_id, purchase_id, member_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            member_id -> Uuid,
            weight -> Int4,
        }
    }

    diesel::table! {
        purchase_member_burdens (item_id, pool_id, member_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            item_id -> Uuid,
            pool_id -> Uuid,
            member_id -> Uuid,
            amount_yen -> Int8,
            funding_rule_version -> Int4,
            funding_weight -> Int8,
            settlement_policy -> Nullable<Text>,
            snapshot_source -> Text,
        }
    }

    diesel::table! {
        purchase_payers (purchase_id) {
            purchase_id -> Uuid,
            household_id -> Uuid,
            kind -> Text,
            member_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        purchase_payment_funding_snapshots (purchase_id, payment_line_no, member_id) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            payment_line_no -> Int4,
            account_id -> Uuid,
            pool_id -> Uuid,
            member_id -> Uuid,
            funding_rule_version -> Int4,
            funding_weight -> Int8,
            settlement_policy -> Nullable<Text>,
            snapshot_source -> Text,
        }
    }

    diesel::table! {
        purchase_payments (purchase_id, line_no) {
            household_id -> Uuid,
            purchase_id -> Uuid,
            line_no -> Int4,
            account_id -> Uuid,
            amount_yen -> Int8,
        }
    }

    diesel::table! {
        purchases (id) {
            id -> Uuid,
            household_id -> Uuid,
            occurred_at -> Timestamptz,
            merchant -> Text,
            status -> Text,
            revision -> Int8,
            created_by -> Uuid,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
            payment_account_id -> Nullable<Uuid>,
            allocation_rule_version -> Int8,
            field_revisions -> Jsonb,
            date_precision -> Text,
            origin -> Text,
            review_status -> Text,
            created_by_kind -> Text,
            confirmed_by_member_id -> Nullable<Uuid>,
            confirmed_at -> Nullable<Timestamptz>,
        }
    }

    diesel::table! {
        recorded_purchase_adjustment_member_deltas (household_id, adjustment_id, member_id) {
            household_id -> Uuid,
            adjustment_id -> Uuid,
            member_id -> Uuid,
            amount_delta_yen -> Int8,
        }
    }

    diesel::table! {
        recorded_purchase_adjustments (id) {
            id -> Uuid,
            operation_id -> Uuid,
            household_id -> Uuid,
            purchase_id -> Uuid,
            occurred_at -> Timestamptz,
            payer_kind -> Text,
            payer_member_id -> Nullable<Uuid>,
            amount_delta_yen -> Int8,
            reason -> Text,
            created_by -> Uuid,
            cancelled_item_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        recurring_expense_matches (household_id, recurring_expense_id, due_on) {
            household_id -> Uuid,
            recurring_expense_id -> Uuid,
            due_on -> Date,
            purchase_id -> Uuid,
            matched_by -> Uuid,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        recurring_expenses (id) {
            id -> Uuid,
            household_id -> Uuid,
            name -> Text,
            merchant -> Text,
            amount_yen -> Int8,
            currency -> Text,
            category_id -> Nullable<Uuid>,
            payment_account_id -> Nullable<Uuid>,
            cadence -> Text,
            starts_on -> Date,
            next_due_on -> Date,
            ends_on -> Nullable<Date>,
            archived -> Bool,
            revision -> Int8,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        current_personal_transfers (id) {
            id -> Uuid,
            household_id -> Uuid,
            to_member_id -> Uuid,
            kind -> Text,
            state -> Text,
            review_status -> Text,
            settlement_treatment -> Text,
            occurred_at -> Timestamptz,
            amount_yen -> Int8,
            description -> Text,
        }
    }

    diesel::table! {
        current_settlement_adjustments (household_id, member_id, source_kind, source_id) {
            household_id -> Uuid,
            period_start -> Date,
            member_id -> Uuid,
            source_kind -> Text,
            source_id -> Uuid,
            amount_yen -> Int8,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        settlement_adjustments (id) {
            id -> Uuid,
            household_id -> Uuid,
            period_start -> Date,
            member_id -> Uuid,
            source_kind -> Text,
            source_id -> Uuid,
            amount_yen -> Int8,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        settlement_run_adjustments (settlement_run_id, member_id, adjustment_kind) {
            household_id -> Uuid,
            settlement_run_id -> Uuid,
            member_id -> Uuid,
            adjustment_kind -> Text,
            amount_yen -> Int8,
        }
    }

    diesel::table! {
        settlement_run_lines (settlement_run_id, member_id) {
            household_id -> Uuid,
            settlement_run_id -> Uuid,
            member_id -> Uuid,
            member_name -> Text,
            scheduled_yen -> Int8,
            paid_yen -> Int8,
            carry_yen -> Int8,
            monthly_adjustment_yen -> Int8,
            advance_credit_yen -> Int8,
            amount_due_yen -> Int8,
        }
    }

    diesel::table! {
        settlement_run_purchase_snapshots (settlement_run_id, purchase_id) {
            household_id -> Uuid,
            settlement_run_id -> Uuid,
            purchase_id -> Uuid,
            purchase_revision -> Int8,
        }
    }

    diesel::table! {
        settlement_runs (id) {
            id -> Uuid,
            household_id -> Uuid,
            period_start -> Date,
            revision -> Int8,
            status -> Text,
            funding_snapshot -> Jsonb,
            actor_id -> Uuid,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        shared_deposits (id) {
            id -> Uuid,
            household_id -> Uuid,
            member_id -> Uuid,
            created_by_member_id -> Uuid,
            amount_yen -> Int8,
            occurred_at -> Timestamptz,
            created_at -> Timestamptz,
            idempotency_key -> Text,
        }
    }

    diesel::table! {
        shared_purchase_drafts (id) {
            id -> Uuid,
            household_id -> Uuid,
            revision -> Int8,
            payload -> Jsonb,
            created_at -> Timestamptz,
            updated_at -> Timestamptz,
        }
    }

    diesel::table! {
        source_confirmations (id) {
            id -> Uuid,
            household_id -> Uuid,
            source_document_id -> Uuid,
            observation_id -> Nullable<Uuid>,
            source_reference -> Text,
            entity_kind -> Text,
            entity_id -> Uuid,
            status -> Text,
            idempotency_key -> Text,
            changed_by -> Uuid,
            changed_at -> Timestamptz,
            purchase_id -> Nullable<Uuid>,
            correction_id -> Nullable<Uuid>,
            transfer_id -> Nullable<Uuid>,
            account_income_id -> Nullable<Uuid>,
            account_movement_id -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        source_document_attachments (parent_document_id, attachment_index) {
            household_id -> Uuid,
            parent_document_id -> Uuid,
            child_document_id -> Uuid,
            attachment_index -> Int4,
            filename -> Text,
            mime_type -> Text,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        source_documents (id) {
            id -> Uuid,
            household_id -> Uuid,
            sha256 -> Text,
            object_key -> Text,
            mime_type -> Text,
            source_kind -> Text,
            original_filename -> Text,
            metadata -> Jsonb,
            created_by -> Uuid,
            created_at -> Timestamptz,
            analysis_object_key -> Nullable<Text>,
            analysis_mime_type -> Nullable<Text>,
            analysis_transform -> Nullable<Jsonb>,
        }
    }

    diesel::table! {
        source_observation_actions (id) {
            id -> Uuid,
            household_id -> Uuid,
            document_id -> Uuid,
            observation_id -> Uuid,
            actor_id -> Uuid,
            action -> Text,
            purchase_id -> Nullable<Uuid>,
            reason -> Nullable<Text>,
            agent_name -> Nullable<Text>,
            previous_links -> Jsonb,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        source_observations (id) {
            id -> Uuid,
            household_id -> Uuid,
            source_document_id -> Uuid,
            source_reference -> Text,
            source_hash -> Text,
            source_kind -> Text,
            transaction_kind -> Text,
            external_order_id -> Text,
            external_transaction_id -> Text,
            merchant -> Text,
            occurred_at -> Nullable<Timestamptz>,
            amount_yen -> Nullable<Int8>,
            card_last4 -> Text,
            currency_code -> Text,
            raw_observation -> Jsonb,
            created_at -> Timestamptz,
            external_source -> Nullable<Text>,
            external_line_id -> Nullable<Text>,
            registered_by -> Nullable<Uuid>,
        }
    }

    diesel::table! {
        tags (id) {
            id -> Uuid,
            household_id -> Uuid,
            name -> Text,
            archived -> Bool,
            revision -> Int8,
            created_at -> Timestamptz,
        }
    }

    diesel::table! {
        transfers (id) {
            id -> Uuid,
            household_id -> Uuid,
            journal_id -> Uuid,
            from_member_id -> Uuid,
            to_member_id -> Uuid,
            kind -> Text,
            amount_yen -> Int8,
            description -> Text,
            payment_account_id -> Nullable<Uuid>,
            loan_id -> Nullable<Uuid>,
            created_by -> Uuid,
            created_at -> Timestamptz,
            settlement_treatment -> Text,
            review_status -> Text,
            created_by_kind -> Text,
            confirmed_by_member_id -> Nullable<Uuid>,
            confirmed_at -> Nullable<Timestamptz>,
        }
    }

    diesel::joinable!(account_incomes -> households (household_id));
    diesel::joinable!(account_movements -> households (household_id));
    diesel::joinable!(accounting_periods -> households (household_id));
    diesel::joinable!(accounts -> households (household_id));
    diesel::joinable!(allocation_defaults -> households (household_id));
    diesel::joinable!(allocation_rules -> households (household_id));
    diesel::joinable!(budget_versions -> households (household_id));
    diesel::joinable!(budgets -> households (household_id));
    diesel::joinable!(categories -> households (household_id));
    diesel::joinable!(evidence_links -> households (household_id));
    diesel::joinable!(household_event_stream_cursors -> households (household_id));
    diesel::joinable!(household_events -> households (household_id));
    diesel::joinable!(household_invitations -> households (household_id));
    diesel::joinable!(household_members -> households (household_id));
    diesel::joinable!(household_members -> members (member_id));
    diesel::joinable!(idempotency_records -> households (household_id));
    diesel::joinable!(journals -> households (household_id));
    diesel::joinable!(ledger_entries -> households (household_id));
    diesel::joinable!(mcp_oauth_subject_links -> members (member_id));
    diesel::joinable!(oidc_sessions -> members (member_id));
    diesel::joinable!(payment_identifiers -> households (household_id));
    diesel::joinable!(pools -> households (household_id));
    diesel::joinable!(product_concepts -> households (household_id));
    diesel::joinable!(purchases -> households (household_id));
    diesel::joinable!(recurring_expenses -> households (household_id));
    diesel::joinable!(shared_deposits -> households (household_id));
    diesel::joinable!(shared_purchase_drafts -> households (household_id));
    diesel::joinable!(source_documents -> households (household_id));
    diesel::joinable!(tags -> households (household_id));

    diesel::allow_tables_to_appear_in_same_query!(
        account_incomes,
        account_movements,
        accounting_periods,
        accounts,
        allocation_defaults,
        allocation_rule_weights,
        allocation_rules,
        budgets,
        budget_versions,
        categories,
        correction_member_burdens,
        evidence_links,
        funding_obligations,
        funding_schedules,
        household_event_stream_cursors,
        household_events,
        household_invitations,
        household_member_allocation_defaults,
        household_members,
        households,
        idempotency_records,
        journal_entries,
        journals,
        ledger_entries,
        mcp_oauth_grants,
        mcp_oauth_observed_clients,
        mcp_oauth_subject_links,
        members,
        oidc_sessions,
        oidc_states,
        payment_identifiers,
        pool_funding_rules,
        pool_funding_shares,
        pools,
        product_aliases,
        product_concepts,
        product_corrections,
        product_variants,
        purchase_allocations,
        purchase_correction_allocations,
        purchase_correction_payments,
        purchase_corrections,
        purchase_item_member_allocations,
        purchase_item_tags,
        purchase_items,
        purchase_member_allocation_weights,
        purchase_member_burdens,
        purchase_payers,
        purchase_payment_funding_snapshots,
        purchase_payments,
        purchases,
        recorded_purchase_adjustment_member_deltas,
        recorded_purchase_adjustments,
        recurring_expense_matches,
        recurring_expenses,
        settlement_adjustments,
        settlement_run_adjustments,
        settlement_run_lines,
        settlement_run_purchase_snapshots,
        settlement_runs,
        shared_deposits,
        shared_purchase_drafts,
        source_confirmations,
        source_document_attachments,
        source_documents,
        source_observation_actions,
        source_observations,
        tags,
        transfers,
    );
}

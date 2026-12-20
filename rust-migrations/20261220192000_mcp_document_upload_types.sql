ALTER TABLE mcp_receipt_uploads
    DROP CONSTRAINT mcp_receipt_uploads_media_type_check,
    ADD CONSTRAINT mcp_receipt_uploads_media_type_check CHECK (
        media_type IN ('image/jpeg', 'image/png', 'image/webp', 'application/pdf', 'text/csv', 'message/rfc822')
    ),
    ADD COLUMN source_kind text NOT NULL DEFAULT 'receipt' CHECK (
        source_kind IN ('receipt', 'order', 'email', 'card', 'bank')
    );

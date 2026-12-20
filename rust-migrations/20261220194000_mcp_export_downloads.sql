ALTER TABLE mcp_document_downloads
    ALTER COLUMN document_id DROP NOT NULL,
    ADD COLUMN export_format text CHECK (export_format IN ('csv', 'json')),
    ADD CONSTRAINT mcp_download_target_check CHECK (
        (document_id IS NOT NULL AND export_format IS NULL)
        OR (document_id IS NULL AND export_format IS NOT NULL)
    );

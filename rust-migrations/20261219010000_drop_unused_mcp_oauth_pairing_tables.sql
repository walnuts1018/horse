-- MCPの認証はPomeriumのアサーション方式へ移行し、旧OAuthペアリング用のテーブルは
-- Rustコードから参照されなくなった。稼働中のデータと乖離し続けるため削除する。
DROP TABLE IF EXISTS mcp_oauth_pairings;
DROP TABLE IF EXISTS mcp_oauth_pairing_owners;
DROP TABLE IF EXISTS mcp_oauth_link_attempts;

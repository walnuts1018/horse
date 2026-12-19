import { Dialog } from "@base-ui/react/dialog";
import { Copy, Plug } from "lucide-react";
import { useEffect, useState } from "react";

import { isRecord } from "../../../shared/lib/guard";

const MCP_PATH = "/mcp";
const METADATA_PATH = `/.well-known/oauth-protected-resource${MCP_PATH}`;

export function HomeMcpSetup() {
  const [open, setOpen] = useState(false);

  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger type="button" className="text-button home-mcp-trigger">
        <Plug size={16} aria-hidden="true" /> AIアプリと連携
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="dialog-backdrop" />
        <Dialog.Popup className="panel dialog-popup">
          <div className="dialog-header">
            <Dialog.Title>AIアプリと連携</Dialog.Title>
          </div>
          {open && <McpConnectionDetails />}
          <div className="dialog-actions">
            <Dialog.Close type="button" className="button button-soft">
              閉じる
            </Dialog.Close>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function McpConnectionDetails() {
  const [url, setUrl] = useState<string | null>();
  const [message, setMessage] = useState("");
  useEffect(() => {
    const controller = new AbortController();
    // 公開ゲートウェイが発行するURLを使い、開発環境から本番環境のURLを案内しない。
    const expectedUrl = new URL(MCP_PATH, window.location.origin).href;
    async function readMetadata() {
      try {
        const response = await fetch(METADATA_PATH, {
          credentials: "omit",
          redirect: "error",
          signal: controller.signal,
        });
        if (!response.ok) throw new Error("MCP discovery unavailable");
        const metadata: unknown = await response.json();
        if (!controller.signal.aborted) {
          setUrl(isRecord(metadata) && metadata.resource === expectedUrl ? expectedUrl : null);
        }
      } catch {
        if (!controller.signal.aborted) setUrl(null);
      }
    }
    void readMetadata();
    return () => controller.abort();
  }, []);

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setMessage("コピーしました");
    } catch {
      setMessage("URL欄から選択してコピーしてください");
    }
  }

  if (url === undefined) return <p role="status">接続先を確認しています</p>;
  if (url === null) return <p role="status">MCP URLを取得できませんでした</p>;

  return (
    <>
      <Dialog.Description className="confirm-dialog-description">
        AIアプリの「MCPサーバーを追加」でURLを貼り付け、ZITADELでログインして接続を許可します。
      </Dialog.Description>
      <div className="home-mcp-copy">
        <label className="field">
          <span>MCP URL</span>
          <input type="text" value={url} readOnly />
        </label>
        <button type="button" className="button button-soft" onClick={() => void copy(url)}>
          <Copy size={15} aria-hidden="true" /> コピー
        </button>
      </div>
      <p className="home-mcp-feedback" role="status">
        {message}
      </p>
    </>
  );
}

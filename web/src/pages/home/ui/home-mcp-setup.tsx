import { Dialog } from "@base-ui/react/dialog";
import { Copy, Plug, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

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
            <Dialog.Close type="button" className="icon-button" aria-label="閉じる">
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </div>
          {open && (
            <div className="home-mcp-details">
              <McpConnectionDetails />
            </div>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function McpConnectionDetails() {
  const [url, setUrl] = useState<string | null>();
  const [message, setMessage] = useState("");
  const [attempt, setAttempt] = useState(0);
  const urlInput = useRef<HTMLInputElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const restoreRetryFocus = useRef(false);
  useEffect(() => {
    const controller = new AbortController();
    // 公開ゲートウェイが発行するURLを使い、開発環境から本番環境のURLを案内しない。
    const expectedUrl = new URL(MCP_PATH, window.location.origin).href;
    async function readMetadata() {
      try {
        const response = await fetch(METADATA_PATH, {
          credentials: "omit",
          redirect: "error",
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(8_000)]),
        });
        if (!response.ok) throw new Error("MCP discovery unavailable");
        const metadata: unknown = await response.json();
        if (!controller.signal.aborted) {
          const verifiedUrl =
            isRecord(metadata) && metadata.resource === expectedUrl ? expectedUrl : null;
          restoreRetryFocus.current =
            attempt > 0 && Boolean(verifiedUrl) && document.activeElement === retryButton.current;
          setUrl(verifiedUrl);
        }
      } catch {
        if (!controller.signal.aborted) setUrl(null);
      }
    }
    void readMetadata();
    return () => controller.abort();
  }, [attempt]);

  useEffect(() => {
    if (url && restoreRetryFocus.current) {
      restoreRetryFocus.current = false;
      urlInput.current?.focus();
    }
  }, [url]);

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setMessage("コピーしました");
    } catch {
      const input = urlInput.current;
      if (input) {
        input.focus();
        input.select();
        setMessage("選択したURLをコピーしてください");
      }
    }
  }

  if (!url) {
    return (
      <div className="home-mcp-status">
        <output>{url === undefined ? "接続先を取得中…" : "接続先を取得できませんでした"}</output>
        {(attempt > 0 || url === null) && (
          <button
            type="button"
            className="button button-soft"
            ref={retryButton}
            aria-disabled={url === undefined}
            onClick={() => {
              if (url === undefined) return;
              setUrl(undefined);
              setAttempt((value) => value + 1);
            }}
          >
            再試行
          </button>
        )}
      </div>
    );
  }

  return (
    <>
      <Dialog.Description className="confirm-dialog-description">
        AIアプリにMCPサーバーを追加し、ログインして連携を許可します。
      </Dialog.Description>
      <div className="home-mcp-copy">
        <label className="field">
          <span>MCP URL</span>
          <input ref={urlInput} type="text" value={url} readOnly />
        </label>
        <button
          type="button"
          className="button button-soft"
          aria-label="MCP URLをコピー"
          onClick={() => void copy(url)}
        >
          <Copy size={17} aria-hidden="true" /> <span>コピー</span>
        </button>
      </div>
      <output className="home-mcp-feedback">{message}</output>
    </>
  );
}

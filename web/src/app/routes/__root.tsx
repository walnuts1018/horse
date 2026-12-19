import { HeadContent, Scripts, createRootRoute } from "@tanstack/react-router";
import { useEffect, useState, type ReactNode } from "react";
import { RelayEnvironmentProvider } from "react-relay";

import { getRelayEnvironment } from "../../shared/api";
import { ConfirmDialogProvider } from "../../shared/ui";
import { QueryProvider } from "../data/query-provider";
import { App } from "../horse-app";

import "../styles/global.css";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" },
      { name: "theme-color", content: "#f0f2f4" },
      { title: "horse | 家計簿" },
    ],
    links: [
      { rel: "preconnect", href: "https://fonts.googleapis.com" },
      { rel: "preconnect", href: "https://fonts.gstatic.com", crossOrigin: "anonymous" },
      {
        rel: "stylesheet",
        href: "https://fonts.googleapis.com/css2?family=IBM+Plex+Sans:wght@400;500;600;700&family=IBM+Plex+Sans+JP:wght@400;500;600;700&display=swap",
      },
      { rel: "icon", type: "image/svg+xml", href: "/favicon.svg" },
      { rel: "manifest", href: "/manifest.webmanifest" },
      { rel: "apple-touch-icon", href: "/icons/horse-192.png" },
    ],
  }),
  component: Root,
});

function Root() {
  // API層が使うモジュールシングルトンと同じEnvironmentを共有しないと、キャッシュ更新が別Storeに分断される。
  const [relayEnvironment] = useState(() => getRelayEnvironment());

  useEffect(() => {
    if (import.meta.env.PROD && "serviceWorker" in navigator) {
      void navigator.serviceWorker.register("/service-worker.js").catch(() => undefined);
    }
  }, []);

  return (
    <RootDocument>
      <QueryProvider>
        <RelayEnvironmentProvider environment={relayEnvironment}>
          <ConfirmDialogProvider>
            <App />
          </ConfirmDialogProvider>
        </RelayEnvironmentProvider>
      </QueryProvider>
    </RootDocument>
  );
}

function RootDocument({ children }: { children: ReactNode }) {
  return (
    <html lang="ja">
      <head>
        <HeadContent />
      </head>
      <body>
        {children}
        <Scripts />
      </body>
    </html>
  );
}

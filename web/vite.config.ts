import babel from "@rolldown/plugin-babel";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { nitro } from "nitro/vite";
import { defineConfig } from "vite";

const apiOrigin =
  process.env.API_ORIGIN ??
  (process.env.NODE_ENV === "production" ? undefined : "http://localhost:8080");
const proxy = (to: string) => ({ proxy: { to, fetchOptions: { redirect: "manual" as const } } });

export default defineConfig({
  plugins: [
    babel({ include: /\.[jt]sx?$/, plugins: ["relay"] }),
    tanstackStart({ router: { routesDirectory: "app/routes" } }),
    nitro(
      apiOrigin
        ? {
            routeRules: {
              // Nitroのプロキシは既定でAcceptを転送しないため、GraphQLのSSE購読に必要なヘッダーを明示する。
              "/graphql": {
                proxy: { ...proxy(`${apiOrigin}/graphql`).proxy, forwardHeaders: ["accept"] },
              },
              "/events": proxy(`${apiOrigin}/events`),
              "/events/**": proxy(`${apiOrigin}/events/**`),
              "/auth/**": proxy(`${apiOrigin}/auth/**`),
              "/exports/**": proxy(`${apiOrigin}/exports/**`),
              "/documents": proxy(`${apiOrigin}/documents`),
              "/documents/**": proxy(`${apiOrigin}/documents/**`),
              "/purchases/**": proxy(`${apiOrigin}/purchases/**`),
              "/transfers/**": proxy(`${apiOrigin}/transfers/**`),
            },
          }
        : {},
    ),
    react(),
  ],
  server: {
    port: 3000,
    hmr: { overlay: process.env.HORSE_E2E !== "1" },
  },
});

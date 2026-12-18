import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import type { DocumentFilters } from "../../src/pages/imports/model/documents";

import { EvidenceLibrary } from "../../src/pages/imports/ui/evidence-library";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";

const baseDocument = {
  householdId: storyHousehold.id,
  createdAt: "2026-12-15T03:00:00Z",
  confirmations: [],
  hasEvidence: false,
  attachments: [],
  attachmentParent: null,
};

const documents = [
  {
    ...baseDocument,
    id: "story-evidence-receipt",
    name: "青果店のレシート.pdf",
    mimeType: "application/pdf",
    sourceKind: "receipt",
    confirmations: [{ id: "story-evidence-confirmed" }],
    hasEvidence: true,
  },
  {
    ...baseDocument,
    id: "story-evidence-card",
    name: "12月のカード明細.csv",
    mimeType: "text/csv",
    sourceKind: "card",
    createdAt: "2026-12-18T09:00:00Z",
  },
];

function setupEvidence(state: "populated" | "empty" | "failure") {
  return mockStoryApi({
    http: (request) => {
      const { pathname, searchParams } = new URL(request.url);
      if (!pathname.startsWith("/documents")) return undefined;
      if (request.method !== "GET") return Response.json({}, { status: 405 });
      if (pathname === "/documents") {
        if (state === "failure") return Response.json({}, { status: 503 });
        return Response.json({
          documents:
            state === "empty"
              ? []
              : documents.filter((document) => {
                  const store = searchParams.get("store");
                  const sourceKind = searchParams.get("sourceKind");
                  const confirmed = searchParams.get("confirmed");
                  const date = document.createdAt.slice(0, 10);
                  const from = searchParams.get("from");
                  const to = searchParams.get("to");
                  return (
                    (!store || document.name.includes(store)) &&
                    (!sourceKind || sourceKind === document.sourceKind) &&
                    (!confirmed ||
                      (confirmed === "true") === Boolean(document.confirmations.length)) &&
                    (!from || date >= from) &&
                    (!to || date <= to)
                  );
                }),
        });
      }
      const document = documents.find(({ id }) => pathname === `/documents/${id}`);
      if (document) return Response.json(document);
      return Response.json({}, { status: 404 });
    },
  });
}

function EvidenceStory() {
  const [filters, setFilters] = useState<DocumentFilters>({
    store: "",
    from: "",
    to: "",
    sourceKind: "",
    confirmed: "",
  });
  return (
    <StorySurface>
      <EvidenceLibrary
        householdId={storyHousehold.id}
        documentFilters={filters}
        onApplyDocumentFilters={setFilters}
        captureRequested={false}
        onCaptureHandled={() => {}}
      />
    </StorySurface>
  );
}

const meta = {
  title: "画面/証憑",
  component: EvidenceStory,
  parameters: { layout: "fullscreen" },
  beforeEach: () => setupEvidence("populated"),
} satisfies Meta<typeof EvidenceStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Documents: Story = { name: "証憑一覧" };
export const Preview: Story = {
  name: "レシートの詳細",
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: /青果店のレシート/ }));
    await expect(
      await canvas.findByRole("heading", { name: "青果店のレシート.pdf" }),
    ).toBeVisible();
    await expect(canvas.getByRole("link", { name: "原本を保存" })).toHaveAttribute(
      "href",
      "/documents/story-evidence-receipt/content",
    );
  },
};
export const Empty: Story = {
  name: "証憑未登録",
  beforeEach: () => setupEvidence("empty"),
};
export const Failure: Story = {
  name: "一覧の取得エラー",
  beforeEach: () => setupEvidence("failure"),
};

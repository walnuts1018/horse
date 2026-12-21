import type { Meta, StoryObj } from "@storybook/react-vite";

import { useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import type { DocumentFilters } from "../../src/pages/imports/model/documents";

import { EvidenceLibrary } from "../../src/pages/imports/ui/evidence-library";
import { isRecord } from "../../src/shared/lib/guard";
import { mockStoryApi, storyHousehold, StorySurface } from "./fixtures";
import { householdGraphql } from "./household-data";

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
  let registered = false;
  let linked = false;
  let cardTitle = documents[1]?.name ?? "";
  let cardKind = "card";
  let cardRevision = 1;
  let cardChangedElsewhere = false;
  const readDocuments = () =>
    documents.map((document) =>
      document.id === "story-evidence-card"
        ? {
            ...document,
            title: cardTitle,
            sourceKind: cardKind,
            metadataRevision: cardRevision,
            sourceKindEditable: true,
          }
        : document,
    );
  const inlineNote = {
    ...baseDocument,
    id: "story-evidence-note",
    name: "配送先のメモ",
    mimeType: "text/plain",
    sourceKind: "order",
  };
  return mockStoryApi({
    graphql: householdGraphql,
    http: (request) => {
      const { pathname, searchParams } = new URL(request.url);
      if (request.method === "POST" && pathname === "/purchases/story-purchase-b/evidence/attach") {
        return request.json().then((payload: unknown) => {
          if (
            !registered ||
            !isRecord(payload) ||
            payload.householdId !== storyHousehold.id ||
            payload.documentId !== inlineNote.id
          ) {
            return Response.json({}, { status: 400 });
          }
          const duplicate = linked;
          linked = true;
          return Response.json({ id: "story-evidence-link", duplicate });
        });
      }
      if (
        request.method === "POST" &&
        pathname === `/purchases/observation-import/${storyHousehold.id}`
      ) {
        return request.json().then((payload: unknown) => {
          if (
            !isRecord(payload) ||
            payload.documentId !== "story-evidence-receipt" ||
            payload.sourceKind !== "receipt" ||
            payload.externalSource !== "青果店" ||
            !isRecord(payload.input) ||
            payload.input.kind !== "delimited" ||
            payload.input.text !== "明細ID,種類,店名,金額\nrecord-1,レシート購入,青果店,780"
          ) {
            return Response.json({}, { status: 400 });
          }
          return Response.json(
            payload.preview
              ? {
                  rows: [
                    {
                      externalLineId: "record-1",
                      transactionKind: "RECEIPT_PURCHASE",
                      merchant: "青果店",
                      occurredAt: null,
                      occurredOn: null,
                      amountYen: 780,
                    },
                  ],
                }
              : { created: 1, existing: 0 },
          );
        });
      }
      if (!pathname.startsWith("/documents")) return undefined;
      if (pathname === "/documents/inline" && request.method === "POST") {
        return request.json().then((payload: unknown) => {
          if (
            !isRecord(payload) ||
            payload.householdId !== storyHousehold.id ||
            payload.sourceKind !== "order" ||
            payload.title !== inlineNote.name ||
            !isRecord(payload.evidence) ||
            payload.evidence.kind !== "external_reference" ||
            payload.evidence.source !== "購入履歴" ||
            payload.evidence.reference !== "注文123"
          ) {
            return Response.json({}, { status: 400 });
          }
          registered = true;
          return Response.json({ id: inlineNote.id, duplicate: false });
        });
      }
      if (request.method === "PUT" && pathname === "/documents/story-evidence-card/metadata") {
        return request.json().then((payload: unknown) => {
          if (
            !isRecord(payload) ||
            payload.expected_revision !== cardRevision ||
            typeof payload.title !== "string" ||
            payload.source_kind !== "bank"
          ) {
            return Response.json({}, { status: 400 });
          }
          if (!cardChangedElsewhere) {
            cardTitle = "別の端末で付けた名前";
            cardRevision += 1;
            cardChangedElsewhere = true;
            return Response.json({ message: "添付の詳細が変更されました。" }, { status: 409 });
          }
          cardTitle = payload.title;
          cardKind = payload.source_kind;
          cardRevision += 1;
          return Response.json({ metadata_revision: cardRevision });
        });
      }
      if (request.method !== "GET") return Response.json({}, { status: 405 });
      if (registered && pathname === `/documents/${inlineNote.id}/content`) {
        return new Response("購入履歴\n注文123", { headers: { "Content-Type": "text/plain" } });
      }
      if (pathname === "/documents") {
        if (state === "failure") return Response.json({}, { status: 503 });
        return Response.json({
          documents:
            state === "empty" && !registered
              ? []
              : (registered ? [inlineNote, ...readDocuments()] : readDocuments()).filter(
                  (document) => {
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
                  },
                ),
        });
      }
      const document = (registered ? [inlineNote, ...readDocuments()] : readDocuments()).find(
        ({ id }) => pathname === `/documents/${id}`,
      );
      if (document)
        return Response.json({ ...document, hasEvidence: document.hasEvidence || linked });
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
export const EditDocument: Story = {
  name: "添付の詳細編集",
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: /12月のカード明細/ }));
    await userEvent.click(await canvas.findByRole("button", { name: "詳細を編集" }));
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("alertdialog", { name: "添付の詳細" }));
    await expect(dialog.getByRole("button", { name: "保存" })).toBeDisabled();
    const title = dialog.getByLabelText("表示名");
    await userEvent.clear(title);
    await userEvent.type(title, "12月の銀行明細");
    await userEvent.selectOptions(dialog.getByLabelText("資料の種類"), "bank");
    await userEvent.click(dialog.getByRole("button", { name: "保存" }));
    await expect(await dialog.findByText("現在の表示名：別の端末で付けた名前")).toBeVisible();
    await expect(title).toHaveValue("12月の銀行明細");
    await expect(dialog.getByRole("button", { name: "保存" })).toBeDisabled();
    await userEvent.click(dialog.getByRole("button", { name: "最新版から編集を続ける" }));
    await expect(title).toHaveValue("12月の銀行明細");
    await userEvent.click(dialog.getByRole("button", { name: "保存" }));
    await expect(await canvas.findByRole("heading", { name: "12月の銀行明細" })).toBeVisible();
    await expect(canvas.getByRole("link", { name: "ダウンロード" })).toHaveAttribute(
      "download",
      "12月のカード明細.csv",
    );
  },
};
export const Preview: Story = {
  name: "レシートの詳細",
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: /青果店のレシート/ }));
    await expect(
      await canvas.findByRole("heading", { name: "青果店のレシート.pdf" }),
    ).toBeVisible();
    await expect(canvas.getByRole("link", { name: "ダウンロード" })).toHaveAttribute(
      "href",
      "/documents/story-evidence-receipt/content",
    );
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "明細を登録" }));
    const dialog = within(await page.findByRole("dialog", { name: "明細を登録" }));
    await userEvent.type(dialog.getByLabelText("明細の発行元"), "青果店");
    await userEvent.type(dialog.getByLabelText("明細ID", { exact: true }), "manual-1");
    await userEvent.click(dialog.getByLabelText("CSVで一括入力"));
    await userEvent.type(
      dialog.getByRole("textbox", { name: "明細データ" }),
      "明細ID,種類,店名,金額\nrecord-1,レシート購入,青果店,780",
    );
    await userEvent.click(dialog.getByLabelText("CSVで一括入力"));
    await expect(dialog.getByLabelText("明細ID", { exact: true })).toHaveValue("manual-1");
    await userEvent.click(dialog.getByLabelText("CSVで一括入力"));
    await userEvent.click(dialog.getByRole("button", { name: "登録内容を確認" }));
    await expect(await dialog.findByText("青果店", { exact: true })).toBeVisible();
    await expect(dialog.getByRole("heading", { name: /1件.*780/ })).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "編集に戻る" }));
    await expect(dialog.getByRole("textbox", { name: "明細データ" })).toHaveValue(
      "明細ID,種類,店名,金額\nrecord-1,レシート購入,青果店,780",
    );
    await userEvent.click(dialog.getByRole("button", { name: "登録内容を確認" }));
    await userEvent.click(await dialog.findByRole("button", { name: "1件を登録" }));
    await expect(await canvas.findByText("1件登録しました")).toBeVisible();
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

export const RegisterExternalReference: Story = {
  name: "外部参照の登録と会計への添付",
  globals: { viewport: { value: "mobile", isRotated: false } },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole("button", { name: "メモ・リンクを追加" }));
    const dialog = within(await page.findByRole("dialog", { name: "メモ・リンクを追加" }));
    await userEvent.selectOptions(dialog.getByLabelText("形式"), "external_reference");
    await userEvent.selectOptions(dialog.getByLabelText("種別"), "order");
    await userEvent.type(dialog.getByLabelText("タイトル(任意)"), "配送先のメモ");
    await userEvent.type(dialog.getByLabelText("参照元"), "購入履歴");
    await userEvent.type(dialog.getByLabelText("参照番号・識別子"), "注文123");
    await userEvent.click(dialog.getByRole("button", { name: "登録する" }));
    const detail = within(await canvas.findByRole("region", { name: "添付の詳細" }));
    await expect(await detail.findByRole("heading", { name: "配送先のメモ" })).toBeVisible();
    await expect(await detail.findByText("購入履歴 注文123")).toBeVisible();
    await userEvent.click(detail.getByRole("button", { name: "会計に添付" }));
    const attachDialog = within(await page.findByRole("dialog", { name: "会計に添付" }));
    await userEvent.type(attachDialog.getByRole("searchbox", { name: "会計を検索" }), "駅前");
    await userEvent.click(attachDialog.getByRole("button", { name: "検索" }));
    await userEvent.click(await attachDialog.findByRole("radio", { name: /駅前スーパー/ }));
    await userEvent.click(attachDialog.getByRole("button", { name: "添付する" }));
    await expect(await canvas.findByText("会計に添付しました")).toBeVisible();
  },
};

export const EditMemosTogether: Story = {
  name: "添付メモの一括置換",
  globals: { viewport: { value: "mobile", isRotated: false } },
  beforeEach: () => {
    const endpoint = `/purchases/evidence-memos/${storyHousehold.id}`;
    return mockStoryApi({
      graphql: householdGraphql,
      http: async (request) => {
        const { pathname } = new URL(request.url);
        if (pathname === "/documents") return Response.json({ documents: [] });
        if (pathname !== endpoint) return undefined;
        if (request.method === "GET") {
          return Response.json({
            memos: [
              {
                documentId: "note-a",
                name: "買い物のメモ",
                memo: { text: "出典: 元メモ", revision: 1, maxLength: 16000 },
              },
              {
                documentId: "note-b",
                name: "領収書のメモ",
                memo: { text: "参考: 元メモ", revision: 2, maxLength: 4000 },
              },
            ],
            nextCursor: null,
            maximum: 25,
          });
        }
        const updates: unknown = await request.json();
        const expected = [
          { documentId: "note-a", expectedRevision: 1, text: "出典: 移行済み" },
          { documentId: "note-b", expectedRevision: 2, text: "参考: 移行済み" },
        ];
        const matches =
          Array.isArray(updates) &&
          updates.length === expected.length &&
          expected.every((entry) =>
            updates.some(
              (update) =>
                isRecord(update) &&
                update.documentId === entry.documentId &&
                update.expectedRevision === entry.expectedRevision &&
                update.text === entry.text,
            ),
          );
        return request.method === "PUT" && matches
          ? Response.json({ saved: 2 })
          : new Response(null, { status: 409 });
      },
    });
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole("button", { name: "メモを一括編集" }));
    const dialog = within(await page.findByRole("dialog", { name: "添付のメモを一括編集" }));
    await userEvent.click(await dialog.findByRole("checkbox", { name: /買い物のメモ/ }));
    await userEvent.click(dialog.getByRole("checkbox", { name: /領収書のメモ/ }));
    await userEvent.click(dialog.getByRole("button", { name: "2件を編集" }));
    await userEvent.click(dialog.getByText("文字列をまとめて置換"));
    await userEvent.type(dialog.getByLabelText("検索する文字列"), "元メモ");
    await userEvent.type(dialog.getByLabelText("置き換える文字列"), "移行済み");
    await userEvent.click(dialog.getByRole("button", { name: "下書きに反映" }));
    await expect(dialog.getByLabelText("買い物のメモ")).toHaveValue("出典: 移行済み");
    await expect(dialog.getByLabelText("領収書のメモ")).toHaveValue("参考: 移行済み");
    await userEvent.click(dialog.getByRole("button", { name: "変更2件を保存" }));
    await expect(await canvas.findByText("2件のメモを保存しました")).toBeVisible();
  },
};

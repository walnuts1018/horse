import { z } from "zod";

const proposalSchema = z.object({
  id: z.string(),
  purchase_id: z.string(),
  base_revision: z.number().int(),
  current_revision: z.number().int(),
  merchant: z.string(),
  reason: z.string(),
  previous: z.unknown(),
  proposed: z.unknown(),
  status: z.enum(["pending", "stale", "applied", "superseded"]),
  created_at: z.string(),
});

const page = z.object({
  proposals: z.array(proposalSchema),
  next_cursor: z.string().nullable(),
});

const balance = z.object({
  member_id: z.string(),
  display_name: z.string(),
  amount_yen: z.number().int(),
  burden_yen: z.number().int().optional(),
  personal_payments_yen: z.number().int().optional(),
});

export const correctionEffectiveBurden = z.object({
  memberId: z.string(),
  displayName: z.string().nullish(),
  beforeYen: z.number().int(),
  afterYen: z.number().int(),
});

const preview = z.object({
  preview_id: z.string().nullable(),
  expires_at: z.string().nullable(),
  conflicts: z.array(
    z.object({ proposal_id: z.string(), purchase_id: z.string(), reason: z.string() }),
  ),
  changes: z.array(
    z.object({
      proposal_ids: z.array(z.string()),
      purchase_id: z.string(),
      merchant: z.string(),
      before_yen: z.number().int(),
      after_yen: z.number().int(),
      before_occurred_at: z.string(),
      after_occurred_at: z.string(),
      previous: z.unknown().optional(),
      proposed: z.unknown().optional(),
    }),
  ),
  settlement_before: z.array(balance),
  settlement_after: z.array(balance),
  shared_before_yen: z.number().int().optional(),
  shared_after_yen: z.number().int().optional(),
  unknown_before_yen: z.number().int().optional(),
  unknown_after_yen: z.number().int().optional(),
});

export type CorrectionProposal = z.infer<typeof proposalSchema>;
export type CorrectionPreview = z.infer<typeof preview>;

export const CORRECTION_BATCH_LIMIT = 100;

export class CorrectionPreviewConflict extends Error {
  constructor() {
    super("提案が更新されたか、確認の期限が切れました。変更内容を確認し直してください。");
  }
}

async function request(
  path: "list" | "preview" | "apply" | "withdraw" | "draft-times",
  payload: unknown,
  signal?: AbortSignal,
) {
  const response = await fetch(`/purchases/correction-proposals/${path}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    credentials: "same-origin",
    body: JSON.stringify(payload),
    signal,
  });
  if (!response.ok) {
    if (path === "draft-times") {
      const issue = z
        .object({ message: z.string(), correctionIndex: z.number().int().nullable() })
        .safeParse(await response.json().catch(() => null));
      if (issue.success) {
        const prefix =
          issue.data.correctionIndex === null ? "" : `${issue.data.correctionIndex + 1}件目: `;
        throw new Error(prefix + issue.data.message);
      }
      throw new Error("時刻の訂正を準備できませんでした。");
    }
    if (path === "withdraw") {
      throw new Error(
        response.status === 409
          ? "会計か提案が変わりました。一覧から選び直してください。"
          : "提案を取り下げられませんでした。",
      );
    }
    if (response.status === 409) {
      throw new CorrectionPreviewConflict();
    }
    if (response.status === 403) {
      throw new Error("ページを開き直してから再試行してください。");
    }
    throw new Error(
      path === "list"
        ? "訂正提案を読み込めませんでした。"
        : path === "preview"
          ? "変更内容を確認できませんでした。"
          : "適用結果を取得できませんでした。一覧を更新して確認してください。",
    );
  }
  return response.json() as Promise<unknown>;
}

export async function listCorrectionProposals(
  householdId: string,
  after: string | null,
  signal?: AbortSignal,
) {
  return page.parse(
    await request(
      "list",
      { household_id: householdId, limit: CORRECTION_BATCH_LIMIT, ...(after ? { after } : {}) },
      signal,
    ),
  );
}

export async function previewCorrectionProposals(householdId: string, proposalIds: string[]) {
  return preview.parse(
    await request("preview", { household_id: householdId, proposal_ids: proposalIds }),
  );
}

export async function applyCorrectionProposals(
  householdId: string,
  proposalIds: string[],
  previewId: string,
) {
  return preview.parse(
    await request("apply", {
      household_id: householdId,
      proposal_ids: proposalIds,
      preview_id: previewId,
    }),
  );
}

export async function withdrawCorrectionProposal(
  householdId: string,
  proposal: Pick<CorrectionProposal, "id" | "base_revision" | "current_revision">,
) {
  const withdrawn = z.object({ proposal_id: z.string(), status: z.literal("withdrawn") }).parse(
    await request("withdraw", {
      household_id: householdId,
      proposal_id: proposal.id,
      expected_base_revision: proposal.base_revision,
      expected_current_revision: proposal.current_revision,
      confirmed: true,
    }),
  );
  if (withdrawn.proposal_id !== proposal.id)
    throw new Error("取り下げた提案を確認できませんでした。");
}

export type DraftTimeCorrection = {
  purchaseId: string;
  expectedRevision: number;
  occurredAt: string;
};

const preparedTimes = z.object({
  proposals: z.array(z.object({ purchase_id: z.string(), proposal_id: z.string() })),
});

export async function draftTimeCorrections(payload: {
  householdId: string;
  idempotencyKey: string;
  reason: string;
  corrections: DraftTimeCorrection[];
}) {
  return preparedTimes.parse(await request("draft-times", payload)).proposals;
}

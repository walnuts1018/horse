import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bot } from "lucide-react";
import { useRef, useState } from "react";

import type { Household } from "../../../shared/api";

import { errorMessage } from "../../../shared/lib";
import { InlineError, LoadingState } from "../../../shared/ui";
import { readMcpReviewPermissions, setMcpReviewPermission } from "../api/mcp-review-permissions";

import styles from "./settings-page.module.css";

export function ManageMcpReviewPermissions({
  householdId,
  members,
  enabled,
}: {
  householdId: string;
  members: Household["members"];
  enabled: boolean;
}) {
  const queryKey = ["mcp-review-permissions", householdId] as const;
  const query = useQuery({
    queryKey,
    queryFn: () => readMcpReviewPermissions(householdId),
    enabled,
  });
  const queryClient = useQueryClient();
  const permissions = query.data ? new Set(query.data) : null;
  const [saveError, setSaveError] = useState("");
  const error = saveError || (query.error ? errorMessage(query.error) : "");
  const [saving, setSaving] = useState(false);
  const pending = useRef(false);

  const toggle = async (memberId: string) => {
    if (!permissions || pending.current) return;
    const next = !permissions.has(memberId);
    pending.current = true;
    setSaving(true);
    setSaveError("");
    try {
      const saved = await setMcpReviewPermission({ householdId, memberId, enabled: next });
      queryClient.setQueryData<string[]>(queryKey, (previous = []) => {
        const updated = new Set(previous);
        if (saved) updated.add(memberId);
        else updated.delete(memberId);
        return [...updated];
      });
      await queryClient.invalidateQueries({ queryKey });
    } catch (reason) {
      setSaveError(errorMessage(reason));
    } finally {
      pending.current = false;
      setSaving(false);
    }
  };

  return (
    <section className={`panel ${styles.settingsSection}`}>
      <div className={`panel-heading ${styles.panelHeading}`}>
        <h2>AIアプリからの確認</h2>
      </div>
      {error && <InlineError message={error} />}
      {!permissions &&
        (error ? (
          <button type="button" className="text-button" onClick={() => void query.refetch()}>
            再試行
          </button>
        ) : (
          <LoadingState label="確認権限を読み込んでいます" compact />
        ))}
      {permissions && (
        <div className={styles.settingsRows} aria-busy={saving}>
          {members.map((member) => (
            <div className={styles.settingRow} key={member.id}>
              <Bot size={18} aria-hidden="true" />
              <div>
                <b>{member.displayName}</b>
              </div>
              <button
                aria-label={`${member.displayName}のAIアプリからの確認`}
                aria-checked={permissions.has(member.id)}
                className="button button-soft"
                disabled={saving}
                role="switch"
                type="button"
                onClick={() => void toggle(member.id)}
              >
                {permissions.has(member.id) ? "許可" : "未許可"}
              </button>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

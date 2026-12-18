import { Check, Plus, Wallet } from "lucide-react";

import type { useAccountSettings } from "../model/account-settings";

import {
  isPersonalPool,
  isSharedPool,
  type AccountBalance,
  type Household,
} from "../../../shared/api";
import { isOneOf } from "../../../shared/lib/guard";
import { maximumOpeningBalanceYen } from "../model/account-settings";
import { EditAccountName } from "./edit-account-name";

import styles from "./settings-page.module.css";

const yen = (amount: number) =>
  new Intl.NumberFormat("ja-JP", {
    style: "currency",
    currency: "JPY",
    maximumFractionDigits: 0,
  }).format(amount);

export function ManageAccountSettings({
  household,
  balances,
  hidden,
  model,
}: {
  household: Household;
  balances: AccountBalance[];
  hidden: boolean;
  model: ReturnType<typeof useAccountSettings>;
}) {
  const balancesByAccount = new Map(
    balances.map(({ accountId, balanceYen }) => [accountId, balanceYen]),
  );
  return (
    <>
      <section
        className={`panel ${styles.settingsSection}`}
        hidden={hidden}
        id="payment-source-settings"
        style={{ scrollMarginTop: 80 }}
      >
        <div className={`panel-heading ${styles.panelHeading}`}>
          <div>
            <h2>決済元</h2>
          </div>
          <span className="count-badge">{household.accounts.length}</span>
        </div>
        <div className={styles.settingsRows}>
          {household.accounts.map((account) => {
            const balance = balancesByAccount.get(account.id);
            const pool = household.pools.find(({ id }) => id === account.poolId);
            const paymentLabel = pool
              ? model.paymentPools.some(({ id }) => id === pool.id)
                ? pool.name
                : `${pool.name}(要精算設定)`
              : "買い物の支払いに使用不可";
            return (
              <div className={styles.accountSettingsEntry} key={account.id}>
                <div className={styles.settingRow}>
                  <div className={styles.accountAvatar}>
                    <Wallet size={16} />
                  </div>
                  <div>
                    <b>{account.name}</b>
                    <small>
                      {paymentLabel} ·{" "}
                      {(
                        { BANK: "銀行", CASH: "現金", CARD: "カード", OTHER: "その他" } as Record<
                          string,
                          string
                        >
                      )[account.kind] ?? account.kind}
                      {balance !== undefined && ` · 残高 ${yen(balance)}`}
                    </small>
                  </div>
                </div>
                <EditAccountName
                  account={account}
                  pending={model.pending}
                  rename={model.saveAccountName}
                  clean={model.clearAccountNameDraft}
                />
                {account.kind === "CARD" && (
                  <form
                    className={`inline-create ${styles.cardLast4Form}`}
                    data-unsaved-id={`card-last4:${account.id}`}
                    onSubmit={(event) => void model.saveCardLast4(event, account.id)}
                  >
                    <label>
                      末尾4桁
                      <input
                        autoComplete="off"
                        inputMode="numeric"
                        maxLength={4}
                        pattern="[0-9]{4}"
                        value={model.cardLast4Drafts[account.id] ?? ""}
                        onChange={(event) =>
                          model.setCardLast4Drafts((current) => ({
                            ...current,
                            [account.id]: event.target.value.replace(/\D/g, "").slice(0, 4),
                          }))
                        }
                      />
                    </label>
                    <button type="submit" className="button button-soft" disabled={model.pending}>
                      保存
                    </button>
                  </form>
                )}
              </div>
            );
          })}
        </div>
        <form
          className={styles.accountForm}
          data-unsaved-id="create-account"
          onSubmit={model.addAccount}
        >
          <label className={styles.fullField}>
            口座・カード名
            <input
              value={model.accountName}
              onChange={(event) => model.setAccountName(event.target.value)}
              required
            />
          </label>
          <label>
            種類
            <select
              aria-label="決済元の種類"
              value={model.accountKind}
              onChange={(event) => {
                const kind = event.target.value;
                if (isOneOf(kind, ["BANK", "CASH", "CARD", "OTHER"])) model.setAccountKind(kind);
              }}
            >
              <option value="BANK">銀行</option>
              <option value="CASH">現金</option>
              <option value="CARD">カード</option>
              <option value="OTHER">その他</option>
            </select>
          </label>
          {model.accountKind === "CARD" && (
            <label>
              カード末尾4桁
              <input
                autoComplete="off"
                inputMode="numeric"
                maxLength={4}
                pattern="[0-9]{4}"
                value={model.accountCardLast4}
                onChange={(event) =>
                  model.setAccountCardLast4Draft(event.target.value.replace(/\D/g, "").slice(0, 4))
                }
              />
            </label>
          )}
          {model.accountKind !== "CARD" && (
            <label>
              用途
              <select
                aria-label="決済元の用途"
                value={model.useForPurchases ? "purchase" : "account"}
                onChange={(event) => model.setPurchaseAccount(event.target.value === "purchase")}
              >
                <option value="purchase">買い物の支払いに使う</option>
                <option value="account">入金・移動のみに使う</option>
              </select>
            </label>
          )}
          {model.useForPurchases &&
            (model.paymentPools.length ? (
              <label>
                紐づくプール
                <select
                  aria-label="紐づくプール"
                  value={model.accountPool}
                  required
                  disabled={model.paymentPools.length === 1}
                  onChange={(event) => model.setAccountPool(event.target.value)}
                >
                  {model.paymentPools.length > 1 && <option value="">選択</option>}
                  {model.paymentPools.map((pool) => (
                    <option key={pool.id} value={pool.id}>
                      {pool.name}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <div className={styles.fullField}>
                <a className={`button button-soft ${styles.formSubmit}`} href="#pool-settings">
                  {household.pools.length ? "プールの精算設定へ" : "プールを追加"}
                </a>
              </div>
            ))}
          <label>
            初期残高(円)
            <input
              type="number"
              inputMode="numeric"
              min={0}
              max={maximumOpeningBalanceYen}
              step={1}
              aria-invalid={model.openingBalanceInvalid}
              aria-describedby={model.openingBalanceInvalid ? "opening-balance-error" : undefined}
              value={model.openingBalanceYen}
              onChange={(event) => model.setOpeningBalanceYen(event.target.value)}
            />
            {model.openingBalanceInvalid && (
              <small className="inline-error" id="opening-balance-error">
                0円以上、{yen(maximumOpeningBalanceYen)}以下の整数を入力してください
              </small>
            )}
          </label>
          {model.hasOpeningBalance && (
            <label>
              初期残高の基準日
              <input
                type="date"
                value={model.openingBalanceAt}
                onChange={(event) => model.setOpeningBalanceAt(event.target.value)}
                required
              />
            </label>
          )}
          <button
            type="submit"
            className={`button ${styles.formSubmit}`}
            disabled={model.pending || !model.canAddAccount}
          >
            <Plus size={15} />
            決済元を追加
          </button>
        </form>
      </section>
      <section
        className={`panel ${styles.settingsSection}`}
        hidden={hidden}
        id="pool-settings"
        style={{ scrollMarginTop: 80 }}
      >
        <div className={`panel-heading ${styles.panelHeading}`}>
          <div>
            <h2>マネープール</h2>
          </div>
          <span className="count-badge">{household.pools.length}</span>
        </div>
        <div className={styles.settingsRows}>
          {household.pools.map((pool) => (
            <div className={styles.poolFundingCard} key={pool.id}>
              <div className={styles.settingRow}>
                <div className={`pool-avatar ${styles.poolAvatar}`}>{pool.name.slice(0, 1)}</div>
                <div>
                  <b>{pool.name}</b>
                  <small>
                    {isSharedPool(pool) ? "共用" : "個人"} · 品目負担の標準比{" "}
                    {pool.defaultShareWeight}
                  </small>
                </div>
                {pool.__typename === "UnconfiguredPersonalPool" ||
                pool.__typename === "UnconfiguredSharedPool" ? (
                  <span className="period-chip">設定が必要</span>
                ) : null}
              </div>
              <form
                className={styles.poolFundingForm}
                data-unsaved-id={`pool-funding:${pool.id}`}
                onSubmit={(event) => void model.saveFundingRule(event, pool.id)}
              >
                {isPersonalPool(pool) ? (
                  <label>
                    所有者
                    <select
                      required
                      value={model.fundingDrafts[pool.id]?.ownerMemberId ?? ""}
                      onChange={(event) =>
                        model.updateFundingDraft(pool.id, { ownerMemberId: event.target.value })
                      }
                    >
                      <option value="">メンバーを選択</option>
                      {household.members.map((member) => (
                        <option key={member.id} value={member.id}>
                          {member.displayName}
                        </option>
                      ))}
                    </select>
                  </label>
                ) : (
                  <>
                    <label>
                      精算方法
                      <select
                        value={model.fundingDrafts[pool.id]?.policy ?? "BALANCE_TO_STANDARD"}
                        onChange={(event) => {
                          const policy = event.target.value;
                          if (!isOneOf(policy, ["BALANCE_TO_STANDARD", "REIMBURSE_PERSONAL"]))
                            return;
                          model.updateFundingDraft(pool.id, { policy });
                        }}
                      >
                        <option value="BALANCE_TO_STANDARD">負担割合の平準化</option>
                        <option value="REIMBURSE_PERSONAL">予算外支出の補填</option>
                      </select>
                    </label>
                    <div className={styles.poolFundingShares}>
                      {household.members.map((member) => (
                        <label key={member.id}>
                          <span>{member.displayName}</span>
                          <div className="number-field">
                            <input
                              aria-describedby={
                                model.fundingRuleErrors[pool.id]
                                  ? `pool-funding-error-${pool.id}`
                                  : undefined
                              }
                              aria-invalid={Boolean(model.fundingRuleErrors[pool.id])}
                              inputMode="numeric"
                              value={model.fundingDrafts[pool.id]?.weights[member.id] ?? ""}
                              onChange={(event) =>
                                model.setFundingShareWeight(
                                  pool.id,
                                  member.id,
                                  event.target.value.replace(/\D/g, ""),
                                )
                              }
                            />
                            <small>比</small>
                          </div>
                        </label>
                      ))}
                    </div>
                    {model.fundingRuleErrors[pool.id] && (
                      <div
                        id={`pool-funding-error-${pool.id}`}
                        className="inline-error"
                        role="alert"
                      >
                        <span aria-hidden="true">!</span>
                        {model.fundingRuleErrors[pool.id]}
                      </div>
                    )}
                  </>
                )}
                <button type="submit" className="button button-soft" disabled={model.pending}>
                  <Check size={15} />
                  精算設定を保存
                </button>
              </form>
            </div>
          ))}
        </div>
        <form className="inline-create" data-unsaved-id="create-pool" onSubmit={model.addPool}>
          <input
            aria-label="プール名"
            value={model.poolName}
            onChange={(event) => model.setPoolName(event.target.value)}
            placeholder="プール名"
            required
          />
          <select
            aria-label="プール種別"
            value={model.poolKind}
            onChange={(event) => {
              const kind = event.target.value;
              if (isOneOf(kind, ["PERSONAL", "SHARED"])) model.setPoolKind(kind);
            }}
          >
            <option value="PERSONAL">個人</option>
            <option value="SHARED">共用</option>
          </select>
          <button type="submit" className="button button-soft" disabled={model.pending}>
            <Plus size={15} />
            追加
          </button>
        </form>
      </section>
    </>
  );
}

import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { graphql } from "react-relay";

import {
  commitGraphQLMutationResult,
  householdMemberId,
  type CreatePurchasePaymentAccountMutation,
  type CreatePurchasePaymentPoolMutation,
  type ConfigurePurchasePaymentPoolMutation,
  type Household,
} from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { InlineError } from "../../../shared/ui";

import styles from "./edit-purchase-payments.module.css";

const mutation = graphql`
  mutation CreatePurchasePaymentAccountMutation($input: CreateAccountInput!) {
    createAccount(input: $input) {
      __typename
      ... on CreateAccountSuccess {
        result {
          id
          name
          kind
          cardLast4
          poolId
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

const createPersonalPaymentPool = graphql`
  mutation CreatePurchasePaymentPoolMutation($input: CreatePoolInput!) {
    createPool(input: $input) {
      __typename
      ... on CreatePoolSuccess {
        result {
          id
          name
          fundingRuleVersion
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

const configurePersonalPaymentPool = graphql`
  mutation ConfigurePurchasePaymentPoolMutation($input: SetPoolFundingRuleInput!) {
    setPoolFundingRule(input: $input) {
      __typename
      ... on SetPoolFundingRuleSuccess {
        result {
          id
          name
          fundingRuleVersion
          defaultShareWeight
        }
      }
      ... on MutationError {
        code
        message
      }
    }
  }
`;

type PurchaseAccount = Household["accounts"][number];
type PurchasePool = Household["pools"][number];

const accountKinds = [
  ["CASH", "現金"],
  ["BANK", "銀行口座"],
  ["CARD", "カード"],
  ["OTHER", "その他"],
] as const;

export function RegisterPurchasePaymentAccount({
  household,
  memberId,
  onCreated,
}: {
  household: Household;
  memberId: string;
  onCreated: (account: PurchaseAccount, pool?: PurchasePool) => void;
}) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<(typeof accountKinds)[number][0]>("CASH");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [poolId, setPoolId] = useState("");
  const pools = household.pools.filter((pool) => pool.fundingRuleVersion > 0);
  const ownerId = householdMemberId(memberId);
  const isOwner = household.members.some(({ id, role }) => id === ownerId && role === "OWNER");
  const canSetUpInitialPool = household.pools.length === 0 && isOwner;
  const selectedPoolId = pools.length === 1 ? (pools[0]?.id ?? "") : poolId;
  const canRegister =
    !!name.trim() && (canSetUpInitialPool || pools.some((pool) => pool.id === selectedPoolId));
  const pendingPersonalPool = useRef<
    { id: string; name: string; fundingRuleVersion: number } | undefined
  >(undefined);
  const configuredPersonalPool = useRef<PurchasePool | undefined>(undefined);

  const submitting = useRef(false);
  const nameInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) nameInput.current?.focus();
  }, [open]);

  const register = async () => {
    if (!canRegister || submitting.current) return;
    submitting.current = true;
    setPending(true);
    setError("");
    try {
      let fundingPoolId = selectedPoolId;
      if (canSetUpInitialPool) {
        if (!configuredPersonalPool.current) {
          pendingPersonalPool.current ??= await commitGraphQLMutationResult<
            CreatePurchasePaymentPoolMutation,
            NonNullable<CreatePurchasePaymentPoolMutation["response"]["createPool"]["result"]>
          >(
            createPersonalPaymentPool,
            { input: { householdId: household.id, name: "自分の支払い", kind: "PERSONAL" } },
            (response) => response.createPool,
            "CreatePoolSuccess",
            "負担先を登録できませんでした",
          );
          const pool = pendingPersonalPool.current;
          const configured = await commitGraphQLMutationResult<
            ConfigurePurchasePaymentPoolMutation,
            NonNullable<
              ConfigurePurchasePaymentPoolMutation["response"]["setPoolFundingRule"]["result"]
            >
          >(
            configurePersonalPaymentPool,
            {
              input: {
                householdId: household.id,
                poolId: pool.id,
                expectedVersion: pool.fundingRuleVersion,
                configuration: { personal: { ownerMemberId: ownerId } },
              },
            },
            (response) => response.setPoolFundingRule,
            "SetPoolFundingRuleSuccess",
            "負担先を登録できませんでした",
          );
          configuredPersonalPool.current = {
            __typename: "PersonalPool",
            id: configured.id,
            name: configured.name,
            fundingRuleVersion: configured.fundingRuleVersion,
            defaultShareWeight: configured.defaultShareWeight,
            ownerMemberId: ownerId,
            fundingShares: [],
          };
        }
        fundingPoolId = configuredPersonalPool.current.id;
      }
      const input = { householdId: household.id, name: name.trim(), kind, poolId: fundingPoolId };
      const account = await commitGraphQLMutationResult<
        CreatePurchasePaymentAccountMutation,
        NonNullable<CreatePurchasePaymentAccountMutation["response"]["createAccount"]["result"]>
      >(
        mutation,
        { input },
        (response) => response.createAccount,
        "CreateAccountSuccess",
        "支払い方法を登録できませんでした",
      );
      onCreated(account, configuredPersonalPool.current);
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      submitting.current = false;
      setPending(false);
    }
  };

  if (!canSetUpInitialPool && !pools.length)
    return isOwner ? (
      <Link
        className="button button-soft"
        to="/households/$householdId/settings"
        params={{ householdId: household.id }}
        search={{ tab: "accounts" }}
        hash="pool-settings"
        target="_blank"
        rel="noopener"
      >
        負担先を設定
      </Link>
    ) : (
      <InlineError message="家計簿の管理者に負担先の設定を依頼してください" />
    );

  if (!open)
    return (
      <button className="button button-primary" type="button" onClick={() => setOpen(true)}>
        <Plus size={16} aria-hidden="true" />
        支払い方法を登録
      </button>
    );

  return (
    <div className={styles.register}>
      <label>
        <span>名前</span>
        <input
          ref={nameInput}
          value={name}
          placeholder="財布、銀行口座など"
          disabled={pending}
          onChange={(event) => setName(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
            event.preventDefault();
            void register();
          }}
        />
      </label>
      <label>
        <span>種類</span>
        <select
          value={kind}
          disabled={pending}
          onChange={(event) => {
            const next = accountKinds.find(([value]) => value === event.target.value);
            if (next) setKind(next[0]);
          }}
        >
          {accountKinds.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {pools.length > 1 && (
        <label>
          <span>負担先</span>
          <select
            value={selectedPoolId}
            disabled={pending}
            onChange={(event) => setPoolId(event.target.value)}
          >
            <option value="">負担先を選択</option>
            {pools.map((pool) => (
              <option key={pool.id} value={pool.id}>
                {pool.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {error && <InlineError message={error} />}
      <div className={styles.registerActions}>
        <button
          className="button button-soft"
          type="button"
          disabled={pending}
          onClick={() => setOpen(false)}
        >
          取消
        </button>
        <button
          className="button button-primary"
          type="button"
          disabled={pending || !canRegister}
          onClick={() => void register()}
        >
          {pending ? "登録中" : "登録"}
        </button>
      </div>
    </div>
  );
}

// horse-offline-generation: v16
const scopeStorageKey = "horse:offline-draft-scope:v1";
const databaseName = "horse-browser-data";
const databaseVersion = 4;
const draftsStore = "purchase-drafts-v3";
const outboxStore = "purchase-outbox-v3";
const outboxChangeEvent = "horse:purchase-outbox-change";

function namedIds(values) {
  return Array.isArray(values)
    ? values.filter(
        (entry) => typeof entry?.id === "string" && entry.id && typeof entry.name === "string",
      )
    : [];
}

function readScope() {
  try {
    const value = JSON.parse(localStorage.getItem(scopeStorageKey) ?? "null");
    if (
      value?.version !== 1 ||
      typeof value.memberId !== "string" ||
      !value.memberId.trim() ||
      value.memberId !== value.memberId.trim() ||
      value.memberId.length > 200 ||
      typeof value.householdId !== "string" ||
      !value.householdId.trim() ||
      value.householdId !== value.householdId.trim() ||
      value.householdId.length > 200
    )
      return undefined;
    return {
      memberId: value.memberId,
      householdId: value.householdId,
      accounts: namedIds(value.accounts),
      members: namedIds(value.members),
    };
  } catch {
    return undefined;
  }
}

function householdForDraftPath(pathname) {
  const match = /^\/households\/([^/]+)\/new\/?$/.exec(pathname);
  if (!match) return undefined;
  try {
    return decodeURIComponent(match[1]);
  } catch {
    return undefined;
  }
}

function canLinkToDraft(pathname, householdId) {
  if (pathname === "/") return true;
  const match = /^\/households\/([^/]+)(?:\/|$)/.exec(pathname);
  if (!match) return false;
  try {
    return decodeURIComponent(match[1]) === householdId;
  } catch {
    return false;
  }
}

function scopesMatch(expected, current) {
  return current?.memberId === expected.memberId && current.householdId === expected.householdId;
}

function mayReplaceDraft(observed, persisted, storageKey) {
  return (
    isPurchaseDraft(persisted, storageKey) && JSON.stringify(persisted) === JSON.stringify(observed)
  );
}

function matchesObservedDraft(observed, persisted, storageKey) {
  if (observed === undefined) return persisted === undefined;
  if (observed?.cleared === true) {
    return persisted?.cleared === true && JSON.stringify(persisted) === JSON.stringify(observed);
  }
  return mayReplaceDraft(observed, persisted, storageKey);
}

// アプリ本体と同じくAsia/Tokyoの壁時計で日時入力を扱う。ブラウザのタイムゾーンで変換すると送信日時がずれる。
function tokyoDateTimeLocal(date = new Date()) {
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en", {
      timeZone: "Asia/Tokyo",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(date)
      .map((part) => [part.type, part.value]),
  );
  return `${parts.year}-${parts.month}-${parts.day}T${parts.hour}:${parts.minute}:${parts.second}`;
}

function parseTokyoDateTimeLocal(value) {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?$/.test(value)) return undefined;
  const withSeconds = value.length === 16 ? `${value}:00` : value;
  const date = new Date(`${withSeconds}+09:00`);
  return Number.isNaN(date.getTime()) ? undefined : date;
}

function countOutboxStatuses(entries) {
  return entries.reduce(
    (counts, { status }) => {
      if (status === "PENDING") counts.pending += 1;
      else if (status === "FAILED") counts.failed += 1;
      return counts;
    },
    { pending: 0, failed: 0 },
  );
}

function outboxStatusLabel({ pending, failed }) {
  if (!pending && !failed) return "";
  if (!failed) return `送信待ち ${pending}件`;
  if (!pending) return `送信失敗 ${failed}件`;
  return `送信待ち ${pending}件（送信失敗 ${failed}件）`;
}

function emptyDraft(storageKey) {
  return {
    storageKey,
    merchant: "",
    occurredAt: tokyoDateTimeLocal().slice(0, 10),
    recording: {},
    itemName: "",
    itemAmount: "",
    categoryId: "",
    items: [],
  };
}

function usesRecording(draft) {
  return (
    Boolean(draft.recording) ||
    !(
      draft.paymentAccountId ||
      draft.paymentAllocations?.some(({ paymentAccountId }) => paymentAccountId) ||
      draft.paymentAmountManuallyEdited === true ||
      draft.items.some(({ allocations }) => allocations?.length)
    )
  );
}

function recordingInputIsAllowed(recording, scope) {
  const payer = recording?.payer ?? { kind: "UNKNOWN" };
  return payer.kind === "MEMBER"
    ? scope.members?.some(({ id }) => id === payer.memberId)
    : payer.kind === "SHARED" || payer.kind === "UNKNOWN";
}

function recordingInput(recording, scope) {
  const payer = recording?.payer ?? { kind: "UNKNOWN" };
  if (!recordingInputIsAllowed(recording, scope)) {
    throw new Error("支払い元を選び直してください。");
  }
  return {
    payer,
    paymentIdentifier: recording?.paymentIdentifier?.trim() || undefined,
    memberAllocations: recordedWeights(recording?.memberAllocations, scope),
  };
}

function recordedWeights(weights, scope) {
  const positive = weights?.filter(({ weight }) => weight > 0);
  if (
    (weights?.length && !positive?.length) ||
    positive?.some(({ memberId }) => !scope.members?.some(({ id }) => id === memberId))
  ) {
    throw new Error("メンバーと負担の割合をオンラインで確認してください。");
  }
  return positive?.length ? positive : undefined;
}

function parseItemAmount(input, recorded) {
  const amount = input.normalize("NFKC").trim().replace(/^−/, "-");
  if (!/^-?(?:\d+|\d{1,3}(?:,\d{3})+)$/.test(amount)) return undefined;
  const yen = Number(amount.replaceAll(",", ""));
  if (!Number.isSafeInteger(yen) || Math.abs(yen) > 1_000_000_000_000) return undefined;
  return recorded || yen >= 1 ? yen : undefined;
}

function invalidItemField(row, recorded) {
  const name = row.name.trim();
  if (!name || Array.from(name).length > 240) return "name";
  return parseItemAmount(row.amount, recorded) === undefined ? "amount" : undefined;
}

function draftItemRows(draft) {
  if (!draft.itemName.trim() && !draft.itemAmount.trim()) return draft.items;
  return [
    ...draft.items,
    {
      name: draft.itemName,
      amount: draft.itemAmount,
      categoryId: draft.categoryId,
      productVariantId: draft.selectedProductVariantId,
      allocations: [],
    },
  ];
}

function sumItemAmounts(rows, amount) {
  const total = rows.reduce((sum, row) => sum + amount(row), 0);
  return Number.isSafeInteger(total) && Math.abs(total) <= 1_000_000_000_000 ? total : null;
}

function purchaseInput(draft, scope, paymentAccountId, idempotencyKey) {
  const recorded = usesRecording(draft);
  if (!recorded && !scope.accounts.some(({ id }) => id === paymentAccountId))
    throw new Error("支払い元を選んでください。");
  const dateOnly = !draft.occurredAt.includes("T");
  const date = parseTokyoDateTimeLocal(dateOnly ? `${draft.occurredAt}T00:00` : draft.occurredAt);
  if (!date || tokyoDateTimeLocal(date).slice(0, draft.occurredAt.length) !== draft.occurredAt) {
    throw new Error("購入日を確認してください。");
  }
  const rows = draftItemRows(draft);
  if (!rows.length) throw new Error("品目を入力してください。");
  const items = rows.map((row) => {
    const name = row.name.trim();
    const amountYen = parseItemAmount(row.amount, recorded);
    if (amountYen === undefined || invalidItemField(row, recorded))
      throw new Error("品目名と金額を確認してください。");
    const allocations = row.allocations?.filter(({ weight }) => weight > 0);
    return {
      name,
      amountYen,
      categoryId: row.categoryId || null,
      productVariantId: row.productVariantId || null,
      memberAllocations: recorded ? recordedWeights(row.memberAllocations, scope) : undefined,
      allocations: recorded ? undefined : allocations?.length ? allocations : null,
    };
  });
  const amountYen = sumItemAmounts(items, (item) => item.amountYen);
  if (amountYen === null) {
    throw new Error("合計金額を確認してください。");
  }
  return {
    idempotencyKey,
    householdId: scope.householdId,
    occurredAt: date.toISOString(),
    datePrecision: dateOnly ? "DATE_ONLY" : "DATE_TIME",
    merchant: draft.merchant.trim(),
    origin: "MANUAL",
    ...(recorded
      ? { recording: recordingInput(draft.recording, scope) }
      : { paymentAllocations: [{ paymentAccountId, amountYen }] }),
    items,
  };
}

function requiresOnlineReview(draft) {
  return (
    (!usesRecording(draft) &&
      ((draft.paymentAllocations?.length ?? 0) > 1 ||
        draft.paymentAmountManuallyEdited === true)) ||
    draft.items.some(({ quantity }) => quantity)
  );
}

function openExistingDatabase() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(databaseName);
    request.onupgradeneeded = () => request.transaction?.abort();
    request.onerror = () => resolve(undefined);
    request.onsuccess = () => {
      const database = request.result;
      if (
        database.version !== databaseVersion ||
        !database.objectStoreNames.contains(draftsStore) ||
        !database.objectStoreNames.contains(outboxStore)
      ) {
        database.close();
        resolve(undefined);
        return;
      }
      resolve(database);
    };
    request.onblocked = () => {
      request.transaction?.abort();
      reject(new Error("データベースを開けません"));
    };
  });
}

function isPurchaseDraft(value, storageKey) {
  return (
    Boolean(value) &&
    value.storageKey === storageKey &&
    value.cleared !== true &&
    typeof value.merchant === "string" &&
    typeof value.occurredAt === "string" &&
    typeof value.itemName === "string" &&
    typeof value.itemAmount === "string" &&
    typeof value.categoryId === "string" &&
    Array.isArray(value.items)
  );
}

function addInput(parent, labelText, name, value, type = "text", inputMode) {
  const label = document.createElement("label");
  label.append(document.createTextNode(labelText));
  const input = document.createElement("input");
  input.name = name;
  input.value = typeof value === "string" ? value : "";
  input.type = type;
  if (inputMode) input.inputMode = inputMode;
  label.append(input);
  parent.append(label);
  return input;
}

function addAmountSignButton(input) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "secondary offline-amount-sign";
  button.setAttribute("aria-label", "金額の正負を切り替える");
  button.textContent = "±";
  const label = input.closest("label");
  const field = document.createElement("div");
  field.className = "offline-field";
  const controls = document.createElement("div");
  controls.className = "offline-amount-control";
  input.id = `offline-${input.name}`;
  label.htmlFor = input.id;
  label.replaceWith(field);
  controls.append(button, input);
  field.append(label, controls);
  button.addEventListener("click", () => {
    const text = input.value.trimStart().normalize("NFKC").replace(/^−/, "-");
    input.value = text.startsWith("-") ? text.slice(1) : `-${text}`;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.focus();
  });
}

function showMessage(title, message) {
  document.querySelector("#offline-title").textContent = title;
  document.querySelector("#offline-message").textContent = message;
}

function connectReturnLink() {
  const retry = document.querySelector("#return-online");
  const connection = document.querySelector("#offline-connection");
  retry.addEventListener("click", () => location.reload());
  const update = () => {
    retry.toggleAttribute("data-offline", !navigator.onLine);
    retry.textContent = navigator.onLine ? "アプリに戻る" : "再試行";
    connection.textContent = navigator.onLine ? "" : "オフライン";
  };
  window.addEventListener("online", update);
  window.addEventListener("offline", update);
  update();
}

async function start() {
  connectReturnLink();
  const scope = readScope();
  const requestedHouseholdId = householdForDraftPath(location.pathname);
  const offlineEditor = document.querySelector("#offline-editor");
  const openDraft = document.querySelector("#open-draft");
  const form = document.querySelector("#draft-form");
  const queueButton = document.querySelector("#queue-purchase");
  const returnOnline = document.querySelector("#return-online");
  const nextPurchase = document.querySelector("#next-purchase");
  const outboxStatus = document.querySelector("#outbox-status");
  let active = true;
  let saveTimer;
  let activeWrite;
  let hasUnsavedChanges = false;
  function hideDraft(title, message) {
    const restoreFocus = offlineEditor.contains(document.activeElement);
    active = false;
    hasUnsavedChanges = false;
    if (saveTimer !== undefined) window.clearTimeout(saveTimer);
    saveTimer = undefined;
    if (activeWrite) {
      try {
        activeWrite.abort();
      } catch {
        // 完了済みのトランザクションは中断できない。
      }
    }
    offlineEditor.hidden = true;
    openDraft.hidden = true;
    form.hidden = true;
    nextPurchase.hidden = true;
    outboxStatus.textContent = "";
    form.reset();
    document.querySelector("#draft-items").replaceChildren();
    showMessage(title, message);
    if (restoreFocus) returnOnline.focus();
  }

  document.querySelector("#offline-logout").addEventListener("click", () => {
    try {
      localStorage.removeItem(scopeStorageKey);
    } catch {
      showMessage("下書きを隠せませんでした", "");
      return;
    }
    hideDraft("下書きを隠しました", "端末内の下書きは削除されていません。");
  });
  if (!scope) {
    showMessage("家計簿", "");
    return;
  }

  const target = `/households/${encodeURIComponent(scope.householdId)}/new`;
  nextPurchase.href = target;
  window.addEventListener("storage", (event) => {
    if ((event.key === scopeStorageKey || event.key === null) && !scopesMatch(scope, readScope())) {
      hideDraft("下書きを閉じました", "端末で使用中の家計簿やアカウントが変わりました。");
    }
  });
  if (requestedHouseholdId !== scope.householdId) {
    if (
      requestedHouseholdId === undefined &&
      canLinkToDraft(location.pathname, scope.householdId)
    ) {
      openDraft.href = target;
      openDraft.hidden = false;
    }
    return;
  }

  showMessage("買い物", "");
  offlineEditor.hidden = false;
  try {
    if (typeof indexedDB === "undefined") throw new Error("IndexedDB is unavailable");
    const database = await openExistingDatabase();
    if (!database) {
      showMessage("下書きがありません", "");
      return;
    }
    const storageKey = JSON.stringify([scope.memberId, scope.householdId]);
    let draft;
    let outboxCounts;
    try {
      const transaction = database.transaction([draftsStore, outboxStore], "readonly");
      const pending = transaction
        .objectStore(outboxStore)
        .index("memberHousehold")
        .getAll([scope.memberId, scope.householdId]);
      const queued = new Promise((resolve, reject) => {
        pending.onsuccess = () => resolve(countOutboxStatuses(pending.result));
        pending.onerror = () => reject(pending.error);
      });
      const stored = new Promise((resolve, reject) => {
        const request = transaction.objectStore(draftsStore).get(storageKey);
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      const done = new Promise((resolve, reject) => {
        transaction.oncomplete = resolve;
        transaction.onerror = () => reject(transaction.error);
        transaction.onabort = () => reject(transaction.error);
      });
      [draft, outboxCounts] = await Promise.all([stored, queued, done]);
    } finally {
      database.close();
    }
    if (!active || !scopesMatch(scope, readScope())) return;
    const updateOutboxStatus = () => {
      outboxStatus.textContent = outboxStatusLabel(outboxCounts);
      outboxStatus.toggleAttribute("data-failed", outboxCounts.failed > 0);
    };
    updateOutboxStatus();

    let currentDraft = isPurchaseDraft(draft, storageKey)
      ? structuredClone(draft)
      : emptyDraft(storageKey);
    let lastSavedDraft = draft;
    let recoveryId;
    let editVersion = 0;
    let writeQueue = Promise.resolve();
    let submitting = false;
    const itemList = document.querySelector("#draft-items");
    const status = document.querySelector("#offline-status");
    function setStatus(message, error = false) {
      status.textContent = message;
      status.toggleAttribute("data-error", error);
    }
    const payment = form.elements.namedItem("paymentAccountId");
    const payer = form.elements.namedItem("payer");
    const recorded = usesRecording(currentDraft);
    const canQueuePurchase =
      (recorded || scope.accounts.length > 0) && !requiresOnlineReview(currentDraft);
    if (recorded) {
      payer.append(new Option("未確認", "UNKNOWN"), new Option("共用口座", "SHARED"));
      for (const { id, name } of scope.members) payer.append(new Option(name, `member:${id}`));
      const previous = currentDraft.recording?.payer;
      if (previous?.kind === "MEMBER") {
        const key = `member:${previous.memberId}`;
        if (!scope.members.some(({ id }) => id === previous.memberId)) {
          payer.append(new Option("利用できないメンバー", key));
        }
        payer.value = key;
      } else if (previous?.kind === "SHARED") {
        payer.value = "SHARED";
      }
      document.querySelector("#payer-field").hidden = false;
    } else if (canQueuePurchase) {
      payment.append(new Option("選択", ""));
      for (const { id, name } of scope.accounts) payment.append(new Option(name, id));
      const previousPayment =
        currentDraft.paymentAllocations?.[0]?.paymentAccountId ?? currentDraft.paymentAccountId;
      if (previousPayment) {
        if (!scope.accounts.some(({ id }) => id === previousPayment)) {
          payment.append(new Option("利用できない口座", previousPayment));
        }
        payment.value = previousPayment;
      } else if (scope.accounts.length === 1) {
        payment.value = scope.accounts[0].id;
      }
      document.querySelector("#payment-field").hidden = false;
    }
    queueButton.hidden = !canQueuePurchase;
    document.querySelector("#save-draft").classList.toggle("secondary", canQueuePurchase);
    const readEditedItems = () =>
      currentDraft.items.map((item, index) => ({
        ...item,
        name: form.elements.namedItem(`item-${index}-name`)?.value ?? item.name,
        amount: form.elements.namedItem(`item-${index}-amount`)?.value ?? item.amount,
      }));
    const renderItems = () => {
      itemList.replaceChildren();
      document.querySelector("#new-item-legend").textContent =
        `品目${currentDraft.items.length + 1}`;
      currentDraft.items.forEach((item, index) => {
        const fieldset = document.createElement("fieldset");
        const legend = document.createElement("legend");
        legend.textContent = `品目${index + 1}`;
        fieldset.append(legend);
        addInput(fieldset, "品目名", `item-${index}-name`, item.name);
        const amount = addInput(
          fieldset,
          "金額（円）",
          `item-${index}-amount`,
          item.amount,
          "text",
          "numeric",
        );
        if (recorded) addAmountSignButton(amount);
        const remove = document.createElement("button");
        remove.type = "button";
        remove.dataset.removeItem = String(index);
        remove.textContent = "削除";
        remove.setAttribute("aria-label", `品目 ${index + 1} を削除`);
        fieldset.append(remove);
        itemList.append(fieldset);
      });
    };

    form.elements.namedItem("merchant").value = currentDraft.merchant;
    const occurredAt = form.elements.namedItem("occurredAt");
    const includeTime = form.elements.namedItem("includeTime");
    includeTime.checked = currentDraft.occurredAt.includes("T");
    let time = currentDraft.occurredAt.slice(11, 16) || "00:00";
    // 時刻ピッカーが分までしか返さない環境でも、日付や時分の変更で秒が失われないよう別に入力する。
    const seconds = addInput(
      form,
      "秒（任意）",
      "occurredAtSeconds",
      currentDraft.occurredAt.slice(17),
      "text",
      "numeric",
    );
    const secondsField = seconds.closest("label");
    includeTime.closest("label").after(secondsField);
    seconds.maxLength = 2;
    seconds.pattern = "[0-5]?[0-9]";
    const writeDate = (date) => {
      document.querySelector("#offline-date-label").textContent = includeTime.checked
        ? "購入日時"
        : "購入日";
      occurredAt.type = includeTime.checked ? "datetime-local" : "date";
      occurredAt.value = includeTime.checked && date ? `${date}T${time}` : date;
      secondsField.hidden = !includeTime.checked;
      seconds.disabled = !includeTime.checked;
    };
    const readDate = () => {
      const value = occurredAt.value;
      if (!includeTime.checked || !value || !seconds.value) return value;
      return `${value}:${seconds.value.padStart(2, "0")}`;
    };
    writeDate(currentDraft.occurredAt.slice(0, 10));
    includeTime.addEventListener("input", () => {
      const date = occurredAt.value.slice(0, 10);
      if (occurredAt.type === "datetime-local") time = occurredAt.value.slice(11, 16) || time;
      writeDate(date);
    });
    const itemName = form.elements.namedItem("itemName");
    const itemAmount = form.elements.namedItem("itemAmount");
    itemName.value = currentDraft.itemName;
    itemName.enterKeyHint = "next";
    itemAmount.value = currentDraft.itemAmount;
    itemAmount.enterKeyHint = "done";
    if (recorded) addAmountSignButton(itemAmount);
    renderItems();
    form.hidden = false;
    openDraft.hidden = true;
    document.querySelector("#offline-message").textContent = canQueuePurchase
      ? ""
      : "確定はオンラインで行えます。";

    const readCurrentDraft = () => ({
      ...currentDraft,
      merchant: form.elements.namedItem("merchant").value,
      occurredAt: readDate(),
      itemName: form.elements.namedItem("itemName").value,
      itemAmount: form.elements.namedItem("itemAmount").value,
      items: readEditedItems(),
      ...(recorded && {
        recording: {
          ...currentDraft.recording,
          payer: payer.value.startsWith("member:")
            ? { kind: "MEMBER", memberId: payer.value.slice("member:".length) }
            : { kind: payer.value },
        },
      }),
      ...(!recorded &&
        canQueuePurchase && {
          paymentAccountId: undefined,
          paymentAllocations: payment.value
            ? [{ paymentAccountId: payment.value, amountYen: "" }]
            : [],
          paymentAutoTotal: true,
          paymentAmountManuallyEdited: false,
        }),
    });
    const totalValue = document.querySelector("#draft-total-value");
    const yenFormat = new Intl.NumberFormat("ja-JP");
    const updateTotal = () => {
      const rows = draftItemRows(readCurrentDraft());
      const complete = rows.length > 0 && rows.every((row) => !invalidItemField(row, recorded));
      const total = complete
        ? sumItemAmounts(rows, (row) => parseItemAmount(row.amount, recorded))
        : null;
      totalValue.parentElement.toggleAttribute("data-invalid", complete && total === null);
      totalValue.textContent =
        total === null ? (complete ? "上限超過" : "—") : `${yenFormat.format(total)}円`;
    };
    updateTotal();
    const persistCurrentDraft = () => {
      const nextDraft = readCurrentDraft();
      const version = editVersion;
      setStatus("保存中");
      const write = writeQueue.then(async () => {
        if (!active || !scopesMatch(scope, readScope())) return false;
        const writeDatabase = await openExistingDatabase();
        if (!writeDatabase) throw new Error("The local draft database is unavailable");
        try {
          if (!active || !scopesMatch(scope, readScope())) return false;
          const transaction = writeDatabase.transaction(draftsStore, "readwrite");
          activeWrite = transaction;
          let written = false;
          await new Promise((resolve, reject) => {
            transaction.oncomplete = resolve;
            transaction.onerror = () => reject(transaction.error);
            transaction.onabort = () => reject(transaction.error);
            const store = transaction.objectStore(draftsStore);
            const read = store.get(storageKey);
            read.onsuccess = () => {
              // 読み出しと保存を同じtransactionで行い、別のタブが転記済みにした下書きを復活させない。
              if (!active || !scopesMatch(scope, readScope())) return;
              if (!recoveryId && matchesObservedDraft(lastSavedDraft, read.result, storageKey)) {
                store.put(nextDraft);
                written = true;
                return;
              }
              recoveryId ??= crypto.randomUUID();
              const recoveryKey = `recovery:${storageKey}`;
              const readRecoveries = store.get(recoveryKey);
              readRecoveries.onsuccess = () => {
                if (!active || !scopesMatch(scope, readScope())) return;
                const previous = readRecoveries.result?.entries ?? [];
                store.put({
                  storageKey: recoveryKey,
                  entries: [
                    { id: recoveryId, draft: nextDraft, savedAt: Date.now() },
                    ...previous.filter((entry) => entry.id !== recoveryId),
                  ],
                });
                written = true;
              };
            };
          });
          if (!written) {
            hideDraft(
              "下書きを閉じました",
              "別の画面で下書きが変更されました。オンラインで開き直してください。",
            );
            return false;
          }
          // 保存後も画面では品目配列を編集するため、競合判定には編集前のコピーを保持する。
          lastSavedDraft = structuredClone(nextDraft);
          return true;
        } finally {
          activeWrite = undefined;
          writeDatabase.close();
        }
      });
      writeQueue = write.catch(() => {});
      return write
        .then((saved) => {
          if (!saved || !active || editVersion !== version) return false;
          currentDraft = nextDraft;
          hasUnsavedChanges = false;
          setStatus(recoveryId ? "別の下書きとして保存しました" : "保存しました");
          return true;
        })
        .catch(() => {
          if (active && editVersion === version) setStatus("保存できませんでした", true);
          return false;
        });
    };
    const scheduleSave = () => {
      if (!active) return;
      updateTotal();
      hasUnsavedChanges = true;
      editVersion += 1;
      setStatus("未保存の変更があります");
      if (saveTimer !== undefined) window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        saveTimer = undefined;
        void persistCurrentDraft();
      }, 450);
    };

    let invalidInput;
    let errorMessage;
    const clearItemError = () => {
      invalidInput?.removeAttribute("aria-invalid");
      invalidInput?.removeAttribute("aria-describedby");
      errorMessage?.remove();
      invalidInput = undefined;
      errorMessage = undefined;
    };
    const showItemError = (field, reason) => {
      clearItemError();
      invalidInput = field;
      errorMessage = document.createElement("small");
      errorMessage.className = "offline-field-error";
      errorMessage.id = "offline-validation";
      errorMessage.textContent =
        reason === "name"
          ? field.value.trim()
            ? "品目名は240文字まで入力できます。"
            : "品目名を入力してください。"
          : field.value.trim()
            ? "金額は円単位で入力してください。"
            : "金額を入力してください。";
      const fieldGroup = field.closest(".offline-field") ?? field.closest("label");
      fieldGroup.after(errorMessage);
      field.setAttribute("aria-invalid", "true");
      field.setAttribute("aria-describedby", errorMessage.id);
      field.focus();
    };

    const confirmPurchase = async () => {
      if (!canQueuePurchase || submitting || !active) return;
      const nextDraft = readCurrentDraft();
      const currentScope = readScope();
      if (!scopesMatch(scope, currentScope)) return;
      for (const [index, row] of nextDraft.items.entries()) {
        const problem = invalidItemField(row, recorded);
        if (!problem) continue;
        showItemError(form.elements.namedItem(`item-${index}-${problem}`), problem);
        return;
      }
      if (!nextDraft.items.length || nextDraft.itemName.trim() || nextDraft.itemAmount.trim()) {
        const problem = invalidItemField(
          { name: nextDraft.itemName, amount: nextDraft.itemAmount },
          recorded,
        );
        if (problem) {
          showItemError(problem === "name" ? itemName : itemAmount, problem);
          return;
        }
      }
      clearItemError();
      let input;
      try {
        input = purchaseInput(nextDraft, currentScope, payment.value, crypto.randomUUID());
      } catch (error) {
        const missingAccount = !recorded && !scope.accounts.some(({ id }) => id === payment.value);
        const missingPayer =
          recorded && !recordingInputIsAllowed(nextDraft.recording, currentScope);
        if (!occurredAt.value) occurredAt.focus();
        else if (missingAccount) payment.focus();
        else if (missingPayer) payer.focus();
        setStatus(error.message, true);
        return;
      }
      const restoreFocus = form.contains(document.activeElement);
      submitting = true;
      form.inert = true;
      try {
        await writeQueue;
        if (!active || !scopesMatch(scope, readScope())) return;
        const outboxDatabase = await openExistingDatabase();
        if (!outboxDatabase) throw new Error("送信待ちに保存できませんでした。");
        try {
          if (!active || !scopesMatch(scope, readScope())) return;
          const transaction = outboxDatabase.transaction([draftsStore, outboxStore], "readwrite");
          activeWrite = transaction;
          let saved = false;
          await new Promise((resolve, reject) => {
            transaction.oncomplete = resolve;
            transaction.onerror = () => reject(transaction.error);
            transaction.onabort = () => reject(transaction.error);
            const drafts = transaction.objectStore(draftsStore);
            const read = drafts.get(storageKey);
            read.onsuccess = () => {
              if (!active || !scopesMatch(scope, readScope())) return;
              // 古い画面は他の画面が確定済みの購入を再度送信待ちにしない。
              if (recoveryId || !matchesObservedDraft(lastSavedDraft, read.result, storageKey))
                return;
              const now = Date.now();
              transaction.objectStore(outboxStore).add({
                storageKey: JSON.stringify([
                  scope.memberId,
                  scope.householdId,
                  input.idempotencyKey,
                ]),
                memberId: scope.memberId,
                householdId: scope.householdId,
                idempotencyKey: input.idempotencyKey,
                input,
                status: "PENDING",
                createdAt: now,
                updatedAt: now,
              });
              drafts.put({ storageKey, cleared: true, clearedBy: input.idempotencyKey });
              saved = true;
            };
          });
          if (!saved) {
            // 保存に失敗したのに成功表示へ進むと、下書きが失われたことを利用者が気付けない。
            if (await persistCurrentDraft()) {
              if (active) {
                queueButton.hidden = true;
                setStatus("別の下書きとして保存しました。確定はオンラインで行えます。");
              }
            } else if (active) {
              setStatus("端末に保存できませんでした。もう一度お試しください。", true);
            }
            return;
          }
          if (!active) return;
          hasUnsavedChanges = false;
          form.hidden = true;
          outboxCounts.pending += 1;
          updateOutboxStatus();
          nextPurchase.hidden = false;
          if (typeof BroadcastChannel !== "undefined") {
            const channel = new BroadcastChannel(outboxChangeEvent);
            // BroadcastChannelは同一オリジン内に限定され、targetOriginを受け取りません。
            // eslint-disable-next-line unicorn/require-post-message-target-origin
            channel.postMessage("changed");
            channel.close();
          }
        } finally {
          activeWrite = undefined;
          outboxDatabase.close();
        }
      } catch {
        if (active) setStatus("送信待ちに保存できませんでした。", true);
      } finally {
        submitting = false;
        form.inert = false;
        if (restoreFocus && active && document.activeElement === document.body) {
          if (!nextPurchase.hidden) nextPurchase.focus();
          else if (!queueButton.hidden) queueButton.focus();
        }
      }
    };

    const addItem = () => {
      if (!itemName.value && !itemAmount.value) {
        itemName.focus();
        return;
      }
      const problem = invalidItemField(
        { name: itemName.value, amount: itemAmount.value },
        recorded,
      );
      if (problem) {
        showItemError(problem === "name" ? itemName : itemAmount, problem);
        return;
      }
      clearItemError();
      currentDraft.items = readEditedItems();
      currentDraft.items.push({
        key: crypto.randomUUID(),
        name: itemName.value,
        amount: itemAmount.value,
        categoryId: currentDraft.categoryId,
        productVariantId: currentDraft.selectedProductVariantId,
        allocations: [],
      });
      itemName.value = "";
      itemAmount.value = "";
      currentDraft.categoryId = "";
      currentDraft.selectedProductVariantId = undefined;
      renderItems();
      scheduleSave();
      itemName.focus();
    };
    document.querySelector("#add-item").addEventListener("click", addItem);
    for (const [input, advance] of [
      [itemName, () => itemAmount.focus()],
      [itemAmount, addItem],
    ]) {
      input.addEventListener("keydown", (event) => {
        if (event.isComposing || event.keyCode === 229 || event.key !== "Enter") return;
        event.preventDefault();
        advance();
      });
    }
    itemList.addEventListener("click", (event) => {
      const button = event.target.closest("[data-remove-item]");
      if (!button) return;
      clearItemError();
      currentDraft.items = readEditedItems();
      const index = Number(button.dataset.removeItem);
      currentDraft.items.splice(index, 1);
      renderItems();
      scheduleSave();
      const nextIndex = Math.min(index, currentDraft.items.length - 1);
      const nextField = form.elements.namedItem(`item-${nextIndex}-name`) ?? itemName;
      nextField.focus();
    });
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (saveTimer !== undefined) window.clearTimeout(saveTimer);
      saveTimer = undefined;
      if (event.submitter === queueButton) await confirmPurchase();
      else await persistCurrentDraft();
    });
    form.addEventListener("input", (event) => {
      if (event.target === invalidInput) clearItemError();
      scheduleSave();
    });
    form.addEventListener("change", scheduleSave);
    window.addEventListener("beforeunload", (event) => {
      if (!hasUnsavedChanges) return;
      event.preventDefault();
      event.returnValue = "";
    });
  } catch {
    showMessage("下書きを開けません", "オンラインで再読み込みしてください。");
  }
}

void start();

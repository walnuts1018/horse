const scopeStorageKey = "horse:offline-draft-scope:v1";
const databaseName = "horse-browser-data";
const databaseVersion = 4;
const draftsStore = "purchase-drafts-v3";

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
    return { memberId: value.memberId, householdId: value.householdId };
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

function scopesMatch(expected, current) {
  return current?.memberId === expected.memberId && current.householdId === expected.householdId;
}

function mayReplaceDraft(observed, persisted, storageKey) {
  return (
    isPurchaseDraft(persisted, storageKey) && JSON.stringify(persisted) === JSON.stringify(observed)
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
        !database.objectStoreNames.contains(draftsStore)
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
}

function showMessage(title, message) {
  document.querySelector("#offline-title").textContent = title;
  document.querySelector("#offline-message").textContent = message;
}

async function start() {
  const scope = readScope();
  const requestedHouseholdId = householdForDraftPath(location.pathname);
  const offlineEditor = document.querySelector("#offline-editor");
  const openDraft = document.querySelector("#open-draft");
  const returnOnline = document.querySelector("#return-online");
  const form = document.querySelector("#draft-form");
  let active = true;
  let saveTimer;
  let activeWrite;
  let hasUnsavedChanges = false;
  function hideDraft(title, message) {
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
    form.reset();
    document.querySelector("#draft-items").replaceChildren();
    showMessage(title, message);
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
  if (!scope) return;

  const target = `/households/${encodeURIComponent(scope.householdId)}/new`;
  returnOnline.href = location.pathname;
  window.addEventListener("storage", (event) => {
    if ((event.key === scopeStorageKey || event.key === null) && !scopesMatch(scope, readScope())) {
      hideDraft("下書きを閉じました", "端末で使用中の家計簿やアカウントが変わりました。");
    }
  });
  if (requestedHouseholdId !== scope.householdId) {
    if (requestedHouseholdId === undefined && location.pathname === "/") {
      openDraft.href = target;
      openDraft.hidden = false;
    }
    return;
  }

  showMessage("購入下書き", "");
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
    try {
      const transaction = database.transaction(draftsStore, "readonly");
      draft = await new Promise((resolve, reject) => {
        const request = transaction.objectStore(draftsStore).get(storageKey);
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      await new Promise((resolve, reject) => {
        transaction.oncomplete = resolve;
        transaction.onerror = () => reject(transaction.error);
        transaction.onabort = () => reject(transaction.error);
      });
    } finally {
      database.close();
    }
    if (!active || !scopesMatch(scope, readScope())) return;
    if (!isPurchaseDraft(draft, storageKey)) {
      showMessage("下書きがありません", "");
      return;
    }

    let currentDraft = structuredClone(draft);
    let lastSavedDraft = draft;
    let recoveryId;
    let editVersion = 0;
    let writeQueue = Promise.resolve();
    const itemList = document.querySelector("#draft-items");
    const status = document.querySelector("#offline-status");
    const readEditedItems = () =>
      currentDraft.items.map((item, index) => ({
        ...item,
        name: form.elements.namedItem(`item-${index}-name`)?.value ?? item.name,
        amount: form.elements.namedItem(`item-${index}-amount`)?.value ?? item.amount,
      }));
    const renderItems = () => {
      itemList.replaceChildren();
      currentDraft.items.forEach((item, index) => {
        const fieldset = document.createElement("fieldset");
        const legend = document.createElement("legend");
        legend.textContent = `品目 ${index + 1}`;
        fieldset.append(legend);
        addInput(fieldset, "商品名", `item-${index}-name`, item.name);
        addInput(fieldset, "金額", `item-${index}-amount`, item.amount, "text", "numeric");
        const remove = document.createElement("button");
        remove.className = "secondary";
        remove.type = "button";
        remove.dataset.removeItem = String(index);
        remove.textContent = "品目を削除";
        fieldset.append(remove);
        itemList.append(fieldset);
      });
    };

    form.elements.namedItem("merchant").value = currentDraft.merchant;
    form.elements.namedItem("occurredAt").value = currentDraft.occurredAt;
    form.elements.namedItem("itemName").value = currentDraft.itemName;
    form.elements.namedItem("itemAmount").value = currentDraft.itemAmount;
    renderItems();
    form.hidden = false;
    openDraft.hidden = true;
    document.querySelector("#offline-message").textContent = "";

    const readCurrentDraft = () => ({
      ...currentDraft,
      merchant: form.elements.namedItem("merchant").value,
      occurredAt: form.elements.namedItem("occurredAt").value,
      itemName: form.elements.namedItem("itemName").value,
      itemAmount: form.elements.namedItem("itemAmount").value,
      items: readEditedItems(),
    });
    const persistCurrentDraft = () => {
      const nextDraft = readCurrentDraft();
      const version = editVersion;
      status.textContent = "保存中";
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
              if (!recoveryId && mayReplaceDraft(lastSavedDraft, read.result, storageKey)) {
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
          lastSavedDraft = nextDraft;
          return true;
        } finally {
          activeWrite = undefined;
          writeDatabase.close();
        }
      });
      writeQueue = write.catch(() => {});
      return write
        .then((saved) => {
          if (!saved || !active || editVersion !== version) return;
          currentDraft = nextDraft;
          hasUnsavedChanges = false;
          status.textContent = recoveryId ? "別の下書きとして保存しました" : "保存しました";
        })
        .catch(() => {
          if (active && editVersion === version) status.textContent = "保存できませんでした";
        });
    };
    const scheduleSave = () => {
      if (!active) return;
      hasUnsavedChanges = true;
      editVersion += 1;
      status.textContent = "未保存の変更があります";
      if (saveTimer !== undefined) window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        saveTimer = undefined;
        void persistCurrentDraft();
      }, 450);
    };

    document.querySelector("#add-item").addEventListener("click", () => {
      currentDraft.items = readEditedItems();
      currentDraft.items.push({
        key: crypto.randomUUID(),
        name: "",
        amount: "",
        categoryId: "",
        allocations: [],
      });
      renderItems();
      scheduleSave();
    });
    itemList.addEventListener("click", (event) => {
      const button = event.target.closest("[data-remove-item]");
      if (!button) return;
      currentDraft.items = readEditedItems();
      currentDraft.items.splice(Number(button.dataset.removeItem), 1);
      renderItems();
      scheduleSave();
    });
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (saveTimer !== undefined) window.clearTimeout(saveTimer);
      saveTimer = undefined;
      await persistCurrentDraft();
    });
    form.addEventListener("input", scheduleSave);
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

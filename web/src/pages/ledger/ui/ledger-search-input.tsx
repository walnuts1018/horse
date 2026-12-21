import { Search, X } from "lucide-react";
import { memo, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { parseLedgerSearch } from "../model/ledger-search";

import styles from "./ledger-search.module.css";

export const LedgerSearchInput = memo(function LedgerSearchInput({
  search,
  onSearchChange,
}: {
  search: string;
  onSearchChange: (search: string) => void;
}) {
  const [searchInput, setSearchInput] = useState({
    source: search,
    value: search,
    submitted: null as string | null,
  });
  const localNavigation = searchInput.submitted === search;
  if (searchInput.source !== search) {
    setSearchInput({
      source: search,
      value: localNavigation ? searchInput.value : search,
      submitted: null,
    });
  }
  const searchDraft = searchInput.source === search || localNavigation ? searchInput.value : search;
  const pendingId = useId();
  const searchField = useRef<HTMLInputElement>(null);
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingSearch = useRef<string | null>(null);
  const submittedSearch = useRef<string | null>(null);
  const searchComposing = useRef(false);
  const committed = useRef({ search, onSearchChange });

  useLayoutEffect(() => {
    const previous = committed.current;
    committed.current = { search, onSearchChange };
    if (previous.search === search) return;
    const acknowledgedSubmission = submittedSearch.current === search;
    submittedSearch.current = null;
    if (acknowledgedSubmission) return;
    pendingSearch.current = null;
    searchComposing.current = false;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
  }, [onSearchChange, search]);

  useEffect(
    () => () => {
      if (searchTimer.current) clearTimeout(searchTimer.current);
    },
    [],
  );

  const commitSearch = (value: string) => {
    const next = parseLedgerSearch({ search: value }).search;
    // URLの反映より後にタイマーが動く場合は、予約時ではなく実行時の確定値と比較する。
    const current = committed.current;
    if (next === current.search && submittedSearch.current === null) return;
    submittedSearch.current = next;
    setSearchInput((draft) => ({ ...draft, submitted: next }));
    current.onSearchChange(next);
  };

  const flushSearch = (fallback?: string) => {
    if (searchComposing.current) return;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
    const nextSearch = pendingSearch.current ?? fallback;
    pendingSearch.current = null;
    if (nextSearch !== undefined) commitSearch(nextSearch);
  };

  const changeSearch = (value: string) => {
    setSearchInput((current) => ({ ...current, value }));
    if (searchComposing.current) return;
    pendingSearch.current = value;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = setTimeout(flushSearch, 300);
  };

  const drafting = parseLedgerSearch({ search: searchDraft }).search !== search;
  const canClear = Boolean(searchDraft || search);
  const clearSearch = () => {
    searchComposing.current = false;
    pendingSearch.current = null;
    setSearchInput((current) => ({ ...current, value: "" }));
    flushSearch("");
    searchField.current?.focus();
  };
  return (
    <div className={styles.search}>
      <label className={`input-with-icon ${styles.searchField}`}>
        <Search size={16} aria-hidden="true" />
        <input
          ref={searchField}
          aria-describedby={drafting ? pendingId : undefined}
          value={searchDraft}
          onChange={(event) => changeSearch(event.target.value)}
          onCompositionStart={() => {
            searchComposing.current = true;
            if (searchTimer.current) clearTimeout(searchTimer.current);
            searchTimer.current = null;
            pendingSearch.current = null;
          }}
          onCompositionEnd={(event) => {
            if (!searchComposing.current) return;
            searchComposing.current = false;
            changeSearch(event.currentTarget.value);
          }}
          onBlur={() => flushSearch()}
          onKeyDown={(event) => {
            if (
              event.key === "Escape" &&
              canClear &&
              !searchComposing.current &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              clearSearch();
            }
            if (
              event.key === "Enter" &&
              !searchComposing.current &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              flushSearch(event.currentTarget.value);
            }
          }}
          type="search"
          enterKeyHint="search"
          name="search"
          autoComplete="off"
          placeholder="店名・品名"
          aria-label="店名・品名で検索"
        />
      </label>
      {canClear && (
        <button
          className={styles.clearSearch}
          type="button"
          aria-label="検索をクリア"
          onClick={clearSearch}
        >
          <X size={16} aria-hidden="true" />
        </button>
      )}
      <span id={pendingId} className={styles.modeLabel}>
        {drafting ? (search ? `「${search}」の検索結果を表示中` : "検索前の一覧を表示中") : ""}
      </span>
    </div>
  );
});

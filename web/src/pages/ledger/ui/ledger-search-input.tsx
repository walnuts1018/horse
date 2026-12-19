import { Search } from "lucide-react";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";

import { parseLedgerSearch } from "../model/ledger-search";

import styles from "./ledger-search.module.css";

export const LedgerSearchInput = memo(function LedgerSearchInput({
  search,
  reset,
  onSearchChange,
}: {
  search: string;
  reset: number;
  onSearchChange: (search: string) => void;
}) {
  const [searchInput, setSearchInput] = useState({
    source: search,
    value: search,
    submitted: null as string | null,
    reset,
  });
  const localNavigation = searchInput.submitted === search;
  const clearing = searchInput.reset !== reset;
  if (clearing || searchInput.source !== search) {
    setSearchInput({
      source: search,
      value: clearing ? "" : localNavigation ? searchInput.value : search,
      submitted: null,
      reset,
    });
  }
  const searchDraft = clearing
    ? ""
    : searchInput.source === search || localNavigation
      ? searchInput.value
      : search;
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingSearch = useRef<string | null>(null);
  const submittedSearch = useRef<string | null>(null);
  const searchComposing = useRef(false);
  const committed = useRef({ search, reset, onSearchChange });

  useLayoutEffect(() => {
    const previous = committed.current;
    committed.current = { search, reset, onSearchChange };
    if (previous.search === search && previous.reset === reset) return;
    const acknowledgedSubmission = submittedSearch.current === search;
    submittedSearch.current = null;
    if (acknowledgedSubmission && previous.reset === reset) return;
    pendingSearch.current = null;
    searchComposing.current = false;
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = null;
  }, [onSearchChange, reset, search]);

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

  return (
    <label className={`input-with-icon ${styles.search}`}>
      <Search size={16} aria-hidden="true" />
      <input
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
          if (event.key === "Enter" && !searchComposing.current && !event.nativeEvent.isComposing) {
            event.preventDefault();
            flushSearch(event.currentTarget.value);
          }
        }}
        type="search"
        name="search"
        autoComplete="off"
        placeholder="店名・品名"
        aria-label="店名・品名で検索"
      />
    </label>
  );
});

export type CandidatePageInfo = { endCursor: string | null | undefined; hasNextPage: boolean };

export type CandidateListState<T> = {
  items: T[];
  selectedId: string;
  page?: CandidatePageInfo;
  loading: boolean;
  error: string;
};

export type CandidateListAction<T> =
  | { type: "start" }
  | { type: "loaded"; items: T[]; page: CandidatePageInfo; append: boolean }
  | { type: "failed"; message: string }
  | { type: "deactivate" }
  | { type: "select"; id: string }
  | { type: "discard" }
  | { type: "reset" };

export const emptyCandidateList = <T>(): CandidateListState<T> => ({
  items: [],
  selectedId: "",
  loading: false,
  error: "",
});

export function candidateListReducer<T extends { id: string }>(
  state: CandidateListState<T>,
  action: CandidateListAction<T>,
): CandidateListState<T> {
  switch (action.type) {
    case "start":
      return { ...state, loading: true, error: "" };
    case "loaded": {
      const existing = new Set(state.items.map(({ id }) => id));
      const items = action.append
        ? [...state.items, ...action.items.filter(({ id }) => !existing.has(id))]
        : action.items;
      return { ...state, items, page: action.page, loading: false, error: "" };
    }
    case "failed":
      return { ...state, loading: false, error: action.message };
    case "deactivate":
      // モードを離れたら進行中の表示だけ止め、取得済みの候補と選択は戻ったときに再利用する。
      return state.loading || state.error ? { ...state, loading: false, error: "" } : state;
    case "select":
      return { ...state, selectedId: action.id };
    case "discard":
      // 閉じただけでは取得済みの候補を捨てず、開き直したときに再取得せず使えるようにする。
      return { ...state, selectedId: "", loading: false, error: "" };
    case "reset":
      return emptyCandidateList<T>();
  }
}

import { describe, expect, it } from "vitest";

import {
  isPurchaseItemTable,
  parsePastedPurchaseItems,
  pasteCanAppend,
} from "./parse-pasted-purchase-items";

const categories = [
  { id: "groceries", name: "食費", label: "食費" },
  { id: "home-other", name: "その他", label: "住居のその他" },
  { id: "transport-other", name: "その他", label: "交通のその他" },
];

describe("品目の貼り付け", () => {
  it("見出しなしのTSVで円、全角、値引き、0円を保持する", () => {
    const pasted = parsePastedPurchaseItems(
      "ヨーグルト\t1,280\r\n値引き\t−￥４０円\r\n試供品\t0",
      categories,
    );
    expect(pasteCanAppend(pasted)).toBe(true);
    expect(pasted).toMatchObject({
      items: [
        { name: "ヨーグルト", amount: "1280" },
        { name: "値引き", amount: "-40" },
        { name: "試供品", amount: "0" },
      ],
    });
  });

  it("単独の金額は通常の貼り付けのまま、1行だけのCSVは表として扱う", () => {
    expect(isPurchaseItemTable("￥１,２８０円")).toBe(false);
    expect(isPurchaseItemTable('牛乳,"1,280"')).toBe(true);
  });

  it("見出しで列を割り当て、家計簿のカテゴリIDを使い、空のカテゴリは未分類にする", () => {
    const pasted = parsePastedPurchaseItems(
      'カテゴリ,金額（円）,品名\n食費,"1,280","ヨーグルト, 無糖"\n,0,"""お試し""牛乳"',
      categories,
    );
    expect(pasteCanAppend(pasted)).toBe(true);
    expect(pasted).toMatchObject({
      items: [
        { rowNumber: 2, name: "ヨーグルト, 無糖", amount: "1280", categoryId: "groceries" },
        { rowNumber: 3, name: '"お試し"牛乳', amount: "0", categoryId: null },
      ],
    });
  });

  it("未対応の列を明示的に除外するまでは追加できない", () => {
    const text = "日付\t品名\t金額\t負担\n2026-01-02\t牛乳\t228\t折半\n\t値引き\t-40\t";
    const pasted = parsePastedPurchaseItems(text, categories);
    expect(pasteCanAppend(pasted)).toBe(false);
    expect(pasted).toMatchObject({
      extraColumns: [
        { column: 0, heading: "日付", firstRow: 2, excluded: false },
        { column: 3, heading: "負担", firstRow: 2, excluded: false },
      ],
    });
    const explicitlyExcluded = parsePastedPurchaseItems(text, categories, new Set([0, 3]));
    expect(pasteCanAppend(explicitlyExcluded)).toBe(true);
    expect(explicitlyExcluded).toMatchObject({
      items: [
        { name: "牛乳", amount: "228" },
        { name: "値引き", amount: "-40" },
      ],
    });
    expect(pasteCanAppend(parsePastedPurchaseItems("牛乳\t228\tメモ", categories))).toBe(false);
  });

  it("金額とカテゴリの誤りは行・列を修正するまで追加できない", () => {
    const text = "カテゴリ\t金額\t品名\nその他\t不明\t卵\n不明カテゴリ\t0\t試供品";
    const pasted = parsePastedPurchaseItems(text, categories);
    expect(pasteCanAppend(pasted)).toBe(false);
    expect(pasted).toMatchObject({
      errors: [
        { row: 2, column: 1 },
        { row: 2, column: 0 },
        { row: 3, column: 0 },
      ],
    });
    const fixed = parsePastedPurchaseItems(
      text.replace("その他\t不明", "交通のその他\t128").replace("不明カテゴリ", "未分類"),
      categories,
    );
    expect(pasteCanAppend(fixed)).toBe(true);
    expect(fixed).toMatchObject({
      items: [
        { rowNumber: 2, categoryId: "transport-other" },
        { rowNumber: 3, categoryId: null },
      ],
    });
  });

  it("閉じていない引用符と不完全な見出しを報告する", () => {
    expect(parsePastedPurchaseItems('牛乳,248\n卵,"128', categories).kind).toBe("invalid-format");
    expect(
      parsePastedPurchaseItems("日付,カテゴリ,金額\n2026-01-02,食費,400", categories).kind,
    ).toBe("invalid-format");
  });
});

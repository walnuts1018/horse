import { normalizeYenDigits, purchaseItemSchema } from "./purchase-item-input";

type PasteCategory = { id: string; label: string; name: string };

type PastedRow = {
  rowNumber: number;
  name: string;
  amount: string;
  categoryId?: string | null;
};

type RowIssue = { row: number; column: number; message: string };
type ExtraColumn = { column: number; heading?: string; firstRow: number; excluded: boolean };

type PasteRows = {
  kind: "rows";
  items: PastedRow[];
  errors: RowIssue[];
  extraColumns: ExtraColumn[];
};

export type ParsedPurchaseItemPaste =
  | PasteRows
  | { kind: "empty" }
  | { kind: "invalid-format"; message: string };

const headingFields = new Map<string, "name" | "amount" | "category">([
  ["品名", "name"],
  ["品目", "name"],
  ["品目名", "name"],
  ["商品名", "name"],
  ["金額", "amount"],
  ["金額(円)", "amount"],
  ["カテゴリ", "category"],
  ["カテゴリー", "category"],
  ["分類", "category"],
]);

function normalizeLabel(value: string) {
  return value.normalize("NFKC").trim();
}

function readTabularText(text: string) {
  const delimiter = text.includes("\t") ? "\t" : ",";
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let quoted = false;
  let closedQuote = false;
  let invalidSyntax = false;

  for (let index = 0; index < text.length; index += 1) {
    const character = text[index];
    if (quoted) {
      if (character === '"') {
        if (text[index + 1] === '"') {
          field += '"';
          index += 1;
        } else {
          quoted = false;
          closedQuote = true;
        }
      } else {
        field += character;
      }
      continue;
    }

    if (character === '"') {
      if (field.trim() !== "" || closedQuote) invalidSyntax = true;
      else quoted = true;
    } else if (character === delimiter) {
      row.push(field.trim());
      field = "";
      closedQuote = false;
    } else if (character === "\n" || character === "\r") {
      if (character === "\r" && text[index + 1] === "\n") index += 1;
      row.push(field.trim());
      rows.push(row);
      row = [];
      field = "";
      closedQuote = false;
    } else if (closedQuote) {
      if (!/\s/.test(character ?? "")) invalidSyntax = true;
      else field += character;
    } else {
      field += character;
    }
  }

  if (quoted) invalidSyntax = true;
  row.push(field.trim());
  rows.push(row);
  return { rows, invalidSyntax };
}

export function isPurchaseItemTable(text: string) {
  if (/[\t\r\n]/.test(text)) return true;
  if (
    !text.includes(",") ||
    purchaseItemSchema.shape.amount.safeParse(normalizeYenDigits(text)).success
  )
    return false;
  const parsed = parsePastedPurchaseItems(text, []);
  return parsed.kind === "rows" && parsed.items.length > 0;
}

export function pasteCanAppend(parsed: ParsedPurchaseItemPaste): parsed is PasteRows {
  return (
    parsed.kind === "rows" &&
    parsed.items.length > 0 &&
    parsed.errors.length === 0 &&
    parsed.extraColumns.every((column) => column.excluded)
  );
}

export function parsePastedPurchaseItems(
  text: string,
  categories: readonly PasteCategory[],
  excluded: ReadonlySet<number> = new Set(),
): ParsedPurchaseItemPaste {
  if (!text.trim()) return { kind: "empty" };
  const { rows, invalidSyntax } = readTabularText(text);
  if (invalidSyntax) return { kind: "invalid-format", message: "引用符を確認してください" };
  const [first, ...remaining] = rows;
  if (!first) return { kind: "empty" };

  const heading = first.map((cell) => headingFields.get(normalizeLabel(cell)));
  const secondCell = normalizeYenDigits(first[1] ?? "");
  const hasHeading =
    heading.some(Boolean) && !purchaseItemSchema.shape.amount.safeParse(secondCell).success;
  const fields = { name: 0, amount: 1, category: -1 };
  if (hasHeading) {
    fields.name = heading.indexOf("name");
    fields.amount = heading.indexOf("amount");
    fields.category = heading.indexOf("category");
    if (fields.name === -1 || fields.amount === -1) {
      return { kind: "invalid-format", message: "列見出しに「品名」と「金額」を指定してください" };
    }
    const supportedHeadings = heading.filter(Boolean);
    if (new Set(supportedHeadings).size !== supportedHeadings.length) {
      return { kind: "invalid-format", message: "重複する列見出しを修正してください" };
    }
  }

  const knownColumns = new Set(Object.values(fields));
  const extraColumns = new Map<number, ExtraColumn>();
  const items: PastedRow[] = [];
  const errors: RowIssue[] = [];
  for (const [index, row] of (hasHeading ? remaining : rows).entries()) {
    if (row.every((cell) => !cell)) continue;
    const rowNumber = index + (hasHeading ? 2 : 1);
    row.forEach((value, column) => {
      if (value && !knownColumns.has(column) && !extraColumns.has(column)) {
        extraColumns.set(column, {
          column,
          heading: hasHeading ? first[column] : undefined,
          firstRow: rowNumber,
          excluded: excluded.has(column),
        });
      }
    });
    // A row containing only excluded cells is not an item.
    if (row.every((value, column) => !value || excluded.has(column))) continue;

    const name = purchaseItemSchema.shape.name.safeParse(row[fields.name] ?? "");
    const amount = purchaseItemSchema.shape.amount.safeParse(
      normalizeYenDigits(row[fields.amount] ?? ""),
    );
    if (!name.success) {
      errors.push({ row: rowNumber, column: fields.name, message: "品名は1〜240文字" });
    }
    if (!amount.success) {
      errors.push({ row: rowNumber, column: fields.amount, message: "金額は整数円で入力" });
    }

    const categoryLabel = normalizeLabel(row[fields.category] ?? "");
    let categoryId: string | null | undefined = fields.category >= 0 ? null : undefined;
    let invalidCategory = false;
    if (categoryLabel) {
      const exact = categories.filter(
        (category) => normalizeLabel(category.label) === categoryLabel,
      );
      const matching = exact.length
        ? exact
        : categories.filter((category) => normalizeLabel(category.name) === categoryLabel);
      if (matching.length === 1) categoryId = matching[0]?.id;
      else if (categoryLabel !== "未分類") {
        invalidCategory = true;
        errors.push({
          row: rowNumber,
          column: fields.category,
          message: matching.length
            ? "同名のカテゴリがあります。上位カテゴリを含む名前を入力"
            : "家計簿にあるカテゴリを入力",
        });
      }
    }
    if (name.success && amount.success && !invalidCategory) {
      items.push({ rowNumber, name: name.data, amount: amount.data, categoryId });
    }
  }

  return { kind: "rows", items, errors, extraColumns: Array.from(extraColumns.values()) };
}

export const MAX_YEN = 1_000_000_000_000;

// 金額入力は桁区切りや空白を含むことがあるため、判定前に取り除く。
const normalizeAmount = (value: string) => value.replace(/[,\s]/g, "");

/**
 * 0以上の整数円として解釈できるときだけ金額を返す。
 * Number() は空文字を0、小数やInfinityを数値として通すため、桁だけの入力を検証してから変換する。
 */
export function parseNonNegativeYen(value: string): number | null {
  const normalized = normalizeAmount(value);
  if (!/^\d+$/.test(normalized)) return null;
  const amount = Number(normalized);
  if (!Number.isSafeInteger(amount) || amount > MAX_YEN) return null;
  return amount;
}

/** 1以上の整数円として解釈できるときだけ金額を返す。 */
export function parsePositiveYen(value: string): number | null {
  const amount = parseNonNegativeYen(value);
  return amount !== null && amount > 0 ? amount : null;
}

/** 日時入力をUTCのISO文字列へ変換する。不正な日時はnullを返す。 */
export function parseDateTimeInput(value: string): string | null {
  if (!value) return null;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  return date.toISOString();
}

const tokyoDateTimeParts = (date: Date) =>
  Object.fromEntries(
    new Intl.DateTimeFormat("en", {
      timeZone: "Asia/Tokyo",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(date)
      .map((part) => [part.type, part.value]),
  );

/** UTCのISO日時をAsia/Tokyoのdatetime-local入力値へ変換する。 */
export function formatTokyoDateTimeLocal(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const parts = tokyoDateTimeParts(date);
  return `${parts.year}-${parts.month}-${parts.day}T${parts.hour}:${parts.minute}`;
}

/** UTCのISO日時をAsia/Tokyoのdate入力値(YYYY-MM-DD)へ変換する。 */
export function formatTokyoDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const parts = tokyoDateTimeParts(date);
  return `${parts.year}-${parts.month}-${parts.day}`;
}

export function formatRecordedDate(
  occurredAt: string | null,
  occurredOn: string | null,
): string | null {
  return occurredAt ? formatTokyoDate(occurredAt) : occurredOn;
}

/** Asia/Tokyoのdatetime-local入力値をUTCのISO文字列へ変換する。不正な日時はnullを返す。 */
export function parseTokyoDateTimeLocal(value: string): string | null {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(value)) return null;
  const withSeconds = value.length === 16 ? `${value}:00` : value;
  const date = new Date(`${withSeconds}+09:00`);
  if (Number.isNaN(date.getTime())) return null;
  return date.toISOString();
}

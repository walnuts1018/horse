export function makeIdempotencyKey() {
  return crypto.randomUUID();
}

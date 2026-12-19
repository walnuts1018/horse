export function subscribeHouseholdEvents(
  householdId: string,
  { onEvent, onConnect }: { onEvent: (type: string) => void; onConnect: () => void },
) {
  const params = new URLSearchParams({ householdId, after: "latest" });
  const stream = new EventSource(`/events?${params}`);
  stream.onopen = onConnect;
  stream.onmessage = (event: MessageEvent<string>) => {
    let payload: unknown;
    try {
      payload = JSON.parse(event.data);
    } catch {
      return;
    }
    if (
      payload &&
      typeof payload === "object" &&
      "type" in payload &&
      typeof payload.type === "string"
    ) {
      onEvent(payload.type);
    }
  };
  return () => stream.close();
}

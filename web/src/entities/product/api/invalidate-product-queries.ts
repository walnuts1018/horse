import { getRelayEnvironment } from "../../../shared/api";

const PRODUCT_RECORD_TYPES = new Set([
  "ProductConcept",
  "ProductVariant",
  "ProductAlias",
  "ProductSuggestion",
]);

export function invalidateProductQueries() {
  const environment = getRelayEnvironment();
  const recordIDs = environment.getStore().getSource().getRecordIDs();
  environment.commitUpdate((store) => {
    for (const id of recordIDs) {
      const record = store.get(id);
      if (!record) continue;
      if (
        id.startsWith("client:root:productSuggestions") ||
        id.startsWith("client:root:productConcepts") ||
        PRODUCT_RECORD_TYPES.has(record.getType())
      ) {
        record.invalidateRecord();
      }
    }
  });
}

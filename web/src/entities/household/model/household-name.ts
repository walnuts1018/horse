const maxNameBytes = 120;
const encoder = new TextEncoder();

export function isValidHouseholdName(value: string) {
  const name = value.trim();
  return name.length > 0 && encoder.encode(name).byteLength <= maxNameBytes;
}

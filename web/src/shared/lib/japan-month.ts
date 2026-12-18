const monthFormatter = new Intl.DateTimeFormat("en-CA", {
  timeZone: "Asia/Tokyo",
  year: "numeric",
  month: "2-digit",
});

export const japanMonth = (date: Date) => monthFormatter.format(date);

UPDATE accounting_periods
SET status = 'OPEN', closed_by = NULL, closed_at = NULL
WHERE status = 'CLOSED';
